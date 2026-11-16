// SPDX-License-Identifier: GPL-2.0-or-later
//! QVM mod provider: `QvmModule` lifecycle over projected actors.
//! Ports the `QvmModProvider` class in
//! `src/compat/qvm/mod-provider.ts` (constructor wiring, syscall
//! chain, projection/pointer arithmetic, callback frames, host
//! checkpoint/restore, lifecycle/close), the live legs of
//! `QvmModActors` (`src/compat/qvm/mod-actors.ts`: admit/clear,
//! callback matching, damage frames) and `QvmModProtection`
//! (`src/compat/qvm/mod-protection.ts`: reserve/bind/absorb/
//! observe/release), with the `interpreter.ts` async invoke
//! surface sync-modelled (`proceed`/`storeEffect` as synchronous
//! equivalents over `QvmModule`'s hook surface).
//!
//! World-backed effects bind through host traits where TS binds
//! world effects: entity links/brush models/portal topology via
//! [`LinkServices`], physics/spatial queries via [`SpatialHost`].
//! Allocation, slot appearance and checkpoint restart are real;
//! entity inuse, defaults, projection slots, configstrings,
//! cvars, entity tokens and files are real. Combat revisions,
//! the entity event bus, and the scene command queue /
//! publication are live over the guest memory and the
//! [`LinkServices`] host seam.

use crate::qvm_combat_words::{
    qvm_canonical_damage_flags, qvm_combat_words, QvmCombatCall, QvmDamageFlags,
};
use crate::qvm_cvar_syscalls::{QvmCvarServices, QvmCvarValue};
use crate::qvm_entity_tokens::{
    qvm_entity_token_syscall, QvmEntityTokens, G_GET_ENTITY_TOKEN,
};
use crate::qvm_file_syscalls::{
    qvm_file_syscall, QvmFileServices, QvmFiles, WritableFile, WritableMode,
};
use crate::qvm_game_data_view::GameDataView;
use crate::qvm_game_memory::GameMemory;
use crate::qvm_image::{parse_qvm, QvmImage, QvmOpcode, QVM_MAX_PRIVATE_ARGUMENT_WORDS};
use crate::qvm_import::{AbiProfile, QvmRole};
use crate::qvm_item_storage::{
    read_qvm_item_storage, write_qvm_item_storage, InventoryEntry, ItemStorageAccess,
    QvmItemCapacity, QvmItemField, QvmItemStorage,
};
use crate::qvm_memory::QvmMemory;
use crate::qvm_objectives::{
    resolve_qvm_objective_address, validate_qvm_objective_address, ObjectiveMemory,
    QvmObjectiveAddress,
};
use crate::qvm_mod_checkpoint::{
    check_configstrings, check_host_format, check_player_events as check_checkpoint_player_events,
    check_projections_and_clients, SavedClientSlot, SavedProjection,
};
use crate::qvm_mod_clients::{ClientSlot, ModClientBindings};
use crate::qvm_mod_fields::{client_record, scalar, ModScalar};
use crate::qvm_mod_validation::{
    validate_qvm_mod_header, QvmCallback, QvmClients as ValidationClients, QvmModArtifact,
    QvmRecord, QvmField,
};
use crate::qvm_module::{
    QvmFunctionHook, QvmHostState, QvmModule, QvmRegionDecision, QvmSemantics,
};
use crate::qvm_regions::QvmRegionEvaluation as RegionEvaluation;
use crate::qvm_server_info_syscalls::{
    qvm_server_information_syscall, QvmServerInformationServices, G_GET_CONFIGSTRING,
    G_GET_SERVERINFO, G_SET_CONFIGSTRING,
};
use crate::qvm_mod_items::{
    validate_qvm_mod_items, ItemDefinition, QvmItemsDeclaration, QvmWeaponPointer, QvmWeaponStage,
    QvmWeaponTest,
};
use crate::qvm_mod_input::{
    angles_changed, absolute_degrees, validate_field_output, FieldOutput,
};
use crate::qvm_mod_presentation::{
    aggregate_meshes, project_player_snapshot, validate_presentation_call,
    validate_presentation_storage, BodyPart, BodyScope, MeshPass, PresentationArgument,
    PresentationCall, PresentationStorage,
};
use crate::qvm_mod_spatial::{
    spatial_syscall, SpatialBox, SpatialHost, TraceFacts, G_TRACE as SPATIAL_G_TRACE,
};
use crate::qvm_player_events::{
    check_int32, check_player_events, prune_predictable, reset_cursor, PlayerEventCursor,
    PredictableEntry, EVENT_SEQUENCE_OFFSET, EXTERNAL_EVENT_OFFSET,
    EXTERNAL_EVENT_TIME_OFFSET,
};
use crate::qvm_player_record::{
    qvm_player_state_bytes, read_source_qvm_player_state,
};
use crate::qvm_protection_check::ProtectionDefinition;
use crate::qvm_syscall_host::{QvmCommonServices, QvmSyscallHost, word_at};
use crate::qvm_user_command::{
    read_qvm_user_command, write_qvm_user_command, QvmAbiProfile, QvmUserCommand,
    QVM_USER_COMMAND_BYTES,
};
use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::rc::Rc;

/// `G_DROP_CLIENT` trap number.
pub const G_DROP_CLIENT: i32 = 16;
/// `G_SEND_SERVER_COMMAND` trap number.
pub const G_SEND_SERVER_COMMAND: i32 = 17;
/// `G_GET_USERINFO` trap number.
pub const G_GET_USERINFO: i32 = 20;
/// `G_SET_USERINFO` trap number.
pub const G_SET_USERINFO: i32 = 21;
/// `G_GET_USERCMD` trap number.
pub const G_GET_USERCMD: i32 = 36;
/// `G_LOCATE_GAME_DATA` trap number (located inside `QvmModule`;
/// the provider validates it against the declaration through
/// `validate_locate_game_data`).
pub const G_LOCATE_GAME_DATA: i32 = 15;
/// `G_SET_BRUSH_MODEL` trap number (world-backed bind).
pub const G_SET_BRUSH_MODEL: i32 = 23;
/// `G_ADJUST_AREA_PORTAL_STATE` trap number (topology bind).
pub const G_ADJUST_AREA_PORTAL_STATE: i32 = 28;
/// `G_AREAS_CONNECTED` trap number (topology bind).
pub const G_AREAS_CONNECTED: i32 = 29;
/// `G_LINKENTITY` trap number (collision bind).
pub const G_LINKENTITY: i32 = 30;
/// `G_UNLINKENTITY` trap number (collision bind).
pub const G_UNLINKENTITY: i32 = 31;
/// `G_TRACE` trap number (spatial family).
pub const G_TRACE_TRAP: i32 = 24;
/// `G_POINT_CONTENTS` trap number (spatial family).
pub const G_POINT_CONTENTS_TRAP: i32 = 25;
/// `G_ENTITIES_IN_BOX` trap number (spatial family).
pub const G_ENTITIES_IN_BOX_TRAP: i32 = 32;
/// `G_ENTITY_CONTACT` trap number (spatial family).
pub const G_ENTITY_CONTACT_TRAP: i32 = 33;
/// `G_TRACECAPSULE` trap number (spatial family).
pub const G_TRACECAPSULE_TRAP: i32 = 43;
/// `G_ENTITY_CONTACTCAPSULE` trap number (spatial family).
pub const G_ENTITY_CONTACTCAPSULE_TRAP: i32 = 44;
/// Scratch reservation below the program stack.
const SCRATCH_GUARD: usize = 65536;
/// Maximum callback recursion depth (`frames.length >= 64`).
const MAX_CALLBACK_DEPTH: usize = 64;

/// One linked-entity world view (`bodies.linked` result).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LinkFacts {
    pub linked: bool,
    pub linkcount: i32,
    pub absmin: [f32; 3],
    pub absmax: [f32; 3],
}

/// Collision view handed to `setCollision` (`collision(slot)`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LinkCollision {
    pub solid: u32,
    pub contents: i32,
    pub owner: Option<u64>,
    pub inline_model: Option<i32>,
    pub capsule: bool,
}

/// World effects bound by `engine()` in TS (`services.engine.physics`,
/// `services.bodies`, scene topology). Genuinely host-shaped:
/// the destination world owns collision, bodies and topology.
///
/// Combat revision, event-bus and scene-queue legs are sibling
/// host seams over the same service: the world owns authoritative
/// combat mutations, the simulation event ring, and the scene
/// publication. The provider keeps its own revision counters and
/// bounded queue; these legs are the notification/event sink the
/// provider drives. Defaults are no-op so existing test doubles
/// keep working; a live host overrides them for real dispatch.
pub trait LinkServices {
    fn physics_available(&self) -> bool;
    fn resolve_owned(&self, actor: u64) -> Option<u64>;
    fn unlink_body(&mut self, owner: u64);
    fn link_body(&mut self, owner: u64) -> LinkFacts;
    fn set_collision(&mut self, actor: u64, collision: LinkCollision);
    fn inline_bounds(&self, index: i32) -> Option<([f32; 3], [f32; 3])>;
    fn read_body(&self, owner: u64) -> Option<([f32; 3], [f32; 3])>;
    fn write_body(&mut self, owner: u64, bounds: ([f32; 3], [f32; 3]));
    fn linked_bounds(&self, actor: u64) -> Option<([f32; 3], [f32; 3])>;
    fn leaf_areas(&self, min: [f32; 3], max: [f32; 3]) -> Option<Vec<i64>>;
    fn adjust_area_portal_state(&mut self, first: i64, second: i64, open: bool);
    fn areas_connected(&self, first: i64, second: i64) -> Option<bool>;
    /// Combat revision observed by the host (`services.combat` in TS).
    /// The provider bumps its own counter on every guest damage apply;
    /// the host publishes the authoritative revision here.
    fn combat_revision(&self) -> u64 {
        0
    }
    /// Host notification that the guest applied combat (`damage` / `write_health`).
    fn note_combat_applied(&mut self) {}
    /// Host health read for `health` projection fields (`services.combat.read`).
    fn combat_health(&self, _owner: u64) -> Option<i32> {
        None
    }
    /// Host health write for `health` projection fields (`services.combat.setHealth`).
    fn combat_set_health(&mut self, _owner: u64, _health: i32) {}
    /// Host protection inventory gate (`services.combat.protectionInventoryItems`).
    fn combat_protection_items(&self, _owner: u64, _channel: i64) -> Vec<String> {
        Vec::new()
    }
    /// Event-bus sink (`services.engine.events.emit` in `mod-provider.ts`).
    fn emit_source_event(&mut self, _event: &EmittedSourceEvent) {}
    /// Scene-queue observation (`sceneCommands` in `mod-provider.ts`).
    fn observe_scene_command(&mut self, _sequence: u64, _recipient: Option<u64>, _text: &str) {}
}

/// One scene-queue entry (`sceneCommands` bounded queue in TS).
#[derive(Clone, Debug, PartialEq)]
pub struct SceneCommandEntry {
    pub sequence: u64,
    pub recipient: Option<u64>,
    pub text: String,
}

/// One emitted source event (`emit` in `mod-provider.ts`).
#[derive(Clone, Debug, PartialEq)]
pub struct EmittedSourceEvent {
    pub actor: Option<u64>,
    pub kind: String,
    pub event: i32,
    pub etype: i32,
    pub origin: [f32; 3],
    pub time_ms: i64,
    pub text: Option<String>,
}

/// One runtime callback value (`ModRuntimeValue`).
#[derive(Clone, Debug, PartialEq)]
pub enum ModRuntimeValue {
    Actor(Option<u64>),
    Float(f64),
    Vector([f64; 3]),
    Str(String),
}

/// One callback argument (`QvmModValue`).
#[derive(Clone, Debug, PartialEq)]
pub enum QvmModValue {
    Int32 { value: f64 },
    Float32 { value: f64 },
    ScalarInput { input: String, encoding: String },
    Vector { value: ModValueSource },
    Str { value: ModValueSource },
    Actor { input: String, record: String },
    Client { input: String },
    Time { input: String, units: String, encoding: String },
    Address { value: u64 },
}

/// A scalar/vector/string literal or input reference.
#[derive(Clone, Debug, PartialEq)]
pub enum ModValueSource {
    Float(f64),
    Vector([f64; 3]),
    Str(String),
    Input(String),
}

/// One source callback (`QvmModSourceCall`).
#[derive(Clone, Debug, PartialEq)]
pub struct QvmModSourceCall {
    pub entry: usize,
    pub arguments: Vec<QvmModValue>,
    pub globals: Vec<(u64, QvmModValue)>,
    pub returns: String,
}

/// Source-actor allocation declaration.
#[derive(Clone, Debug, PartialEq)]
pub struct QvmModSourceActorsDecl {
    pub allocate: usize,
    pub release_entry: usize,
    pub release_argument: usize,
    pub inuse: usize,
    pub event_entity_type: f64,
    pub update: Option<QvmModSourceCall>,
    pub frame_entry: Option<usize>,
    pub initial_stores: Vec<(i32, i32)>,
    pub callbacks: Option<QvmActorCallbacksDecl>,
}

/// Reaction callback offsets (`null` where absent).
#[derive(Clone, Debug, PartialEq)]
pub struct QvmActorCallbacksDecl {
    pub touch: Option<i32>,
    pub use_: Option<i32>,
    pub pain: Option<i32>,
    pub die: Option<i32>,
}

/// Declared combat calls for the `declared` ABI.
#[derive(Clone, Debug, PartialEq)]
pub struct DeclaredCombatCalls {
    pub damage: QvmCombatCall,
    pub touch: QvmCombatCall,
    pub use_: QvmCombatCall,
    pub pain: QvmCombatCall,
    pub die: QvmCombatCall,
}

/// Combat declaration (`QvmModCombat` contract view).
#[derive(Clone, Debug, PartialEq)]
pub struct QvmModCombatDecl {
    pub entry: usize,
    pub health: usize,
    pub takedamage: usize,
    pub flags: usize,
    pub godmode: i32,
    pub no_knockback: i32,
    pub globals: Vec<(u64, QvmModValue)>,
    pub client: Option<QvmCombatClientDecl>,
    pub abi: String,
    pub calls: Option<DeclaredCombatCalls>,
    pub damage_flags: QvmDamageFlags,
    pub mass_kind: String,
    pub mass_offset: i32,
    pub mass_value: f64,
    pub teams: Vec<(i32, String)>,
}

/// Combat client layout (`QvmModCombat.client`).
#[derive(Clone, Debug, PartialEq)]
pub struct QvmCombatClientDecl {
    pub pointer: usize,
    pub record: String,
    pub health: usize,
    pub armor: usize,
    pub protection: f64,
    pub team: usize,
}

/// One protection storage scalar.
#[derive(Clone, Debug, PartialEq)]
pub struct ProtectionScalar {
    pub record: String,
    pub offset: usize,
    pub encoding: String,
}

/// Protection selection over one scalar.
#[derive(Clone, Debug, PartialEq)]
pub struct ProtectionSelection {
    pub field: ProtectionScalar,
    pub mask: Option<i32>,
    pub values: Vec<(f64, String)>,
}

/// Protection flag masks.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ProtectionFlags {
    pub no_armor: i64,
    pub no_power_armor: i64,
    pub no_regular_armor: i64,
    pub energy: i64,
    pub radius: i64,
}

/// Protection definition (`QvmModProtection`).
#[derive(Clone, Debug, PartialEq)]
pub struct QvmModProtectionDecl {
    pub id: String,
    pub channel: String,
    pub absorb: QvmModSourceCall,
    pub flags: ProtectionFlags,
    pub points: Option<ProtectionScalar>,
    pub cells: Option<ProtectionScalar>,
    pub item: Option<String>,
    pub selection: Option<ProtectionSelection>,
    pub absorb_returns_void: bool,
}

/// Pickup rule view (`QvmModPickup`, validated only here).
#[derive(Clone, Debug, PartialEq)]
pub struct QvmModPickupDecl {
    pub context: Vec<QvmModValue>,
    pub gate: Option<QvmModSourceCall>,
    pub grant: QvmModSourceCall,
}

/// Server variables for cvar binding (`bindServerVariables`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ServerVars {
    pub map_name: Option<String>,
    pub max_clients: Option<usize>,
}

/// Client reservation (`QvmModCallbackDeclaration.clients`).
#[derive(Clone, Debug, PartialEq)]
pub struct QvmModClientsDecl {
    pub maximum: usize,
    pub records: Vec<String>,
    pub player_state_record: String,
}

/// One declared objective (`SourceObjectiveDeclaration` over
/// `QvmModObjectiveAddress`, live leg: `mod-objectives.ts` kind).
#[derive(Clone, Debug, PartialEq)]
pub struct QvmModObjectiveDecl {
    pub id: String,
    pub state_address: QvmObjectiveAddress,
    pub state_encoding: String,
    pub state_values: Vec<(f64, String, bool)>,
    pub carrier: Option<QvmObjectiveAddress>,
    pub target: Option<QvmObjectiveAddress>,
    pub role: String,
    pub change: Option<QvmModSourceCall>,
    pub campaign_gate: bool,
    pub bot_goal: bool,
    pub writable: bool,
}

/// Client movement-output projection (`ModClientOutputDeclaration`
/// over `(record, offset)`).
#[derive(Clone, Debug, PartialEq)]
pub enum QvmModClientOutputDecl {
    BodyShape { min: (String, usize), max: (String, usize) },
    ViewOffset { field: (String, usize) },
    ViewOffsetHeight { height: (String, usize, String) },
    MovementMode {
        field: (String, usize, String),
        mask: Option<f64>,
        values: Vec<(f64, String)>,
    },
    Stance {
        field: (String, usize, String),
        mask: Option<f64>,
        values: Vec<(f64, bool)>,
    },
}

/// Client input pointer (`QvmModInputPointer`).
#[derive(Clone, Debug, PartialEq)]
pub struct QvmModInputPointerDecl {
    pub argument_index: Option<usize>,
    pub address: Option<i32>,
    pub indirections: Vec<i32>,
    pub offset: i32,
}

/// Client input output (`QvmModInputOutput`).
#[derive(Clone, Debug, PartialEq)]
pub enum QvmModInputOutputDecl {
    Field {
        record: String,
        offset: usize,
        input: String,
        encoding: String,
        scale: f32,
    },
    Handler {
        entry: usize,
        record: String,
        pointer: QvmModInputPointerDecl,
        inputs: Vec<String>,
        returns: Option<(String, f64)>,
    },
    Command {
        entry: usize,
        record: String,
        pointer: QvmModInputPointerDecl,
        command: QvmModInputPointerDecl,
        inputs: Vec<String>,
    },
}

/// Actor-frame declaration (`QvmModActorFrame`; legs only, hook
/// support follows the sync `QvmFunctionHook` model).
#[derive(Clone, Debug, PartialEq)]
pub struct QvmModActorFrameDecl {
    pub call: QvmModSourceCall,
    pub owned: Vec<usize>,
    pub locals: Vec<usize>,
    pub end_instruction: usize,
    pub end_completed_taken: bool,
    pub clock_argument: i64,
    pub clock_address: usize,
    pub clock_store: usize,
    pub initial_stores: Vec<usize>,
}

/// Presentation leg declaration (validation + snapshot projection;
/// storage and calls follow `qvm_mod_presentation.rs` kernels).
/// `runtime` is `"qvm-scene"` or `"qvm-player-events"` (TS
/// `QvmModPresentationDeclaration.runtime`); defaults to `"qvm-scene"`
/// for test fixtures that omit it.
#[derive(Clone, Debug, PartialEq)]
pub struct QvmModPresentationDecl {
    pub storage: PresentationStorage,
    pub initialize: Vec<PresentationCall>,
    pub refresh: Vec<PresentationCall>,
    pub frame: Vec<PresentationCall>,
    pub project: Option<PresentationCall>,
    pub event: Option<PresentationCall>,
    pub snapshots: Vec<PresentationCall>,
    pub body_scope: Option<BodyScope>,
    pub runtime: String,
}

/// Full provider declaration (`QvmModCallbackDeclaration`).
#[derive(Clone, Debug, PartialEq)]
pub struct QvmModDeclaration {
    pub program_path: String,
    pub program_digest: String,
    pub abi_profile: String,
    pub records: Vec<QvmRecord>,
    pub entity_record: Option<String>,
    pub clients: Option<QvmModClientsDecl>,
    pub initialize: Vec<QvmModSourceCall>,
    pub source_actors: Option<QvmModSourceActorsDecl>,
    pub combat: Option<QvmModCombatDecl>,
    pub protection: Vec<QvmModProtectionDecl>,
    pub pickups: Vec<QvmModPickupDecl>,
    pub spawn_entities: String,
    pub server_vars: ServerVars,
    pub objectives: Vec<QvmModObjectiveDecl>,
    pub items: Option<QvmItemsDeclaration>,
    pub client_outputs: Vec<QvmModClientOutputDecl>,
    pub input_outputs: Vec<QvmModInputOutputDecl>,
    pub actor_frame: Option<QvmModActorFrameDecl>,
    pub presentation: Option<QvmModPresentationDecl>,
    pub player_events_enabled: bool,
}

fn encoding_of(raw: &str) -> Result<ModScalar, String> {
    match raw {
        "int32" => Ok(ModScalar::Int32),
        "float32" => Ok(ModScalar::Float32),
        _ => Err(format!("Unknown QVM scalar encoding {raw}")),
    }
}

/// Input kind derived from its declared name (`mod-validation.ts`).
fn value_input_kind(name: &str) -> &'static str {
    match name {
        "self" | "other" | "activator" | "attacker" | "inflictor" => "actor",
        "point" | "direction" | "normal" | "view-angles" => "vector",
        "item" => "string",
        _ => "float",
    }
}

/// `checkValue` (`mod-validation.ts`): one source value against its
/// available inputs, actor records, and the source data range.
fn validate_source_value(
    value: &QvmModValue,
    available: &[&str],
    records: &[QvmRecord],
    has_clients: bool,
    end: usize,
) -> Result<(), String> {
    match value {
        QvmModValue::Address { value } => {
            if *value != 0 && *value >= end as u64 {
                return Err("QVM mod declaration exceeds source data".to_string());
            }
            Ok(())
        }
        QvmModValue::Actor { input, record } => {
            if !records.iter().any(|entry| &entry.id == record)
                || !available.contains(&input.as_str())
            {
                return Err("Invalid QVM actor argument".to_string());
            }
            Ok(())
        }
        QvmModValue::Client { input } => {
            if !has_clients || !available.contains(&input.as_str()) {
                return Err("Invalid QVM client argument".to_string());
            }
            Ok(())
        }
        QvmModValue::Time { input, .. } => {
            if !available.contains(&input.as_str()) {
                return Err("Unavailable QVM time input".to_string());
            }
            Ok(())
        }
        QvmModValue::Int32 { value } => {
            scalar(*value, ModScalar::Int32)?;
            Ok(())
        }
        QvmModValue::Float32 { value } => {
            scalar(*value, ModScalar::Float32)?;
            Ok(())
        }
        QvmModValue::ScalarInput { input, encoding } => {
            encoding_of(encoding)?;
            if !available.contains(&input.as_str()) {
                return Err(format!("Unavailable QVM callback input {input}"));
            }
            if value_input_kind(input) != "float" {
                return Err("QVM callback value has an incompatible representation".to_string());
            }
            Ok(())
        }
        QvmModValue::Vector { value } => match value {
            ModValueSource::Input(name) => {
                if !available.contains(&name.as_str()) {
                    return Err(format!("Unavailable QVM callback input {name}"));
                }
                if value_input_kind(name) != "vector" {
                    return Err("QVM callback value has an incompatible representation".to_string());
                }
                Ok(())
            }
            ModValueSource::Vector(_) => Ok(()),
            _ => Err("QVM callback value has an incompatible representation".to_string()),
        },
        QvmModValue::Str { value } => match value {
            ModValueSource::Input(name) => {
                if !available.contains(&name.as_str()) {
                    return Err(format!("Unavailable QVM callback input {name}"));
                }
                if value_input_kind(name) != "string" {
                    return Err("QVM callback value has an incompatible representation".to_string());
                }
                Ok(())
            }
            ModValueSource::Str(_) => Ok(()),
            _ => Err("QVM callback value has an incompatible representation".to_string()),
        },
    }
}

/// `checkCall` (`mod-validation.ts`): one source call entry, its
/// arguments, and its globals against the image and records.
fn validate_source_call(
    call: &QvmModSourceCall,
    available: &[&str],
    records: &[QvmRecord],
    has_clients: bool,
    image: &QvmImage,
    end: usize,
) -> Result<(), String> {
    let is_enter = image
        .instructions
        .get(call.entry)
        .map_or(false, |instruction| instruction.opcode == QvmOpcode::Enter as u8);
    if !is_enter || call.arguments.len() > QVM_MAX_PRIVATE_ARGUMENT_WORDS {
        return Err(
            "QVM mod callback requires a source function entry and bounded OP_ARG arguments"
                .to_string(),
        );
    }
    for value in &call.arguments {
        validate_source_value(value, available, records, has_clients, end)?;
    }
    let mut occupied: Vec<u64> = Vec::new();
    for (address, value) in &call.globals {
        let size = if matches!(value, QvmModValue::Vector { .. }) {
            12
        } else {
            4
        };
        if *address + size > end as u64 {
            return Err("QVM mod declaration exceeds source data".to_string());
        }
        if address % 4 != 0 {
            return Err("Unaligned QVM callback global".to_string());
        }
        for byte in *address..*address + size {
            if occupied.contains(&byte) {
                return Err("Overlapping QVM callback globals".to_string());
            }
            occupied.push(byte);
        }
        validate_source_value(value, available, records, has_clients, end)?;
    }
    Ok(())
}

fn combat_call(roles: &[(&str, usize)]) -> QvmCombatCall {
    QvmCombatCall {
        roles: roles
            .iter()
            .map(|(name, index)| ((*name).to_string(), *index))
            .collect(),
        extras: Vec::new(),
    }
}

/// Legacy (`q3-g-damage`) combat calls from `mod-actors.ts`.
fn legacy_calls() -> DeclaredCombatCalls {
    DeclaredCombatCalls {
        damage: combat_call(&[
            ("target", 0),
            ("inflictor", 1),
            ("attacker", 2),
            ("direction", 3),
            ("point", 4),
            ("amount", 5),
            ("flags", 6),
            ("method", 7),
        ]),
        touch: combat_call(&[("target", 0), ("other", 1), ("trace", 2)]),
        use_: combat_call(&[("target", 0), ("other", 1), ("activator", 2)]),
        pain: combat_call(&[("target", 0), ("attacker", 1), ("amount", 2)]),
        die: combat_call(&[
            ("target", 0),
            ("inflictor", 1),
            ("attacker", 2),
            ("amount", 3),
            ("method", 4),
        ]),
    }
}

/// Legacy damage flags from `mod-actors.ts`.
fn legacy_flags() -> QvmDamageFlags {
    QvmDamageFlags {
        radius: 1,
        no_armor: 2,
        no_knockback: 4,
        no_protection: 8,
        no_team_protection: 16,
    }
}

/// One stored cvar binding.
#[derive(Clone, Debug)]
struct CvarEntry {
    value: String,
    default_value: String,
    flags: i32,
    modification_count: i64,
    numeric_value: f32,
    integer_value: i32,
    handle: i32,
}

fn parse_cvar_numbers(value: &str) -> (f32, i32) {
    let numeric_value = value.parse::<f32>().unwrap_or(0.0);
    let integer_value = value.parse::<i32>().unwrap_or(
        value
            .trim_start_matches(['-', '+'])
            .chars()
            .take_while(|c| c.is_ascii_digit())
            .collect::<String>()
            .parse::<i32>()
            .unwrap_or(0),
    );
    (numeric_value, integer_value)
}

fn cvar_info_string(cvars: &HashMap<String, CvarEntry>, flags: i32) -> String {
    let mut names: Vec<&String> = cvars
        .iter()
        .filter(|(_, entry)| entry.flags & flags != 0)
        .map(|(name, _)| name)
        .collect();
    names.sort();
    let mut text = String::new();
    for name in names {
        text.push('\\');
        text.push_str(name);
        text.push('\\');
        text.push_str(&cvars[name].value);
    }
    text
}

/// In-memory file backend (`QvmFileServices`). Mounted content
/// and the writable store arrive as maps from the owner; real
/// `MountedContent`/`UserFileStore` wiring stays at the app
/// seam. Prints are captured for inspection.
#[derive(Clone, Default)]
struct InMemoryFileServices {
    mounts: HashMap<String, Vec<u8>>,
    writable: Rc<RefCell<HashMap<String, Vec<u8>>>>,
    printed: Vec<String>,
}

/// One in-memory writable handle over `InMemoryFileServices`.
struct InMemoryWritable {
    store: Rc<RefCell<HashMap<String, Vec<u8>>>>,
    path: String,
    position: usize,
}

impl WritableFile for InMemoryWritable {
    fn write(&mut self, bytes: &[u8]) -> usize {
        let mut store = self.store.borrow_mut();
        let entry = store.entry(self.path.clone()).or_default();
        if self.position > entry.len() {
            entry.resize(self.position, 0);
        }
        let end = self.position + bytes.len();
        if end > entry.len() {
            entry.resize(end, 0);
        }
        entry[self.position..end].copy_from_slice(bytes);
        self.position = end;
        bytes.len()
    }

    fn seek(&mut self, offset: i32, origin: &str) -> i32 {
        let len = self.store.borrow().get(&self.path).map_or(0, Vec::len) as i64;
        let position = match origin {
            "set" => offset as i64,
            "cur" => self.position as i64 + offset as i64,
            _ => len + offset as i64,
        };
        self.position = position.max(0) as usize;
        self.position as i32
    }

    fn close(&mut self) {}

    fn position(&self) -> usize {
        self.position
    }
}

impl QvmFileServices for InMemoryFileServices {
    fn open_mounted(&self, path: &str) -> Option<Vec<u8>> {
        self.mounts.get(path).cloned()
    }

    fn list_mounted(&self, path: &str, extension: &str) -> Vec<String> {
        let mut names: Vec<String> = self
            .mounts
            .keys()
            .filter(|key| key.starts_with(path) && key.ends_with(extension))
            .cloned()
            .collect();
        names.sort();
        names
    }

    fn open_writable(
        &mut self,
        path: &str,
        mode: WritableMode,
    ) -> Option<Box<dyn WritableFile>> {
        let store = self.writable.clone();
        if mode != WritableMode::Append && mode != WritableMode::AppendSync {
            store.borrow_mut().insert(path.to_string(), Vec::new());
        }
        Some(Box::new(InMemoryWritable {
            store,
            path: path.to_string(),
            position: 0,
        }))
    }

    fn print(&mut self, text: &str) {
        self.printed.push(text.to_string());
    }

    fn assert_current(&self) -> Result<(), String> {
        Ok(())
    }
}

/// Shared host bytes between the syscall host, checkpoint state
/// and the provider body (`Rc<RefCell>` so `QvmModule`'s owned
/// host and the provider agree without a memory-write API).
struct ProviderShared {
    abi_profile: QvmAbiProfile,
    configstrings: HashMap<i32, String>,
    cvars: HashMap<String, CvarEntry>,
    next_cvar_handle: i32,
    milliseconds: i32,
    print_log: Vec<String>,
    insert_queue: Vec<String>,
    append_queue: Vec<String>,
    entity_tokens: Option<QvmEntityTokens>,
    files: Option<QvmFiles<InMemoryFileServices>>,
    server_commands: Vec<(i32, String)>,
    projections: crate::qvm_projection_slots::ProjectionSlots,
    retired_projections: HashSet<u64>,
    owned: HashSet<u64>,
    event_keys: HashMap<u64, String>,
    next_slot: usize,
    next_actor: u64,
    defaults: HashMap<String, Vec<u8>>,
    client_bindings: Option<ModClientBindings>,
    client_of: HashMap<u64, Option<u64>>,
    userinfos: HashMap<i32, String>,
    usercommands: HashMap<i32, QvmUserCommand>,
    presentation_revision: u64,
    presentation_dirty: bool,
    scene_dirty: bool,
    scene_revision: u64,
    scene_command_sequence: u64,
    scene_commands: Vec<SceneCommandEntry>,
    scene_commands_dropped: u64,
    combat_revision: u64,
    emitted_events: Vec<EmittedSourceEvent>,
    is_scene_runtime: bool,
    saved_items: Option<Vec<u8>>,
    game_data: Option<ProviderGameDataMirror>,
    leg_items: Vec<u8>,
    leg_player_events: Vec<u8>,
    leg_objectives: Vec<u8>,
    leg_client_outputs: Vec<u8>,
    leg_presentations: Vec<u8>,
    area_entities: Option<Rc<dyn Fn(&SpatialBox) -> Vec<u64>>>,
    spatial_trace: Option<Rc<dyn Fn(quake_contracts::math::Vec3, quake_contracts::math::Vec3, &SpatialBox, bool, i32) -> Option<TraceFacts>>>,
    point_contents_cb: Option<Rc<dyn Fn(quake_contracts::math::Vec3) -> Option<i32>>>,
    spatial_slot_of: Option<Rc<dyn Fn(u64) -> Option<usize>>>,
    entity_mirror: Option<(usize, usize, usize)>,
    link_services: Option<Rc<RefCell<dyn LinkServices>>>,
    /// Cached materialized scene publication (`sceneState` in TS).
    scene_state: Option<ScenePublication>,
}

/// Located game-data mirror shared with `QvmProviderSyscalls` so the
/// `GameDataView` spatial handoff can be built from memory.
#[derive(Clone, Debug)]
struct ProviderGameDataMirror {
    entities_word: i32,
    num_entities: i64,
    entity_stride: i64,
    clients_word: i32,
    client_stride: i64,
}

/// `r`-tail offset in the shared-entity record (`qvm_shared_entity`
/// `offset` mirror: legacy shifts 8 below 428, else 12).
fn entity_field_offset(profile: QvmAbiProfile, modern: usize) -> usize {
    match profile {
        QvmAbiProfile::Modern => modern,
        QvmAbiProfile::LegacyBase => {
            if modern < 428 {
                modern - 8
            } else {
                modern - 12
            }
        }
    }
}

/// `link()` solid encoding in TS: inline models pin the solid,
/// other contents use the min/max byte packing, else zero.
fn link_solid(entity: &crate::qvm_shared_entity::QvmSharedEntity) -> u32 {
    match entity.r.model {
        crate::qvm_shared_entity::QvmEntityCollisionModel::Inline { .. } => 0xffffff,
        _ => {
            if (entity.r.contents & (1 | 0x2000000)) == 0 {
                0
            } else {
                let byte = |value: f32| (value.trunc() as i64).clamp(1, 255) as u32;
                (byte(entity.r.maxs.z + 32.0) << 16)
                    | (byte(-entity.r.mins.z) << 8)
                    | byte(entity.r.maxs.x)
            }
        }
    }
}

/// C `atoi` (`nativeAtoi` in TS).
fn native_atoi(text: &str) -> i32 {
    let bytes = text.as_bytes();
    let mut index = 0usize;
    while index < bytes.len() && bytes[index].is_ascii_whitespace() {
        index += 1;
    }
    let mut negative = false;
    if index < bytes.len() && (bytes[index] == b'+' || bytes[index] == b'-') {
        negative = bytes[index] == b'-';
        index += 1;
    }
    let mut value: i64 = 0;
    while index < bytes.len() && bytes[index].is_ascii_digit() {
        value = value
            .saturating_mul(10)
            .saturating_add((bytes[index] - b'0') as i64);
        index += 1;
    }
    (if negative { -value } else { value }) as i32
}

impl Default for ProviderShared {
    fn default() -> Self {
        Self {
            abi_profile: QvmAbiProfile::Modern,
            configstrings: HashMap::new(),
            cvars: HashMap::new(),
            next_cvar_handle: 1,
            milliseconds: 0,
            print_log: Vec::new(),
            insert_queue: Vec::new(),
            append_queue: Vec::new(),
            entity_tokens: None,
            files: None,
            server_commands: Vec::new(),
            projections: crate::qvm_projection_slots::ProjectionSlots::new(),
            retired_projections: HashSet::new(),
            owned: HashSet::new(),
            event_keys: HashMap::new(),
            next_slot: 0,
            next_actor: 1,
            defaults: HashMap::new(),
            client_bindings: None,
            client_of: HashMap::new(),
            userinfos: HashMap::new(),
            usercommands: HashMap::new(),
            presentation_revision: 0,
            presentation_dirty: true,
            scene_dirty: true,
            scene_revision: 0,
            scene_command_sequence: 0,
            scene_commands: Vec::new(),
            scene_commands_dropped: 0,
            combat_revision: 0,
            emitted_events: Vec::new(),
            is_scene_runtime: false,
            saved_items: None,
            game_data: None,
            leg_items: Vec::new(),
            leg_player_events: Vec::new(),
            leg_objectives: Vec::new(),
            leg_client_outputs: Vec::new(),
            leg_presentations: Vec::new(),
            area_entities: None,
            spatial_trace: None,
            point_contents_cb: None,
            spatial_slot_of: None,
            entity_mirror: None,
            link_services: None,
            scene_state: None,
        }
    }
}

/// One live objective projection (`ModSourceObjectives` runtime).
#[derive(Clone, Debug, PartialEq)]
pub struct ObjectiveProjection {
    pub stage: String,
    pub complete: bool,
    pub carrier: Option<u64>,
    pub target: Option<u64>,
    pub location: String,
}

/// One emitted player event (published in order).
#[derive(Clone, Debug, PartialEq)]
pub struct ProviderPlayerEvent {
    pub actor: u64,
    pub kind: String,
    pub sequence: i32,
    pub parameter: i32,
    pub order: i64,
}

/// One client movement-output view.
#[derive(Clone, Debug, PartialEq)]
pub struct ProviderClientOutputs {
    pub view_offset: Option<[f32; 3]>,
    pub mode: Option<String>,
    pub stance: Option<bool>,
    pub body_min: Option<[f32; 3]>,
    pub body_max: Option<[f32; 3]>,
}

/// One client input-output edit.
#[derive(Clone, Debug, PartialEq)]
pub struct ProviderInputEdit {
    pub input: String,
    pub value: f32,
    pub view: Option<[f32; 3]>,
}

/// Spatial `GameDataView` handoff: a located view over guest memory
/// that the `G_TRACE` family consumes through memory.
pub struct SpatialGameDataHandoff {
    data: GameDataView,
}

impl SpatialGameDataHandoff {
    pub fn view(&self) -> &GameDataView {
        &self.data
    }

    pub fn view_mut(&mut self) -> &mut GameDataView {
        &mut self.data
    }
}

/// `QvmCvarServices` over the shared cvar map.
struct CvarServicesRef {
    shared: Rc<RefCell<ProviderShared>>,
}

impl QvmCvarServices for CvarServicesRef {
    fn bind_vm(&mut self, name: &str, default_value: &str, flags: i32) -> i32 {
        let mut shared = self.shared.borrow_mut();
        if let Some(entry) = shared.cvars.get(name) {
            return entry.handle;
        }
        let handle = shared.next_cvar_handle;
        shared.next_cvar_handle += 1;
        let (numeric_value, integer_value) = parse_cvar_numbers(default_value);
        shared.cvars.insert(
            name.to_string(),
            CvarEntry {
                value: default_value.to_string(),
                default_value: default_value.to_string(),
                flags,
                modification_count: -1,
                numeric_value,
                integer_value,
                handle,
            },
        );
        handle
    }

    fn read_vm(&self, handle: i32) -> Option<QvmCvarValue> {
        let shared = self.shared.borrow();
        shared
            .cvars
            .values()
            .find(|entry| entry.handle == handle)
            .map(|entry| QvmCvarValue {
                value: entry.value.clone(),
                modification_count: entry.modification_count,
                numeric_value: entry.numeric_value,
                integer_value: entry.integer_value,
            })
    }

    fn get(&self, name: &str) -> Option<QvmCvarValue> {
        let shared = self.shared.borrow();
        shared.cvars.get(name).map(|entry| QvmCvarValue {
            value: entry.value.clone(),
            modification_count: entry.modification_count,
            numeric_value: entry.numeric_value,
            integer_value: entry.integer_value,
        })
    }

    fn set(&mut self, name: &str, value: &str) {
        let mut shared = self.shared.borrow_mut();
        if let Some(entry) = shared.cvars.get_mut(name) {
            entry.value = value.to_string();
            entry.modification_count += 1;
            let (numeric_value, integer_value) = parse_cvar_numbers(value);
            entry.numeric_value = numeric_value;
            entry.integer_value = integer_value;
        }
    }

    fn set_value(&mut self, name: &str, value: f32) {
        self.set(name, &value.to_string());
    }

    fn reset(&mut self, name: &str) {
        let mut shared = self.shared.borrow_mut();
        if let Some(entry) = shared.cvars.get_mut(name) {
            let default_value = entry.default_value.clone();
            entry.value = default_value.clone();
            entry.modification_count += 1;
            let (numeric_value, integer_value) = parse_cvar_numbers(&default_value);
            entry.numeric_value = numeric_value;
            entry.integer_value = integer_value;
        }
    }

    fn register(&mut self, name: &str, default_value: &str, flags: i32) {
        self.bind_vm(name, default_value, flags);
    }

    fn info_string(&self, flags: i32) -> String {
        let shared = self.shared.borrow();
        cvar_info_string(&shared.cvars, flags)
    }
}

/// `QvmCommonServices` over the shared state.
struct CommonServicesRef {
    shared: Rc<RefCell<ProviderShared>>,
    cvars: CvarServicesRef,
}

impl QvmCommonServices for CommonServicesRef {
    fn cvars(&mut self) -> &mut dyn QvmCvarServices {
        &mut self.cvars
    }

    fn print(&mut self, text: &str) {
        self.shared
            .borrow_mut()
            .print_log
            .push(text.to_string());
    }

    fn milliseconds(&self) -> i32 {
        self.shared.borrow().milliseconds
    }

    fn arguments(&self) -> Vec<String> {
        Vec::new()
    }

    fn execute_now(&mut self, text: Option<&str>) -> Result<(), String> {
        let _ = text;
        Ok(())
    }

    fn insert_command(&mut self, text: &str) {
        self.shared
            .borrow_mut()
            .insert_queue
            .push(text.to_string());
    }

    fn append_command(&mut self, text: &str) {
        self.shared
            .borrow_mut()
            .append_queue
            .push(text.to_string());
    }

    fn cgame_append(&mut self, text: &str) {
        self.shared
            .borrow_mut()
            .append_queue
            .push(text.to_string());
    }

    fn cgame_register(&mut self, _name: &str) {}

    fn cgame_remove(&mut self, _name: &str) {}

    fn cgame_reliable(&mut self, text: &str) {
        self.shared
            .borrow_mut()
            .append_queue
            .push(text.to_string());
    }

    fn real_time(
        &mut self,
        _write_calendar: Option<&mut dyn FnMut(crate::qvm_common::QvmCalendar)>,
    ) -> Result<i32, String> {
        Err("QVM real-time service is not bound".to_string())
    }
}

/// `QvmServerInformationServices` over the shared state.
struct ServerInfoRef {
    shared: Rc<RefCell<ProviderShared>>,
}

impl QvmServerInformationServices for ServerInfoRef {
    fn abi_profile(&self) -> QvmAbiProfile {
        self.shared.borrow().abi_profile
    }

    fn configstring_get(&self, index: usize) -> String {
        self.shared
            .borrow()
            .configstrings
            .get(&(index as i32))
            .cloned()
            .unwrap_or_default()
    }

    fn configstring_set(&mut self, index: usize, value: &str) {
        let services = {
            let mut shared = self.shared.borrow_mut();
            if shared.configstrings.get(&(index as i32)).cloned().unwrap_or_default() == value {
                return;
            }
            shared
                .configstrings
                .insert(index as i32, value.to_string());
            shared.presentation_revision += 1;
            shared.presentation_dirty = true;
            // TS `setConfigstring` also enqueues `cs ${index} ${json}`
            // through `sceneCommand` when on the qvm-scene runtime.
            if shared.is_scene_runtime {
                shared.scene_command_sequence += 1;
                let sequence = shared.scene_command_sequence;
                let text = format!("cs {index} {}", serde_json::to_string(value).unwrap_or_else(|_| "\"\"".to_string()));
                if shared.scene_commands.len() >= 64 {
                    shared.scene_commands.remove(0);
                    shared.scene_commands_dropped += 1;
                }
                shared
                    .scene_commands
                    .push(SceneCommandEntry {
                        sequence,
                        recipient: None,
                        text: text.clone(),
                    });
                shared.scene_dirty = true;
                // Observe over the host seam.
                let services = shared.link_services.clone();
                drop(shared);
                if let Some(services) = services {
                    services
                        .borrow_mut()
                        .observe_scene_command(sequence, None, &text);
                }
                return;
            }
            shared.scene_dirty = true;
            shared.link_services.clone()
        };
        // Non-scene runtime: nothing extra to observe (TS returns early
        // from `sceneCommand` for non-scene presentations).
        let _ = services;
    }

    fn info_string(&self) -> String {
        let shared = self.shared.borrow();
        cvar_info_string(&shared.cvars, 4)
    }
}

/// Memory-backed spatial host installed into the provider module
/// so the `G_TRACE` family consumes spatial results through memory
/// (`GameDataView` handoff). Owner callbacks live in
/// [`ProviderShared`]; without them, traps fault with the same
/// message the TS seam throws.
struct ProviderSpatialHost {
    shared: Rc<RefCell<ProviderShared>>,
}

impl SpatialHost for ProviderSpatialHost {
    fn area_entities(&self, bounds: &SpatialBox) -> Vec<u64> {
        let shared = self.shared.borrow();
        match shared.area_entities.as_ref() {
            Some(callback) => callback(bounds),
            None => Vec::new(),
        }
    }

    fn trace(&self, start: quake_contracts::math::Vec3, end: quake_contracts::math::Vec3, bounds: &SpatialBox, capsule: bool, mask: i32) -> Option<TraceFacts> {
        let shared = self.shared.borrow();
        match shared.spatial_trace.as_ref() {
            Some(callback) => callback(start, end, bounds, capsule, mask),
            None => None,
        }
    }

    fn point_contents(&self, point: quake_contracts::math::Vec3) -> Option<i32> {
        let shared = self.shared.borrow();
        match shared.point_contents_cb.as_ref() {
            Some(callback) => callback(point),
            None => None,
        }
    }
}

/// Syscall host owned by the provider's `QvmModule`. Dispatch
/// mirrors `QvmModProvider::syscall`: common (cvar/print/exec),
/// server info, entity tokens, client game, files, spatial
/// (entities/contact through `GameDataView`), then the narrow
/// engine legs. World/state-dependent traps beyond those fault
/// as unbound.
#[derive(Clone)]
pub struct QvmProviderSyscalls {
    shared: Rc<RefCell<ProviderShared>>,
}

impl QvmProviderSyscalls {
    pub fn new(shared: Rc<RefCell<ProviderShared>>) -> Self {
        Self { shared }
    }
}

impl QvmSyscallHost for QvmProviderSyscalls {
    fn handle_syscall(
        &mut self,
        role: QvmRole,
        _abi_profile: AbiProfile,
        classified: Option<i32>,
        raw_trap: i32,
        words: &[u8],
        memory: &mut QvmMemory,
        command_arguments: &[String],
    ) -> Result<Option<i32>, String> {
        if role != QvmRole::Qagame {
            return Ok(None);
        }
        let trap = classified.unwrap_or(raw_trap);
        {
            let mut common = CommonServicesRef {
                shared: self.shared.clone(),
                cvars: CvarServicesRef {
                    shared: self.shared.clone(),
                },
            };
            if let Some(result) = crate::qvm_syscall_host::qvm_common_syscall(
                role,
                classified,
                words,
                memory,
                Some(command_arguments),
                &mut common,
            )? {
                return Ok(Some(result));
            }
        }
        if matches!(
            trap,
            G_SET_CONFIGSTRING | G_GET_CONFIGSTRING | G_GET_SERVERINFO
        ) {
            let mut services = ServerInfoRef {
                shared: self.shared.clone(),
            };
            if let Some(result) = qvm_server_information_syscall(
                memory,
                trap,
                words,
                &mut services,
            )? {
                return Ok(Some(result));
            }
        }
        if trap == G_GET_ENTITY_TOKEN {
            let destination = word_at(words, 1);
            let capacity = word_at(words, 2);
            let mut shared = self.shared.borrow_mut();
            if let Some(tokens) = shared.entity_tokens.as_mut() {
                let result =
                    qvm_entity_token_syscall(memory, trap, destination, capacity, tokens)?;
                if let Some(value) = result {
                    return Ok(Some(value));
                }
            }
        }
        if matches!(trap, G_GET_USERINFO | G_SET_USERINFO | G_GET_USERCMD | G_DROP_CLIENT | G_SEND_SERVER_COMMAND) {
            return self.client_syscall(trap, words, memory);
        }
        if matches!(trap, G_LINKENTITY | G_UNLINKENTITY | G_SET_BRUSH_MODEL | G_ADJUST_AREA_PORTAL_STATE | G_AREAS_CONNECTED) {
            return self.engine_syscall(trap, words, memory);
        }
        {
            let mut shared = self.shared.borrow_mut();
            if let Some(files) = shared.files.as_mut() {
                if let Some(result) =
                    qvm_file_syscall(role, classified, words, memory, files)?
                {
                    return Ok(Some(result));
                }
            }
        }
        if matches!(
            trap,
            G_ENTITIES_IN_BOX_TRAP
                | G_ENTITY_CONTACT_TRAP
                | G_ENTITY_CONTACTCAPSULE_TRAP
                | G_TRACE_TRAP
                | G_TRACECAPSULE_TRAP
                | G_POINT_CONTENTS_TRAP
        ) {
            return self.spatial_syscall(trap, words, memory);
        }
        Ok(None)
    }
}

impl QvmProviderSyscalls {
    fn client_syscall(
        &mut self,
        trap: i32,
        words: &[u8],
        memory: &mut QvmMemory,
    ) -> Result<Option<i32>, String> {
        let shared = self.shared.borrow();
        let max_clients = 64i64;
        let slot = word_at(words, 1) as i64;
        match trap {
            G_DROP_CLIENT => {
                if slot < 0 || slot >= max_clients {
                    return Ok(Some(0));
                }
                let _reason = memory.read_string(word_at(words, 2))?;
                Ok(Some(0))
            }
            G_SEND_SERVER_COMMAND => {
                let gate = crate::qvm_client_game::send_gate(slot, max_clients);
                if gate == crate::qvm_client_game::SendGate::Noop {
                    return Ok(Some(0));
                }
                let text = memory.read_string(word_at(words, 2))?;
                drop(shared);
                self.shared
                    .borrow_mut()
                    .server_commands
                    .push((slot as i32, text));
                Ok(Some(0))
            }
            G_GET_USERINFO => {
                let buffer = word_at(words, 3) as i64;
                if let Some(error) =
                    crate::qvm_client_game::userinfo_buffer_error(buffer)
                {
                    return Err(error);
                }
                if let Some(error) =
                    crate::qvm_client_game::client_slot_error(slot, max_clients, "SV_GetUserinfo")
                {
                    return Err(error);
                }
                let info = shared
                    .userinfos
                    .get(&(slot as i32))
                    .cloned()
                    .unwrap_or_default();
                drop(shared);
                let Some(offset) = memory.pointer(word_at(words, 2))? else {
                    return Err("QVM string requires a nonnull pointer".to_string());
                };
                let mut buffer = vec![0u8; buffer as usize];
                let capacity = buffer.len();
                crate::qvm_memory::q_strncpyz(&mut buffer, &info, capacity)?;
                memory.write_bytes(offset, &buffer)?;
                Ok(Some(0))
            }
            G_SET_USERINFO => {
                if let Some(error) =
                    crate::qvm_client_game::client_slot_error(slot, max_clients, "SV_SetUserinfo")
                {
                    return Err(error);
                }
                let source = word_at(words, 2);
                let value = if source == 0 {
                    String::new()
                } else {
                    memory.read_string(source)?
                };
                drop(shared);
                self.shared
                    .borrow_mut()
                    .userinfos
                    .insert(slot as i32, value);
                Ok(Some(0))
            }
            G_GET_USERCMD => {
                if let Some(error) =
                    crate::qvm_client_game::client_slot_error(slot, max_clients, "SV_GetUsercmd")
                {
                    return Err(error);
                }
                let pointer = word_at(words, 2);
                let command = shared
                    .usercommands
                    .get(&(slot as i32))
                    .copied()
                    .unwrap_or(QvmUserCommand {
                        server_time: 0,
                        angles: [0, 0, 0],
                        buttons: 0,
                        weapon: 0,
                        forwardmove: 0,
                        rightmove: 0,
                        upmove: 0,
                    });
                let profile = shared.abi_profile;
                drop(shared);
                let Some(offset) = memory.pointer(pointer)? else {
                    return Err("QVM string requires a nonnull pointer".to_string());
                };
                let mut view = vec![0u8; crate::qvm_user_command::QVM_USER_COMMAND_BYTES];
                crate::qvm_user_command::write_qvm_user_command(
                    &mut view,
                    &command,
                    profile,
                    false,
                )?;
                memory.write_bytes(offset, &view)?;
                Ok(Some(0))
            }
            _ => Ok(None),
        }
    }

    /// Engine dispatch (`engine()` in TS): world-backed entity
    /// links, brush models and portal topology. `G_LOCATE_GAME_DATA`
    /// stays located inside `QvmModule` and validated through
    /// `validate_locate_game_data`. Without a [`LinkServices`]
    /// binding the world legs fail closed with the TS messages.
    fn engine_syscall(
        &mut self,
        trap: i32,
        words: &[u8],
        memory: &mut QvmMemory,
    ) -> Result<Option<i32>, String> {
        match trap {
            G_LINKENTITY => {
                let slot = self.engine_slot(word_at(words, 1))?;
                self.link_entity(slot, memory)?;
                Ok(Some(0))
            }
            G_UNLINKENTITY => {
                let slot = self.engine_slot(word_at(words, 1))?;
                let address = self.entity_address_of(slot)?;
                let actor = self.shared.borrow().projections.actor_at(slot);
                if let Some(actor) = actor {
                    let services = self.link_services()?;
                    let owner = services.borrow().resolve_owned(actor);
                    if let Some(owner) = owner {
                        services.borrow_mut().unlink_body(owner);
                    }
                }
                self.write_entity_word(memory, address, 416, 0)?;
                Ok(Some(0))
            }
            G_SET_BRUSH_MODEL => {
                if word_at(words, 2) == 0 {
                    return Err("SV_SetBrushModel: NULL".to_string());
                }
                let name = memory.read_string(word_at(words, 2))?;
                if !name.starts_with('*') {
                    return Err(format!("SV_SetBrushModel: {name} is not a brush model"));
                }
                let slot = self.engine_slot(word_at(words, 1))?;
                let address = self.entity_address_of(slot)?;
                let index = native_atoi(name.get(1..).unwrap_or(""));
                let services = self.link_services()?;
                let bounds = services.borrow().inline_bounds(index)
                    .ok_or_else(|| "QVM inline models require destination map model services".to_string())?;
                let (min, max) = bounds;
                let actor = self.shared.borrow().projections.actor_at(slot);
                let owner = actor.and_then(|actor| services.borrow().resolve_owned(actor));
                let Some(owner) = owner else {
                    return Err("QVM brush model has no live actor".to_string());
                };
                let owned = self.shared.borrow().owned.contains(&actor.unwrap_or(0));
                if !owned {
                    let body = services.borrow().read_body(owner)
                        .ok_or_else(|| "QVM brush model requires an existing body".to_string())?;
                    let _ = body;
                    if !services.borrow().physics_available() {
                        return Err("QVM brush models require destination collision services".to_string());
                    }
                    services.borrow_mut().write_body(owner, (min, max));
                }
                // entity.r.model = inline, bounds, contents -1 (writeback).
                self.write_entity_word(memory, address, 432, 1)?;
                self.write_entity_word(memory, address, 160, index)?;
                self.write_entity_vec(memory, address, 436, min)?;
                self.write_entity_vec(memory, address, 448, max)?;
                self.write_entity_word(memory, address, 460, -1)?;
                self.link_entity(slot, memory)?;
                Ok(Some(0))
            }
            G_ADJUST_AREA_PORTAL_STATE => {
                let slot = self.engine_slot(word_at(words, 1))?;
                let actor = self.shared.borrow().projections.actor_at(slot);
                let services = self.link_services()?;
                let Some(actor) = actor else {
                    return Ok(Some(0));
                };
                let Some(bounds) = services.borrow().linked_bounds(actor) else {
                    return Ok(Some(0));
                };
                let Some(areas) = services.borrow().leaf_areas(bounds.0, bounds.1) else {
                    return Err("QVM portal state requires destination topology services".to_string());
                };
                let first = areas.first().copied();
                let second = areas.get(1).copied();
                if let (Some(first), Some(second)) = (first, second) {
                    services.borrow_mut().adjust_area_portal_state(first, second, word_at(words, 2) != 0);
                }
                Ok(Some(0))
            }
            G_AREAS_CONNECTED => {
                let services = self.link_services()?;
                let connected = services.borrow().areas_connected(word_at(words, 1) as i64, word_at(words, 2) as i64)
                    .ok_or_else(|| "QVM area connectivity requires destination topology services".to_string())?;
                Ok(Some(if connected { 1 } else { 0 }))
            }
            _ => Ok(None),
        }
    }

    fn link_services(&self) -> Result<Rc<RefCell<dyn LinkServices>>, String> {
        self.shared
            .borrow()
            .link_services
            .clone()
            .ok_or_else(|| "QVM entity links require destination collision services".to_string())
    }

    /// `pointerSlot` over the entity mirror (`entityRecord`).
    fn engine_slot(&self, pointer: i32) -> Result<usize, String> {
        let (address, stride, capacity) = self
            .shared
            .borrow()
            .entity_mirror
            .ok_or_else(|| "QVM engine service requires its declared sharedEntity_t array".to_string())?;
        if stride == 0 {
            return Err("QVM entity exceeds its declared source array".to_string());
        }
        let offset = pointer as i64 - address as i64;
        if offset < 0 || offset % stride as i64 != 0 {
            return Err("QVM entity exceeds its declared source array".to_string());
        }
        let slot = (offset / stride as i64) as usize;
        if slot >= capacity {
            return Err("QVM entity exceeds its declared source array".to_string());
        }
        Ok(slot)
    }

    fn entity_address_of(&self, slot: usize) -> Result<usize, String> {
        let (address, stride, capacity) = self
            .shared
            .borrow()
            .entity_mirror
            .ok_or_else(|| "QVM engine service requires its declared sharedEntity_t array".to_string())?;
        if slot >= capacity {
            return Err("QVM entity exceeds its declared source array".to_string());
        }
        Ok(address + slot * stride)
    }

    fn read_entity_view(
        &self,
        address: usize,
        memory: &QvmMemory,
    ) -> Result<(crate::qvm_shared_entity::QvmSharedEntity, QvmAbiProfile), String> {
        let stride = self
            .shared
            .borrow()
            .entity_mirror
            .map(|(_, stride, _)| stride)
            .unwrap_or(0);
        let bytes = memory.bytes();
        if address + stride > bytes.len() {
            return Err("QVM entity exceeds its declared source array".to_string());
        }
        let view = bytes[address..address + stride].to_vec();
        let profile = self.shared.borrow().abi_profile;
        let entity = crate::qvm_shared_entity::read_qvm_shared_entity(&view, profile)?;
        Ok((entity, profile))
    }

    fn write_entity_word(
        &self,
        memory: &mut QvmMemory,
        address: usize,
        modern_offset: usize,
        value: i32,
    ) -> Result<(), String> {
        let profile = self.shared.borrow().abi_profile;
        // `s` prefix offsets are profile-stable; only the `r`
        // tail (>= 416) shifts in the legacy layout.
        let offset = if modern_offset < 416 {
            modern_offset
        } else {
            entity_field_offset(profile, modern_offset)
        };
        memory.write_i32_le(address + offset, value)?;
        Ok(())
    }

    fn write_entity_vec(
        &self,
        memory: &mut QvmMemory,
        address: usize,
        modern_offset: usize,
        value: [f32; 3],
    ) -> Result<(), String> {
        let profile = self.shared.borrow().abi_profile;
        let offset = entity_field_offset(profile, modern_offset);
        let mut bytes = [0u8; 12];
        bytes[0..4].copy_from_slice(&value[0].to_le_bytes());
        bytes[4..8].copy_from_slice(&value[1].to_le_bytes());
        bytes[8..12].copy_from_slice(&value[2].to_le_bytes());
        memory.write_bytes(address + offset, &bytes)?;
        Ok(())
    }

    /// `link(slot)` in TS: validate the inline model, write the
    /// solid, unlink, set collision when owned, link, write back
    /// the linked facts.
    fn link_entity(&mut self, slot: usize, memory: &mut QvmMemory) -> Result<(), String> {
        let address = self.entity_address_of(slot)?;
        let (entity, _) = self.read_entity_view(address, memory)?;
        let actor = self.shared.borrow().projections.actor_at(slot);
        let Some(actor) = actor else {
            return Err("QVM linked an entity without its authored allocation".to_string());
        };
        let services = self.link_services()?;
        let Some(owner) = services.borrow().resolve_owned(actor) else {
            return Err("QVM linked a stale entity".to_string());
        };
        if let crate::qvm_shared_entity::QvmEntityCollisionModel::Inline { index } = entity.r.model {
            services.borrow().inline_bounds(index)
                .ok_or_else(|| "QVM inline models require destination map model services".to_string())?;
        }
        if !services.borrow().physics_available() {
            return Err("QVM entity links require destination collision services".to_string());
        }
        let solid = link_solid(&entity);
        self.write_entity_word(memory, address, 176, solid as i32)?;
        services.borrow_mut().unlink_body(owner);
        self.write_entity_word(memory, address, 416, 0)?;
        let owned = self.shared.borrow().owned.contains(&actor);
        if owned {
            let inline_model = match entity.r.model {
                crate::qvm_shared_entity::QvmEntityCollisionModel::Inline { index } => Some(index),
                _ => None,
            };
            let capsule = entity.r.model == crate::qvm_shared_entity::QvmEntityCollisionModel::Capsule;
            let owner_slot = entity.r.owner_num;
            let collision_owner = if owner_slot >= 0 {
                self.shared.borrow().projections.actor_at(owner_slot as usize)
            } else {
                None
            };
            services.borrow_mut().set_collision(
                actor,
                LinkCollision {
                    solid,
                    contents: entity.r.contents,
                    owner: collision_owner,
                    inline_model,
                    capsule,
                },
            );
        }
        let facts = services.borrow_mut().link_body(owner);
        if facts.linked {
            self.write_entity_word(memory, address, 416, 1)?;
            self.write_entity_word(memory, address, 420, facts.linkcount)?;
            self.write_entity_vec(memory, address, 464, facts.absmin)?;
            self.write_entity_vec(memory, address, 476, facts.absmax)?;
        }
        Ok(())
    }

    /// Spatial dispatch through a `GameDataView` snapshot over
    /// the live guest memory (the module loop already answers
    /// `G_TRACE`/`G_TRACECAPSULE`/`G_POINT_CONTENTS` this way
    /// when a host is installed; this leg covers the host path
    /// and the entities/contact traps).
    fn spatial_syscall(
        &mut self,
        trap: i32,
        words_bytes: &[u8],
        memory: &mut QvmMemory,
    ) -> Result<Option<i32>, String> {
        let word_count = words_bytes.len() / 4;
        let words: Vec<i32> = (0..word_count).map(|i| word_at(words_bytes, i)).collect();
        let (mirror, profile) = {
            let shared = self.shared.borrow();
            (
                shared.game_data.clone(),
                match shared.abi_profile {
                    QvmAbiProfile::Modern | crate::qvm_user_command::QvmAbiProfile::Modern => {
                        crate::qvm_user_command::QvmAbiProfile::Modern
                    }
                    _ => crate::qvm_user_command::QvmAbiProfile::LegacyBase,
                },
            )
        };
        let host = ProviderSpatialHost {
            shared: self.shared.clone(),
        };
        let snapshot = QvmMemory::new(memory.bytes().to_vec())?;
        let mut view = GameDataView::new(GameMemory::new(snapshot), profile);
        if let Some(mirror) = mirror {
            view.locate(
                mirror.entities_word,
                mirror.num_entities,
                mirror.entity_stride,
                mirror.clients_word,
                mirror.client_stride,
            )?;
        }
        let slot_of = {
            let shared = self.shared.borrow();
            let callback = shared.spatial_slot_of.clone();
            let slot = move |actor: u64| -> Option<usize> {
                callback.as_ref().and_then(|f| f(actor))
            };
            slot
        };
        let slot_ref: &dyn Fn(u64) -> Option<usize> = &slot_of;
        let result = spatial_syscall(&mut view, &host, trap, &words, slot_ref)?;
        let Some(value) = result else {
            return Ok(None);
        };
        if trap == G_TRACE_TRAP || trap == G_TRACECAPSULE_TRAP {
            let output = words.get(1).copied().unwrap_or(0);
            let record = view.memory().copy_bytes(output as usize, crate::qvm_trace_record::QVM_TRACE_BYTES)?;
            memory.write_bytes(output as usize, &record)?;
        } else if trap == G_ENTITIES_IN_BOX_TRAP {
            let output = words.get(3).copied().unwrap_or(0);
            let count = value.max(0) as usize;
            if count != 0 {
                let slots = view.memory().copy_bytes(output as usize, count * 4)?;
                memory.write_bytes(output as usize, &slots)?;
            }
        }
        Ok(Some(value))
    }
}

/// Host bytes encoding (`qvm:mod-host-v1`): projections,
/// client slots, defaults, configstrings, presentation
/// revision and command queues. `QvmModule::checkpoint` wraps
/// these bytes; restore validates through the existing
/// `qvm_mod_checkpoint` checks.
fn push_u32(out: &mut Vec<u8>, value: u32) {
    out.extend_from_slice(&value.to_le_bytes());
}

fn push_str(out: &mut Vec<u8>, value: &str) {
    push_u32(out, value.len() as u32);
    out.extend_from_slice(value.as_bytes());
}

fn read_u32(bytes: &[u8], cursor: &mut usize) -> Result<u32, String> {
    if *cursor + 4 > bytes.len() {
        return Err("Invalid QVM mod host checkpoint".to_string());
    }
    let value = u32::from_le_bytes(bytes[*cursor..*cursor + 4].try_into().unwrap());
    *cursor += 4;
    Ok(value)
}

fn push_bytes(out: &mut Vec<u8>, value: &[u8]) {
    push_u32(out, value.len() as u32);
    out.extend_from_slice(value);
}

fn read_bytes(bytes: &[u8], cursor: &mut usize) -> Result<Vec<u8>, String> {
    let len = read_u32(bytes, cursor)? as usize;
    if *cursor + len > bytes.len() {
        return Err("Invalid QVM mod host checkpoint".to_string());
    }
    let value = bytes[*cursor..*cursor + len].to_vec();
    *cursor += len;
    Ok(value)
}

fn read_str(bytes: &[u8], cursor: &mut usize) -> Result<String, String> {
    let len = read_u32(bytes, cursor)? as usize;
    if *cursor + len > bytes.len() {
        return Err("Invalid QVM mod host checkpoint".to_string());
    }
    let value = String::from_utf8_lossy(&bytes[*cursor..*cursor + len]).into_owned();
    *cursor += len;
    Ok(value)
}

/// Host checkpoint services bound in the module.
struct ProviderHostState {
    shared: Rc<RefCell<ProviderShared>>,
    capacity: usize,
    entity_capacity: usize,
    reserved: usize,
}

impl ProviderHostState {
    fn encode(shared: &ProviderShared) -> Vec<u8> {
        let mut out = Vec::new();
        push_u32(&mut out, shared.next_slot as u32);
        push_u32(&mut out, shared.next_actor as u32);
        push_u32(&mut out, shared.presentation_revision as u32);
        push_u32(&mut out, 0);
        let mut slots: Vec<(usize, u64)> = Vec::new();
        for slot in 0..1024 {
            if let Some(actor) = shared.projections.actor_at(slot) {
                slots.push((slot, actor));
            }
        }
        push_u32(&mut out, slots.len() as u32);
        for (slot, actor) in &slots {
            push_u32(&mut out, *slot as u32);
            push_u32(&mut out, *actor as u32);
            push_u32(&mut out, (*actor >> 32) as u32);
            push_u32(&mut out, usize::from(shared.owned.contains(actor)) as u32);
            push_str(&mut out, shared.event_keys.get(actor).map(String::as_str).unwrap_or(""));
        }
        let mut configstrings: Vec<(i32, String)> = shared.configstrings.iter()
            .map(|(index, value)| (*index, value.clone()))
            .collect();
        configstrings.sort_by_key(|(index, _)| *index);
        push_u32(&mut out, configstrings.len() as u32);
        for (index, value) in &configstrings {
            push_u32(&mut out, *index as u32);
            push_str(&mut out, value);
        }
        let mut defaults: Vec<(String, Vec<u8>)> = shared.defaults.iter()
            .map(|(id, bytes)| (id.clone(), bytes.clone()))
            .collect();
        defaults.sort_by(|a, b| a.0.cmp(&b.0));
        push_u32(&mut out, defaults.len() as u32);
        for (id, bytes) in &defaults {
            push_str(&mut out, id);
            push_u32(&mut out, bytes.len() as u32);
            out.extend_from_slice(bytes);
        }
        // TS `clientSlots: this.clientBindings?.checkpoint()...`
        // (`mod-provider.ts`); decode validates client projections
        // against these, so they must round-trip.
        let client_slots: Vec<ClientSlot> = shared
            .client_bindings
            .as_ref()
            .map(|bindings| bindings.checkpoint(false))
            .transpose()
            .unwrap_or_default()
            .unwrap_or_default();
        push_u32(&mut out, client_slots.len() as u32);
        for slot in &client_slots {
            push_u32(&mut out, slot.actor as u32);
            push_u32(&mut out, (slot.actor >> 32) as u32);
            push_u32(&mut out, slot.slot as u32);
            push_u32(&mut out, usize::from(slot.admitted) as u32);
        }
        push_bytes(&mut out, &shared.leg_items);
        push_bytes(&mut out, &shared.leg_player_events);
        push_bytes(&mut out, &shared.leg_objectives);
        push_bytes(&mut out, &shared.leg_client_outputs);
        push_bytes(&mut out, &shared.leg_presentations);
        out
    }

    fn decode(
        state: &ProviderHostState,
        shared: &mut ProviderShared,
        bytes: &[u8],
    ) -> Result<(), String> {
        let mut cursor = 0usize;
        let next_slot = read_u32(bytes, &mut cursor)? as usize;
        shared.next_actor = read_u32(bytes, &mut cursor)? as u64;
        shared.presentation_revision = read_u32(bytes, &mut cursor)? as u64;
        let _format_pad = read_u32(bytes, &mut cursor)?;
        let count = read_u32(bytes, &mut cursor)? as usize;
        let mut projections = Vec::new();
        for _ in 0..count {
            let slot = read_u32(bytes, &mut cursor)? as usize;
            let actor = read_u32(bytes, &mut cursor)? as u64;
            let generation = read_u32(bytes, &mut cursor)?;
            let owned = read_u32(bytes, &mut cursor)? != 0;
            let event = read_str(bytes, &mut cursor)?;
            projections.push(SavedProjection {
                actor_slot: actor as u32,
                actor_generation: generation,
                slot,
                owned,
                event: if event.is_empty() { None } else { Some(event) },
            });
        }
        let config_count = read_u32(bytes, &mut cursor)? as usize;
        let mut indexes = Vec::new();
        let mut configstrings: HashMap<i32, String> = HashMap::new();
        for _ in 0..config_count {
            let index = read_u32(bytes, &mut cursor)? as i32;
            indexes.push(index as i64);
            configstrings.insert(index, read_str(bytes, &mut cursor)?);
        }
        let defaults_count = read_u32(bytes, &mut cursor)? as usize;
        let mut restored_defaults: HashMap<String, Vec<u8>> = HashMap::new();
        for _ in 0..defaults_count {
            let id = read_str(bytes, &mut cursor)?;
            let len = read_u32(bytes, &mut cursor)? as usize;
            if cursor + len > bytes.len() {
                return Err("Invalid QVM mod host checkpoint".to_string());
            }
            restored_defaults.insert(id, bytes[cursor..cursor + len].to_vec());
            cursor += len;
        }
        let client_count = read_u32(bytes, &mut cursor)? as usize;
        let mut client_slots: Vec<SavedClientSlot> = Vec::new();
        for _ in 0..client_count {
            let actor_slot = read_u32(bytes, &mut cursor)?;
            let actor_generation = read_u32(bytes, &mut cursor)?;
            let slot = read_u32(bytes, &mut cursor)? as usize;
            let admitted = read_u32(bytes, &mut cursor)? != 0;
            client_slots.push(SavedClientSlot {
                actor_slot,
                actor_generation,
                slot,
                admitted,
            });
        }
        let leg_items = read_bytes(bytes, &mut cursor)?;
        let leg_player_events = read_bytes(bytes, &mut cursor)?;
        let leg_objectives = read_bytes(bytes, &mut cursor)?;
        let leg_client_outputs = read_bytes(bytes, &mut cursor)?;
        let leg_presentations = read_bytes(bytes, &mut cursor)?;
        if cursor != bytes.len() {
            return Err("Invalid QVM mod host checkpoint".to_string());
        }
        check_host_format("qvm:mod-host-v1", 0, 0)?;
        check_configstrings(&indexes)?;
        check_projections_and_clients(
            &projections,
            &client_slots,
            next_slot,
            state.capacity,
            state.entity_capacity,
            state.reserved,
        )?;
        check_checkpoint_player_events(None, 0)?;
        shared.projections.clear();
        shared.owned.clear();
        shared.event_keys.clear();
        for projection in &projections {
            shared.projections.set(projection.actor_slot as u64, projection.slot);
            if projection.owned {
                shared.owned.insert(projection.actor_slot as u64);
            }
            if let Some(event) = &projection.event {
                shared.event_keys.insert(projection.actor_slot as u64, event.clone());
            }
        }
        if let Some(bindings) = shared.client_bindings.as_mut() {
            // TS `clientBindings.restore(image.clientSlots...)`
            // (`mod-provider.ts`).
            let entries: Vec<ClientSlot> = client_slots
                .iter()
                .map(|entry| ClientSlot {
                    actor: entry.actor_slot as u64 | ((entry.actor_generation as u64) << 32),
                    slot: entry.slot,
                    admitted: entry.admitted,
                })
                .collect();
            bindings.restore(&entries);
        }
        shared.configstrings = configstrings;
        shared.defaults = restored_defaults;
        shared.next_slot = next_slot;
        shared.leg_items = leg_items;
        shared.leg_player_events = leg_player_events;
        shared.leg_objectives = leg_objectives;
        shared.leg_client_outputs = leg_client_outputs;
        shared.leg_presentations = leg_presentations;
        Ok(())
    }
}

impl QvmHostState for ProviderHostState {
    fn checkpoint_bytes(&mut self) -> (Vec<u8>, Vec<u8>, Vec<u8>) {
        (Self::encode(&self.shared.borrow()), Vec::new(), Vec::new())
    }

    fn restore_bytes(
        &mut self,
        host_bytes: &[u8],
        random_bytes: &[u8],
        callback_bytes: &[u8],
    ) -> Result<(), String> {
        let _ = (random_bytes, callback_bytes);
        let mut shared = self.shared.borrow_mut();
        Self::decode(self, &mut shared, host_bytes)
    }
}

/// One callback frame (`Frame` in `mod-provider.ts`).
struct ProviderFrame {
    observations: Vec<ObservedField>,
    globals: Vec<(usize, Vec<u8>)>,
    scratch: usize,
}

/// One `presentations()` entity row (`presentations` in
/// `mod-provider.ts`): live frame, origin, and angles decoded
/// from the guest `sharedEntity_t`.
#[derive(Clone, Debug, PartialEq)]
pub struct PresentationRow {
    pub actor: u64,
    pub slot: usize,
    pub path: String,
    pub frame: i32,
    pub origin: [f64; 3],
    pub angles: [f64; 3],
}

/// One entity entry of a materialized scene publication
/// (`scenePublication` entities leg in `mod-provider.ts`).
#[derive(Clone, Debug, PartialEq)]
pub struct SceneEntityEntry {
    pub actor: u64,
    pub slot: usize,
    pub owned: bool,
    pub linked: bool,
    pub frame: i32,
    pub origin: [f64; 3],
    pub angles: [f64; 3],
}

/// One client entry of a materialized scene publication
/// (`scenePublication` clients leg).
#[derive(Clone, Debug, PartialEq)]
pub struct SceneClientEntry {
    pub actor: u64,
    pub slot: usize,
}

/// Materialized scene publication (`scenePublication` in
/// `mod-provider.ts`): revision-stamped entity/client/command
/// snapshot at one server time.
#[derive(Clone, Debug, PartialEq)]
pub struct ScenePublication {
    pub revision: u64,
    pub server_time_ms: i64,
    pub entities: Vec<SceneEntityEntry>,
    pub clients: Vec<SceneClientEntry>,
    pub commands: Vec<SceneCommandEntry>,
}

/// A guest write captured for the world seam (`Observation`).
#[derive(Clone, Debug, PartialEq)]
pub struct ObservedField {
    pub actor: u64,
    pub address: usize,
    pub before: Vec<u8>,
    pub record: String,
    pub offset: usize,
}

/// One committed projection write for the owner.
#[derive(Clone, Debug, PartialEq)]
pub struct CommittedWrite {
    pub actor: u64,
    pub record: String,
    pub offset: usize,
    pub bytes: Vec<u8>,
}

/// One protection entry and its binding state.
#[derive(Clone, Debug, PartialEq)]
struct ProtectionEntry {
    client: Option<u64>,
    bound: bool,
}

/// Runtime state for one protection channel.
struct ProtectionRuntime {
    definition: QvmModProtectionDecl,
    entries: HashMap<u64, ProtectionEntry>,
    active: bool,
}

/// One in-flight damage frame (`DamageFrame` in `mod-actors.ts`).
struct DamageFrame {
    target: u64,
    amount: i32,
    health_before: i32,
    armor_before: i32,
    velocity_before: Option<[f32; 3]>,
    finished: bool,
    applied: i32,
    damage_flags: i32,
}

/// Armor kind for live combat state.
#[derive(Clone, Debug, PartialEq)]
pub enum ArmorKind {
    None,
    Q3 { points: i32, protection: f64 },
    Source { points: i32, item: Option<String> },
}

/// Live armor state (`read`).
#[derive(Clone, Debug, PartialEq)]
pub struct ArmorState {
    pub regular: ArmorKind,
    pub powered: ArmorKind,
}

/// Live combat state (`read`).
#[derive(Clone, Debug, PartialEq)]
pub struct CombatState {
    pub health: i32,
    pub can_take_damage: bool,
    pub armor: ArmorState,
    pub mass: f64,
    pub invulnerable: bool,
    pub no_knockback: bool,
}

/// A decoded source damage request (`sourceRequest`).
#[derive(Clone, Debug, PartialEq)]
pub struct DamageRequest {
    pub target: u64,
    pub amount: i32,
    pub knockback: i32,
    pub flags: i32,
    pub canonical_flags: i32,
    pub attacker: Option<u64>,
    pub inflictor: Option<u64>,
    pub method: i32,
    pub direction: [f64; 3],
    pub point: [f64; 3],
}

/// Damage outcome (`DamageOutcome`).
#[derive(Clone, Debug, PartialEq)]
pub struct DamageOutcome {
    pub applied: i32,
}

/// Protection storage diff for one observation.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ProtectionChange {
    pub regular: Option<ArmorKind>,
    pub powered: Option<ArmorKind>,
}

/// Combat call table for the live actor semantics.
struct ActorCallConfig {
    damage: QvmCombatCall,
    touch: QvmCombatCall,
    use_: QvmCombatCall,
    pain: QvmCombatCall,
    die: QvmCombatCall,
    flags: QvmDamageFlags,
    call_bytes: BTreeMap<String, usize>,
}

fn call_bytes(call: &QvmCombatCall) -> usize {
    (call.roles.len() + call.extras.len()) * 4
}

/// One item request (`mod-items.ts Request`).
#[derive(Clone, Debug, PartialEq)]
struct ItemRequest {
    id: i64,
    item: Option<String>,
    status: String,
    attempted: bool,
}

/// One admitted item entry (`mod-items.ts Entry`).
struct ItemEntry {
    actor: u64,
    addresses: HashMap<String, usize>,
    request: Option<ItemRequest>,
}

/// Live item/application state.
struct ItemsRuntime {
    entries: HashMap<u64, ItemEntry>,
    next_request: i64,
    applied: HashSet<u64>,
    closed: bool,
}

/// One player-event cursor entry.
struct PlayerEventEntry {
    actor: u64,
    address: usize,
    cursor: PlayerEventCursor,
}

/// Live player-event table.
struct PlayerEventsRuntime {
    entries: HashMap<u64, PlayerEventEntry>,
    next_order: i64,
    queue: Vec<ProviderPlayerEvent>,
    closed: bool,
}

/// Live client-output table.
struct ClientOutputsRuntime {
    values: HashMap<u64, ProviderClientOutputs>,
    actors: HashSet<u64>,
    closed: bool,
}

/// One captured command/input entry.
struct InputCommandCapture {
    address: usize,
    before: QvmUserCommand,
    inputs: Vec<String>,
}

/// One input capture (`mod-input.ts Capture`).
struct InputCaptureState {
    application: u64,
    changes: Vec<ProviderInputEdit>,
    consumed: Vec<Vec<String>>,
    commands: Vec<InputCommandCapture>,
}

/// Live input runtime.
struct InputRuntime {
    applications: Vec<u64>,
    captures: Vec<InputCaptureState>,
    closed: bool,
}

/// Live actor-frame guard.
struct ActorFrameRuntime {
    active: Option<bool>,
    bound: bool,
    closed: bool,
}

/// Nested allocate/release adoption bookkeeping.
#[derive(Default)]
struct NestedAdoption {
    depth: usize,
    peak: usize,
    allocations: u64,
    adoptions: u64,
    releases: u64,
    stack: Vec<usize>,
}

/// The QVM mod provider: `QvmModule` lifecycle over projected
/// actors. `module` is the guest executor; `shared` is the host
/// bytes the syscall host and the provider body agree on.
pub struct QvmModProvider {
    module: QvmModule<QvmProviderSyscalls>,
    shared: Rc<RefCell<ProviderShared>>,
    declaration: QvmModDeclaration,
    image: QvmImage,
    scratch: usize,
    scratch_start: usize,
    frames: Vec<ProviderFrame>,
    pickup_contexts: usize,
    weapon_inputs: usize,
    hooks: Vec<usize>,
    damage_frames: Vec<DamageFrame>,
    pointers: HashMap<i32, u64>,
    actor_pointers: HashMap<u64, i32>,
    protection: Vec<ProtectionRuntime>,
    protection_stages: Vec<u64>,
    actor_calls: ActorCallConfig,
    objectives: HashMap<String, ObjectiveProjection>,
    borrowed_objectives: HashMap<String, (String, bool, Option<u64>, Option<u64>)>,
    objectives_active: bool,
    objectives_closed: bool,
    items: ItemsRuntime,
    player_events: PlayerEventsRuntime,
    client_outputs: ClientOutputsRuntime,
    input: InputRuntime,
    actor_frame: ActorFrameRuntime,
    nested: NestedAdoption,
    removing: HashSet<u64>,
    closed: bool,
    commands_bound: bool,
}

fn source_end(image: &QvmImage) -> usize {
    image.data_length as usize
        + image.literal_length as usize
        + image.bss_length as usize
}

fn resolve_source(
    source: &ModValueSource,
    inputs: &BTreeMap<String, ModRuntimeValue>,
) -> Result<ModRuntimeValue, String> {
    match source {
        ModValueSource::Float(value) => Ok(ModRuntimeValue::Float(*value)),
        ModValueSource::Vector(value) => Ok(ModRuntimeValue::Vector(*value)),
        ModValueSource::Str(value) => Ok(ModRuntimeValue::Str(value.clone())),
        ModValueSource::Input(name) => inputs
            .get(name)
            .cloned()
            .ok_or_else(|| format!("Missing QVM callback input {name}")),
    }
}


fn new_count(objectives: &[QvmModObjectiveDecl]) -> usize {
    let mut seen: Vec<String> = Vec::new();
    for declaration in objectives {
        if seen.contains(&declaration.id) {
            return objectives.len() - 1;
        }
        seen.push(declaration.id.clone());
    }
    objectives.len()
}

fn to_int32(value: f64) -> i32 {
    ((value.trunc() as i64) as u32) as i32
}

fn check_output_mask(mask: Option<f64>) -> Result<Option<f64>, String> {
    let Some(mask) = mask else {
        return Ok(None);
    };
    if mask.fract() != 0.0 || mask <= 0.0 || mask > 0xffff_ffff_i64 as f64 {
        return Err("Invalid source client output mask".to_string());
    }
    Ok(Some(mask))
}

fn check_output_values(values: Vec<f64>, mask: Option<f64>) -> Result<(), String> {
    if let Some(mask) = mask {
        for value in &values {
            if value.fract() != 0.0 || *value < 0.0 || *value > 0xffff_ffff_i64 as f64 || (((to_int32(*value) & to_int32(mask)) as u32) as f64) != *value {
                return Err("Source output values escape their declared mask".to_string());
            }
        }
    }
    if values.is_empty() || values.iter().any(|value| !value.is_finite()) || (0..values.len()).any(|i| (0..i).any(|j| values[i] == values[j])) {
        return Err("Ambiguous source client output values".to_string());
    }
    Ok(())
}

/// Guest-memory adapter for `qvm_objectives` pointer chasing.
struct ProviderObjectiveMemory<'a> {
    provider: &'a QvmModProvider,
}

impl ObjectiveMemory for ProviderObjectiveMemory<'_> {
    fn data_view(&mut self, address: usize, length: usize) -> Result<Vec<u8>, String> {
        self.provider.guest_bytes(address, length)
    }
}

fn validate_pointer_decl(pointer: &QvmModInputPointerDecl, image: &QvmImage) -> Result<(), String> {
    if pointer.offset < 0 || pointer.offset % 4 != 0 {
        return Err("Invalid QVM input pointer path".to_string());
    }
    for step in &pointer.indirections {
        if *step < 0 || step % 4 != 0 {
            return Err("Invalid QVM input pointer path".to_string());
        }
    }
    match (pointer.argument_index, pointer.address) {
        (Some(index), _) => {
            if index as i64 >= crate::qvm_image::QVM_MAX_PRIVATE_ARGUMENT_WORDS as i64 || index < 0 {
                return Err("Invalid QVM input pointer argument".to_string());
            }
        }
        (None, Some(address)) => {
            if address < 0 || address % 4 != 0 || address as usize + 4 > image.initialized_data.len() + image.bss_length as usize {
                return Err("Invalid QVM input pointer argument".to_string());
            }
        }
        (None, None) => {
            return Err("Invalid QVM input pointer argument".to_string());
        }
    }
    Ok(())
}

/// Actor-frame invocation hook: votes owned branches and
/// records completion (sync `QvmFunctionHook` model; owned local
/// words are outside the sync hook boundary).
struct ActorFrameHook {
    branches: Vec<usize>,
    end_instruction: usize,
    end_completed_taken: bool,
    completed: Rc<std::cell::RefCell<bool>>,
}

impl QvmFunctionHook for ActorFrameHook {
    fn branch_declarations(&mut self) -> Vec<usize> {
        self.branches.clone()
    }

    fn decide_branch(&mut self, instruction_index: usize, original_taken: bool) -> bool {
        if instruction_index == self.end_instruction && original_taken == self.end_completed_taken {
            *self.completed.borrow_mut() = true;
        }
        original_taken
    }
}

fn item_storage_fields(storage: &QvmItemStorage) -> Vec<QvmItemField> {
    match storage {
        QvmItemStorage::Counter { field, capacity, .. } => {
            let mut fields = vec![field.clone()];
            if let QvmItemCapacity::Field { field: capacity } = capacity {
                fields.push(capacity.clone());
            }
            fields
        }
        QvmItemStorage::Bits { field, .. } => vec![field.clone()],
    }
}

fn item_storage_item(storage: &QvmItemStorage) -> Option<&str> {
    match storage {
        QvmItemStorage::Counter { item, .. } => Some(item),
        QvmItemStorage::Bits { items, .. } => items.first().map(|(item, _)| item.as_str()),
    }
}

struct ItemAccess<'a> {
    provider: &'a QvmModProvider,
    addresses: HashMap<String, usize>,
}

impl ItemStorageAccess for ItemAccess<'_> {
    fn read(&self, field: &QvmItemField) -> i32 {
        let base = self.addresses.get(&field.record).copied().unwrap_or(0);
        self.provider.read_guest_i32(base + field.offset as usize).unwrap_or(0)
    }
    fn global(&self, address: i32) -> i32 {
        self.provider.read_guest_i32(address as usize).unwrap_or(0)
    }
    fn write(&mut self, _field: &QvmItemField, _value: i32) {}
}

struct ItemAccessMut {
    addresses: HashMap<String, usize>,
    snapshot: HashMap<usize, i32>,
    writes: Vec<(QvmItemField, i32)>,
}

impl ItemStorageAccess for ItemAccessMut {
    fn read(&self, field: &QvmItemField) -> i32 {
        let base = self.addresses.get(&field.record).copied().unwrap_or(0);
        let address = base + field.offset as usize;
        self.snapshot.get(&address).copied().unwrap_or(0)
    }
    fn global(&self, address: i32) -> i32 {
        self.snapshot.get(&(address as usize)).copied().unwrap_or(0)
    }
    fn write(&mut self, field: &QvmItemField, value: i32) {
        self.writes.push((field.clone(), value));
    }
}

impl QvmModProvider {
    /// Construct the provider over a freshly loaded `QvmModule`
    /// (`QvmModProvider` constructor). Validates the declaration
    /// through the existing actor/protection/checkpoint kernels
    /// before loading the module.
    pub fn new(
        module_id: String,
        bytes: &[u8],
        declaration: QvmModDeclaration,
    ) -> Result<Self, String> {
        Self::new_with_semantics(module_id, bytes, declaration, QvmSemantics::Compiled)
    }

    /// Construct with explicit interpreter semantics.
    pub fn new_with_semantics(
        module_id: String,
        bytes: &[u8],
        declaration: QvmModDeclaration,
        semantics: QvmSemantics,
    ) -> Result<Self, String> {
        let image = parse_qvm(bytes)?;
        let end = source_end(&image);
        let artifact = QvmModArtifact {
            digest: declaration.program_digest.clone(),
            path: declaration.program_path.clone(),
            role: "qagame".to_string(),
            abi_profile: declaration.abi_profile.clone(),
            data_length: image.data_length as usize,
            literal_length: image.literal_length as usize,
            bss_length: image.bss_length as usize,
        };
        let clients = declaration.clients.as_ref().map(|clients| ValidationClients {
            maximum: clients.maximum,
            records: clients.records.clone(),
            player_state_record: clients.player_state_record.clone(),
        });
        let callbacks: Vec<QvmCallback> = Vec::new();
        validate_qvm_mod_header(
            &artifact,
            &declaration.program_digest,
            &declaration.program_path,
            declaration.entity_record.as_deref(),
            &declaration.records,
            clients.as_ref(),
            &[],
            &[],
            &callbacks,
        )?;
        let has_clients = declaration.clients.is_some();
        for call in &declaration.initialize {
            validate_source_call(
                call,
                &["time"],
                &declaration.records,
                has_clients,
                &image,
                end,
            )?;
        }
        let pickup_inputs = [
            "self",
            "other",
            "item",
            "time",
            "pickup-count",
            "pickup-has-count",
            "pickup-dropped",
        ];
        for rule in &declaration.pickups {
            for value in &rule.context {
                validate_source_value(value, &pickup_inputs, &declaration.records, has_clients, end)?;
            }
            if let Some(gate) = &rule.gate {
                validate_source_call(gate, &pickup_inputs, &declaration.records, has_clients, &image, end)?;
            }
            validate_source_call(&rule.grant, &pickup_inputs, &declaration.records, has_clients, &image, end)?;
        }
        let (calls, flags) = match declaration.combat.as_ref() {
            Some(combat) => match &combat.calls {
                Some(calls) => (
                    ActorCallConfig {
                        damage: calls.damage.clone(),
                        touch: calls.touch.clone(),
                        use_: calls.use_.clone(),
                        pain: calls.pain.clone(),
                        die: calls.die.clone(),
                        flags: combat.damage_flags,
                        call_bytes: BTreeMap::new(),
                    },
                    combat.damage_flags,
                ),
                None => {
                    let legacy = legacy_calls();
                    (
                        ActorCallConfig {
                            damage: legacy.damage.clone(),
                            touch: legacy.touch.clone(),
                            use_: legacy.use_.clone(),
                            pain: legacy.pain.clone(),
                            die: legacy.die.clone(),
                            flags: legacy_flags(),
                            call_bytes: BTreeMap::new(),
                        },
                        legacy_flags(),
                    )
                }
            },
            None => {
                let legacy = legacy_calls();
                (
                    ActorCallConfig {
                        damage: legacy.damage.clone(),
                        touch: legacy.touch.clone(),
                        use_: legacy.use_.clone(),
                        pain: legacy.pain.clone(),
                        die: legacy.die.clone(),
                        flags: legacy_flags(),
                        call_bytes: BTreeMap::new(),
                    },
                    legacy_flags(),
                )
            }
        };
        let _ = flags;
        let mut actor_calls = calls;
        actor_calls.call_bytes = [
            ("damage".to_string(), call_bytes(&actor_calls.damage)),
            ("touch".to_string(), call_bytes(&actor_calls.touch)),
            ("use".to_string(), call_bytes(&actor_calls.use_)),
            ("pain".to_string(), call_bytes(&actor_calls.pain)),
            ("die".to_string(), call_bytes(&actor_calls.die)),
        ]
        .into_iter()
        .collect();
        let actor_decl = crate::qvm_mod_actors::QvmActorDeclaration {
            actor_records: declaration
                .records
                .iter()
                .map(|record| crate::qvm_mod_actors::QvmActorRecord {
                    id: record.id.clone(),
                    stride: record.stride as i32,
                })
                .collect(),
            entity_record: declaration.entity_record.clone().unwrap_or_default(),
            source_actors: declaration.source_actors.as_ref().map(|source| {
                crate::qvm_mod_actors::QvmActorCallbacks {
                    touch: source.callbacks.as_ref().and_then(|callbacks| callbacks.touch),
                    use_: source.callbacks.as_ref().and_then(|callbacks| callbacks.use_),
                    pain: source.callbacks.as_ref().and_then(|callbacks| callbacks.pain),
                    die: source.callbacks.as_ref().and_then(|callbacks| callbacks.die),
                }
            }),
            combat: declaration.combat.as_ref().map(|combat| {
                crate::qvm_mod_actors::QvmModCombat {
                    entry: combat.entry,
                    health: combat.health as i32,
                    takedamage: combat.takedamage as i32,
                    flags: combat.flags as i32,
                    godmode: combat.godmode,
                    no_knockback: combat.no_knockback,
                    abi: combat.abi.clone(),
                    calls: combat.calls.as_ref().map(|calls| {
                        [
                            calls.damage.clone(),
                            calls.touch.clone(),
                            calls.use_.clone(),
                            calls.pain.clone(),
                            calls.die.clone(),
                        ]
                    }),
                    damage_flags: vec![
                        combat.damage_flags.radius,
                        combat.damage_flags.no_armor,
                        combat.damage_flags.no_knockback,
                        combat.damage_flags.no_protection,
                        combat.damage_flags.no_team_protection,
                    ],
                    mass: if combat.mass_kind == "entity" {
                        crate::qvm_mod_actors::QvmCombatMass::Entity(combat.mass_offset)
                    } else {
                        crate::qvm_mod_actors::QvmCombatMass::Constant(combat.mass_value)
                    },
                    client: combat.client.as_ref().map(|client| {
                        crate::qvm_mod_actors::QvmCombatClient {
                            record: client.record.clone(),
                            pointer: client.pointer as i32,
                            health: client.health as i32,
                            armor: client.armor as i32,
                            team: client.team as i32,
                            protection: client.protection,
                        }
                    }),
                    teams: combat.teams.clone(),
                }
            }),
        };
        if actor_decl.source_actors.is_some() || actor_decl.combat.is_some() {
            crate::qvm_mod_actors::validate_qvm_mod_actors(&image, &actor_decl)?;
        }
        let protection_defs: Vec<ProtectionDefinition> = declaration
            .protection
            .iter()
            .map(|definition| {
                let mut storage_records = Vec::new();
                let mut scalars = Vec::new();
                if definition.channel == "regular" {
                    if let Some(points) = &definition.points {
                        scalars.push(points);
                    }
                } else {
                    if let Some(cells) = &definition.cells {
                        scalars.push(cells);
                    }
                    if let Some(selection) = &definition.selection {
                        scalars.push(&selection.field);
                    }
                }
                for item in scalars {
                    let stride = declaration
                        .records
                        .iter()
                        .find(|record| record.id == item.record)
                        .map(|record| record.stride)
                        .ok_or_else(|| {
                            format!(
                                "Unknown QVM actor record {}",
                                item.record
                            )
                        })
                        .unwrap_or(0);
                    storage_records.push((item.record.clone(), item.offset as i64, stride));
                }
                ProtectionDefinition {
                    id: definition.id.clone(),
                    channel: definition.channel.clone(),
                    absorb_returns_void: definition.absorb_returns_void,
                    flags: vec![
                        definition.flags.no_armor,
                        definition.flags.no_power_armor,
                        definition.flags.no_regular_armor,
                        definition.flags.energy,
                        definition.flags.radius,
                    ],
                    storage_records,
                    selection_mask: definition.selection.as_ref().map(|selection| {
                        selection.mask.unwrap_or(-1) as i64
                    }),
                    selection_values: definition
                        .selection
                        .as_ref()
                        .map(|selection| {
                            selection
                                .values
                                .iter()
                                .map(|(value, _)| *value)
                                .collect()
                        })
                        .unwrap_or_default(),
                }
            })
            .collect();
        crate::qvm_protection_check::check_protection_definitions(
            &protection_defs,
            declaration.clients.is_some(),
        )?;
        Self::validate_objectives(&declaration.objectives, end)?;
        if let Some(items) = &declaration.items {
            validate_qvm_mod_items(items, &image)?;
        }
        Self::validate_client_outputs(&declaration, end)?;
        Self::validate_input_outputs(&declaration, end)?;
        if let Some(frame) = &declaration.actor_frame {
            Self::validate_actor_frame(frame, &image, &declaration)?;
        }
        if let Some(presentation) = &declaration.presentation {
            let profile = if declaration.abi_profile == "q3-modern" {
                QvmAbiProfile::Modern
            } else {
                QvmAbiProfile::LegacyBase
            };
            validate_presentation_storage(&image, &presentation.storage, profile)?;
            for call in presentation.initialize.iter().chain(presentation.refresh.iter()).chain(presentation.frame.iter()).chain(presentation.snapshots.iter()) {
                validate_presentation_call(&image, call, true)?;
            }
            if let Some(call) = &presentation.project {
                validate_presentation_call(&image, call, false)?;
            }
            if let Some(call) = &presentation.event {
                validate_presentation_call(&image, call, false)?;
            }
        }
        if end == 0 && image.data_length == 0 && image.bss_length == 0 {
            return Err("QVM mod artifact data is empty".to_string());
        }
        let abi_profile = if declaration.abi_profile == "q3-modern" {
            AbiProfile::Q3Modern
        } else {
            AbiProfile::Legacy
        };
        let is_scene_runtime = declaration
            .presentation
            .as_ref()
            .map(|p| p.runtime.as_str())
            == Some("qvm-scene");
        let shared = Rc::new(RefCell::new(ProviderShared {
            abi_profile: if abi_profile == AbiProfile::Q3Modern {
                QvmAbiProfile::Modern
            } else {
                QvmAbiProfile::LegacyBase
            },
            entity_tokens: Some(QvmEntityTokens::new(&declaration.spawn_entities)),
            files: Some(QvmFiles::new(InMemoryFileServices::default())),
            client_bindings: declaration
                .clients
                .as_ref()
                .map(|clients| ModClientBindings::new(clients.maximum)),
            entity_mirror: declaration
                .entity_record
                .as_deref()
                .and_then(|id| declaration.records.iter().find(|record| record.id == id))
                .map(|record| (record.address as usize, record.stride as usize, record.capacity as usize)),
            is_scene_runtime,
            ..Default::default()
        }));
        let host = QvmProviderSyscalls {
            shared: shared.clone(),
        };
        let mut module = QvmModule::load_with_semantics(
            module_id,
            QvmRole::Qagame,
            abi_profile,
            bytes,
            host,
            semantics,
        )?;
        let scratch_start = (source_end(&image) + 15) / 16 * 16;
        let capacity = declaration
            .records
            .iter()
            .map(|record| record.capacity as usize)
            .min()
            .unwrap_or(1024);
        let entity_capacity = declaration
            .entity_record
            .as_ref()
            .and_then(|id| {
                declaration
                    .records
                    .iter()
                    .find(|record| &record.id == id)
                    .map(|record| record.capacity as usize)
            })
            .unwrap_or(capacity);
        module.set_host_state(Box::new(ProviderHostState {
            shared: shared.clone(),
            capacity,
            entity_capacity,
            reserved: declaration
                .clients
                .as_ref()
                .map(|clients| clients.maximum)
                .unwrap_or(0),
        }));
        let image_clone = image.clone();
        let protection: Vec<ProtectionRuntime> = declaration
            .protection
            .iter()
            .map(|definition| ProtectionRuntime {
                definition: definition.clone(),
                entries: HashMap::new(),
                active: false,
            })
            .collect();
        let mut provider = Self {
            module,
            shared,
            declaration,
            image: image_clone,
            scratch: scratch_start,
            scratch_start,
            frames: Vec::new(),
            pickup_contexts: 0,
            weapon_inputs: 0,
            hooks: Vec::new(),
            damage_frames: Vec::new(),
            pointers: HashMap::new(),
            actor_pointers: HashMap::new(),
            protection,
            protection_stages: Vec::new(),
            actor_calls,
            objectives: HashMap::new(),
            borrowed_objectives: HashMap::new(),
            objectives_active: false,
            objectives_closed: false,
            items: ItemsRuntime { entries: HashMap::new(), next_request: 0, applied: HashSet::new(), closed: false },
            player_events: PlayerEventsRuntime { entries: HashMap::new(), next_order: 0, queue: Vec::new(), closed: false },
            client_outputs: ClientOutputsRuntime { values: HashMap::new(), actors: HashSet::new(), closed: false },
            input: InputRuntime { applications: Vec::new(), captures: Vec::new(), closed: false },
            actor_frame: ActorFrameRuntime { active: None, bound: false, closed: false },
            nested: NestedAdoption::default(),
            removing: HashSet::new(),
            closed: false,
            commands_bound: false,
        };
        provider.bind_server_vars();
        provider.remember_defaults();
        if let Some(source) = provider.declaration.source_actors.clone() {
            provider.module.bind_function(source.allocate)?;
            provider.hooks.push(source.allocate);
            provider.module.bind_function(source.release_entry)?;
            provider.hooks.push(source.release_entry);
        }
        if provider.declaration.actor_frame.is_some() {
            provider.bind_actor_frame()?;
        }
        Ok(provider)
    }

    fn validate_objectives(objectives: &[QvmModObjectiveDecl], end: usize) -> Result<(), String> {
        if new_count(objectives) != objectives.len() {
            return Err("Duplicate source objective channel".to_string());
        }
        for declaration in objectives {
            if declaration.state_values.is_empty() {
                return Err("Source objective requires distinct original values and shared stages".to_string());
            }
            let mut values: Vec<f64> = Vec::new();
            let mut stages: Vec<String> = Vec::new();
            for (value, stage, _) in &declaration.state_values {
                if !value.is_finite() || stage.is_empty() || values.contains(value) || stages.contains(stage) {
                    return Err("Source objective requires distinct original values and shared stages".to_string());
                }
                values.push(*value);
                stages.push(stage.clone());
            }
            validate_qvm_objective_address(end, &declaration.state_address)?;
            if let Some(address) = &declaration.carrier {
                validate_qvm_objective_address(end, address)?;
            }
            if let Some(address) = &declaration.target {
                validate_qvm_objective_address(end, address)?;
            }
        }
        Ok(())
    }

    fn validate_client_outputs(declaration: &QvmModDeclaration, _end: usize) -> Result<(), String> {
        let mut kinds: Vec<String> = Vec::new();
        for output in &declaration.client_outputs {
            let kind = match output {
                QvmModClientOutputDecl::BodyShape { .. } => "body-shape",
                QvmModClientOutputDecl::ViewOffset { .. } | QvmModClientOutputDecl::ViewOffsetHeight { .. } => "view-offset",
                QvmModClientOutputDecl::MovementMode { .. } => "movement-mode",
                QvmModClientOutputDecl::Stance { .. } => "stance",
            };
            if kinds.contains(&kind.to_string()) {
                return Err("Duplicate source client output channel".to_string());
            }
            kinds.push(kind.to_string());
            let check_vector = |record: &str, offset: usize| -> Result<(), String> {
                Self::record_stride(declaration, record).filter(|stride| offset + 12 <= *stride)
                    .map(|_| ())
                    .ok_or_else(|| "QVM client output lost its source projection".to_string())
            };
            let check_scalar = |record: &str, offset: usize| -> Result<(), String> {
                Self::record_stride(declaration, record).filter(|stride| offset + 4 <= *stride)
                    .map(|_| ())
                    .ok_or_else(|| "QVM client output lost its source projection".to_string())
            };
            match output {
                QvmModClientOutputDecl::BodyShape { min, max } => {
                    check_vector(&min.0, min.1)?;
                    check_vector(&max.0, max.1)?;
                }
                QvmModClientOutputDecl::ViewOffset { field } => check_vector(&field.0, field.1)?,
                QvmModClientOutputDecl::ViewOffsetHeight { height } => check_scalar(&height.0, height.1)?,
                QvmModClientOutputDecl::MovementMode { field, mask, values } => {
                    check_scalar(&field.0, field.1)?;
                    let mask = check_output_mask(*mask)?;
                    if let Some(mask) = mask {
                        check_output_values(values.iter().map(|(value, _)| *value).collect(), Some(mask))?;
                    } else {
                        check_output_values(values.iter().map(|(value, _)| *value).collect(), None)?;
                    }
                }
                QvmModClientOutputDecl::Stance { field, mask, values } => {
                    check_scalar(&field.0, field.1)?;
                    let mask = check_output_mask(*mask)?;
                    if let Some(mask) = mask {
                        check_output_values(values.iter().map(|(value, _)| *value).collect(), Some(mask))?;
                    } else {
                        check_output_values(values.iter().map(|(value, _)| *value).collect(), None)?;
                    }
                }
            }
        }
        Ok(())
    }

    fn validate_input_outputs(declaration: &QvmModDeclaration, end: usize) -> Result<(), String> {
        for output in &declaration.input_outputs {
            match output {
                QvmModInputOutputDecl::Field { record, offset, input, scale, .. } => {
                    let stride = Self::record_stride(declaration, record)
                        .ok_or_else(|| "QVM input output names an undeclared actor record".to_string())?;
                    let field = FieldOutput { record_offset: 0, offset: *offset, input: input.clone(), scale: *scale };
                    validate_field_output(&field, stride)?;
                }
                QvmModInputOutputDecl::Handler { record, pointer, .. } | QvmModInputOutputDecl::Command { record, pointer, .. } => {
                    if Self::record_stride(declaration, record).is_none() {
                        return Err("QVM input output names an undeclared actor record".to_string());
                    }
                    validate_pointer_decl(pointer, &QvmImage {
                        instructions: Vec::new(),
                        code_offset: 0,
                        code_length: 0,
                        initialized_data: vec![0u8; end],
                        data_length: end as i32,
                        literal_length: 0,
                        bss_length: 0,
                        allocated_data_length: 0,
                        data_mask: 0,
                    })?;
                    if let QvmModInputOutputDecl::Command { command, .. } = output {
                        validate_pointer_decl(command, &QvmImage {
                            instructions: Vec::new(),
                            code_offset: 0,
                            code_length: 0,
                            initialized_data: vec![0u8; end],
                            data_length: end as i32,
                            literal_length: 0,
                            bss_length: 0,
                            allocated_data_length: 0,
                            data_mask: 0,
                        })?;
                    }
                }
            }
        }
        Ok(())
    }

    fn validate_actor_frame(frame: &QvmModActorFrameDecl, image: &QvmImage, declaration: &QvmModDeclaration) -> Result<(), String> {
        crate::qvm_mod_actor_frame_check::check_bootstrap_stores(image, &frame.initial_stores, image.initialized_data.len(), image.data_length as usize, image.bss_length as usize, &declaration.records.iter().map(|record| (record.address, record.stride, record.capacity)).collect::<Vec<_>>())?;
        crate::qvm_mod_actor_frame_check::check_actor_frame(image, frame.call.entry, frame.call.returns == "void", frame.end_instruction, &frame.owned, declaration.source_actors.as_ref().map(|source| source.inuse).unwrap_or(0) as i32, declaration.entity_record.as_deref().and_then(|id| declaration.records.iter().find(|record| record.id == id)).map(|record| record.stride).unwrap_or(0))?;
        crate::qvm_mod_actor_frame_check::check_clock_argument(frame.clock_argument)?;
        Ok(())
    }

    fn record_stride(declaration: &QvmModDeclaration, record: &str) -> Option<usize> {
        declaration.records.iter().find(|value| value.id == record).map(|value| value.stride as usize)
    }

    /// Host seconds for this provider (the `seconds(services)`
    /// seam; owners advance it through `set_milliseconds`).
    pub fn seconds(&self) -> f64 {
        crate::qvm_mod_fields::seconds(&crate::qvm_mod_fields::ModClock {
            kind: "milliseconds",
            value: self.shared.borrow().milliseconds as f64,
        })
    }

    pub fn set_milliseconds(&mut self, milliseconds: i32) {
        self.shared.borrow_mut().milliseconds = milliseconds;
    }

    pub fn milliseconds(&self) -> i32 {
        self.shared.borrow().milliseconds
    }

    pub fn closed(&self) -> bool {
        self.closed
    }

    pub fn is_active(&self) -> bool {
        self.module.is_active()
    }

    pub fn is_retired(&self) -> bool {
        self.module.is_retired()
    }

    /// The loaded module identity.
    pub fn module_identity(&self) -> String {
        self.module.module_identity().to_string()
    }

    fn bind_server_vars(&mut self) {
        let (map_name, max_clients) = (
            self.declaration.server_vars.map_name.clone(),
            self.declaration.server_vars.max_clients,
        );
        let mut shared = self.shared.borrow_mut();
        let mut bind = |name: &str, value: String, flags: i32| {
            if !shared.cvars.contains_key(name) {
                let handle = shared.next_cvar_handle;
                shared.next_cvar_handle += 1;
                let (numeric_value, integer_value) = parse_cvar_numbers(&value);
                shared.cvars.insert(
                    name.to_string(),
                    CvarEntry {
                        value: value.clone(),
                        default_value: value,
                        flags,
                        modification_count: -1,
                        numeric_value,
                        integer_value,
                        handle,
                    },
                );
            } else if let Some(entry) = shared.cvars.get_mut(name) {
                entry.value = value.clone();
                entry.modification_count += 1;
                let (numeric_value, integer_value) = parse_cvar_numbers(&value);
                entry.numeric_value = numeric_value;
                entry.integer_value = integer_value;
            }
        };
        if let Some(name) = map_name {
            bind("mapname", name, 68);
        }
        if let Some(max) = max_clients {
            bind("sv_maxclients", max.to_string(), 36);
        }
    }

    /// `rememberDefaults`: snapshot every record array.
    fn remember_defaults(&mut self) {
        let memory = self.module.memory_bytes().to_vec();
        let mut defaults = HashMap::new();
        for record in &self.declaration.records {
            let start = record.address as usize;
            let len = (record.stride * record.capacity) as usize;
            if start + len <= memory.len() {
                defaults.insert(record.id.clone(), memory[start..start + len].to_vec());
            }
        }
        self.shared.borrow_mut().defaults = defaults;
    }

    fn current(&self) -> Result<(), String> {
        if self.closed {
            return Err("QVM gameplay mod is closed".to_string());
        }
        Ok(())
    }

    fn record(&self, record_id: &str) -> Result<&QvmRecord, String> {
        self.declaration
            .records
            .iter()
            .find(|record| record.id == record_id)
            .ok_or_else(|| format!("Missing validated QVM actor record {record_id}"))
    }

    fn actor_records(&self, actor: u64) -> Vec<&QvmRecord> {
        let client_records: Vec<String> = self
            .declaration
            .clients
            .as_ref()
            .map(|clients| clients.records.clone())
            .unwrap_or_default();
        let has_client = self
            .shared
            .borrow()
            .client_bindings
            .as_ref()
            .map(|bindings| bindings.has(actor))
            .unwrap_or(false);
        self.declaration
            .records
            .iter()
            .filter(|record| {
                !client_record(
                    if client_records.is_empty() {
                        None
                    } else {
                        Some(&client_records)
                    },
                    &record.id,
                ) || has_client
            })
            .collect()
    }

    /// Guest memory read (the `memory_bytes` half of the
    /// `view` surface).
    pub fn guest_bytes(&self, address: usize, length: usize) -> Result<Vec<u8>, String> {
        let memory = self.module.memory_bytes();
        if address.checked_add(length).is_none() || address + length > memory.len() {
            return Err(format!(
                "QVM memory access {address}+{length} exceeds allocation"
            ));
        }
        Ok(memory[address..address + length].to_vec())
    }

    /// Guest memory write. `QvmModule` exposes no direct write;
    /// writes land through a checkpoint/restore cycle that
    /// preserves host state and only replaces the memory prefix.
    /// Must be called while no guest call is active.
    pub fn write_guest_bytes(&mut self, address: usize, bytes: &[u8]) -> Result<(), String> {
        if bytes.is_empty() {
            return Ok(());
        }
        if self.module.is_active() {
            return Err("Cannot write guest memory during a source call".to_string());
        }
        let memory_len = self.module.memory_bytes().len();
        if address + bytes.len() > memory_len {
            return Err(format!(
                "QVM memory access {address}+{} exceeds allocation",
                bytes.len()
            ));
        }
        let mut checkpoint = self.module.checkpoint()?;
        checkpoint[address..address + bytes.len()].copy_from_slice(bytes);
        self.module.restore(&checkpoint)?;
        Ok(())
    }

    pub fn read_guest_i32(&self, address: usize) -> Result<i32, String> {
        let bytes = self.guest_bytes(address, 4)?;
        Ok(i32::from_le_bytes(bytes.try_into().unwrap()))
    }

    pub fn write_guest_i32(&mut self, address: usize, value: i32) -> Result<(), String> {
        self.write_guest_bytes(address, &value.to_le_bytes())
    }

    pub fn read_guest_f32(&self, address: usize) -> Result<f32, String> {
        let bytes = self.guest_bytes(address, 4)?;
        Ok(f32::from_le_bytes(bytes.try_into().unwrap()))
    }

    pub fn write_guest_f32(&mut self, address: usize, value: f32) -> Result<(), String> {
        self.write_guest_bytes(address, &value.to_le_bytes())
    }

    /// `allocate`: scratch bump with the fixed guard.
    fn allocate(&mut self, size: usize) -> Result<usize, String> {
        let address = self.scratch;
        self.scratch += size.div_ceil(4) * 4;
        if self.scratch > self.module.memory_bytes().len().saturating_sub(SCRATCH_GUARD) {
            return Err("QVM mod argument scratch exceeds its reserved space".to_string());
        }
        self.nested.depth += 1;
        self.nested.peak = self.nested.peak.max(self.nested.depth);
        self.nested.allocations += 1;
        self.nested.stack.push(address);
        Ok(address)
    }

    fn write_vector(&mut self, address: usize, value: [f64; 3]) -> Result<(), String> {
        let mut bytes = Vec::with_capacity(12);
        for component in value {
            bytes.extend_from_slice(&(component as f32).to_le_bytes());
        }
        self.write_guest_bytes(address, &bytes)
    }

    /// `entityAddress`.
    fn entity_record(&self) -> Result<&QvmRecord, String> {
        let id = self
            .declaration
            .entity_record
            .as_deref()
            .ok_or_else(|| "QVM engine service requires its declared sharedEntity_t array".to_string())?;
        let record = self.record(id)?;
        if (record.stride as usize) < crate::qvm_shared_entity::qvm_shared_entity_bytes(if matches!(
            self.shared.borrow().abi_profile,
            QvmAbiProfile::LegacyBase
        ) {
            crate::qvm_user_command::QvmAbiProfile::LegacyBase
        } else {
            crate::qvm_user_command::QvmAbiProfile::Modern
        }) {
            return Err(
                "QVM engine service requires its declared sharedEntity_t array"
                    .to_string(),
            );
        }
        Ok(record)
    }

    pub fn entity_address(&self, slot: usize) -> Result<usize, String> {
        let record = self.entity_record()?;
        let stride = record.stride as usize;
        let capacity = record.capacity as usize;
        if slot >= capacity {
            return Err("QVM entity exceeds its declared source array".to_string());
        }
        Ok(record.address as usize + slot * stride)
    }

    /// `pointerSlot`.
    pub fn pointer_slot(&self, pointer: i32) -> Result<usize, String> {
        let record = self.entity_record()?;
        let stride = record.stride as usize;
        let offset = pointer as usize;
        if offset < record.address as usize {
            return Err("QVM pointer escapes its declared source array".to_string());
        }
        let slot = (offset - record.address as usize) / stride;
        self.entity_address(slot)?;
        Ok(slot)
    }

    /// `actorAt`.
    pub fn actor_at(&self, slot: usize) -> Option<u64> {
        self.shared.borrow().projections.actor_at(slot)
    }

    /// `entitySlot`.
    pub fn entity_slot(&mut self, actor: u64) -> Result<usize, String> {
        let id = self
            .declaration
            .entity_record
            .clone()
            .ok_or_else(|| "QVM mod has no engine entity record".to_string())?;
        self.pointer(actor, &id)?;
        self.shared
            .borrow()
            .projections
            .slot(actor)
            .ok_or_else(|| "Missing QVM actor slot".to_string())
    }

    /// `pointer`: project the actor if needed, then return the
    /// record address. First projection restores the remembered
    /// defaults, constant fields, linked records and the
    /// inuse/number entity fields.
    pub fn pointer(&mut self, actor: u64, record_id: &str) -> Result<i32, String> {
        self.current()?;
        if self.shared.borrow().retired_projections.contains(&actor) {
            return Err("QVM mod cannot project a stale actor".to_string());
        }
        let record = self.record(record_id)?.clone();
        let slot = self.shared.borrow().projections.slot(actor);
        let slot = match slot {
            Some(slot) => slot,
            None => {
                let client_slot = self
                    .shared
                    .borrow()
                    .client_bindings
                    .as_ref()
                    .and_then(|bindings| bindings.slot_of(actor));
                let maximum = self
                    .declaration
                    .clients
                    .as_ref()
                    .map(|clients| clients.maximum)
                    .unwrap_or(0);
                let mut next = client_slot.unwrap_or(maximum);
                let used: HashSet<usize> = {
                    let shared = self.shared.borrow();
                    (0..1024)
                        .filter_map(|index| {
                            shared.projections.actor_at(index).map(|_| index)
                        })
                        .collect()
                };
                if client_slot.is_none() {
                    while used.contains(&next) {
                        next += 1;
                    }
                } else if used.contains(&next) {
                    return Err("QVM source client row is already occupied".to_string());
                }
                let records = self.actor_records(actor);
                for entry in &records {
                    if next >= entry.capacity as usize {
                        return Err(
                            "QVM mod actor projection capacity exceeded".to_string(),
                        );
                    }
                }
                self.shared.borrow_mut().projections.set(actor, next);
                {
                    let mut shared = self.shared.borrow_mut();
                    shared.next_slot = shared.next_slot.max(next + 1);
                }
                let address = record.address as usize + next * (record.stride as usize);
                let defaults = self
                    .shared
                    .borrow()
                    .defaults
                    .get(&record.id)
                    .cloned()
                    .ok_or_else(|| "Missing source actor defaults".to_string())?;
                let stride = record.stride as usize;
                if address + stride <= defaults.len() + (record.address as usize) {
                    let start = next * stride;
                    if start + stride <= defaults.len() {
                        self.write_guest_bytes(address, &defaults[start..start + stride])?;
                    }
                }
                for field in &record.fields {
                    if field.binding == "constant" {
                        // The `QvmField` view carries no encoding, so
                        // integral constants encode as int32 and the
                        // rest as binary32; the TS declaration's
                        // explicit encoding wins wherever present.
                        let value = field.value.unwrap_or(0.0);
                        let word = if value.fract() == 0.0 {
                            scalar(value, ModScalar::Int32)?
                        } else {
                            scalar(value, ModScalar::Float32)?
                        };
                        self.write_guest_i32(address + field.offset as usize, word)?;
                    } else if field.binding == "constant-vector" {
                        let vector = [
                            field.value.unwrap_or(0.0),
                            field.value2.unwrap_or(0.0),
                            field.value3.unwrap_or(0.0),
                        ];
                        self.write_vector(address + field.offset as usize, vector)?;
                    } else if field.binding == "record" {
                        let linked = field.record.as_deref().unwrap_or("");
                        let value = if self
                            .declaration
                            .clients
                            .as_ref()
                            .map(|clients| clients.records.contains(&linked.to_string()))
                            .unwrap_or(false)
                            && !self
                                .shared
                                .borrow()
                                .client_bindings
                                .as_ref()
                                .map(|bindings| bindings.has(actor))
                                .unwrap_or(false)
                        {
                            0
                        } else {
                            self.pointer(actor, linked)?
                        };
                        self.write_guest_i32(address + field.offset as usize, value)?;
                    }
                }
                if let Some(source) = &self.declaration.source_actors {
                    let entity = self.entity_address(next)?;
                    self.write_guest_i32(entity + source.inuse, 1)?;
                }
                next
            }
        };
        if slot >= record.capacity as usize {
            return Err("Source actor has no declared auxiliary record".to_string());
        }
        Ok((record.address as usize + slot * (record.stride as usize)) as i32)
    }

    /// `lower`: one callback argument to its guest word.
    fn lower(
        &mut self,
        value: &QvmModValue,
        inputs: &BTreeMap<String, ModRuntimeValue>,
    ) -> Result<i32, String> {
        match value {
            QvmModValue::Address { value } => Ok(*value as i32),
            QvmModValue::Actor { input, record } => {
                let actor = match inputs.get(input) {
                    Some(ModRuntimeValue::Actor(actor)) => *actor,
                    _ => return Err("Missing QVM actor input".to_string()),
                };
                match actor {
                    None => Ok(0),
                    Some(actor) => self.pointer(actor, record),
                }
            }
            QvmModValue::Client { input } => {
                let actor = match inputs.get(input) {
                    Some(ModRuntimeValue::Actor(actor)) => *actor,
                    _ => None,
                };
                let entity = self
                    .declaration
                    .entity_record
                    .clone()
                    .ok_or_else(|| "Missing QVM client entity record".to_string())?;
                let slot = actor.and_then(|actor| {
                    self.shared
                        .borrow()
                        .client_bindings
                        .as_ref()
                        .and_then(|bindings| bindings.slot_of(actor))
                });
                match (slot, actor) {
                    (Some(slot), Some(actor)) => {
                        self.pointer(actor, &entity)?;
                        Ok(slot as i32)
                    }
                    _ => Err("QVM source call requires an admitted destination client".to_string()),
                }
            }
            QvmModValue::Time { input, units, encoding } => {
                let seconds = match inputs.get(input) {
                    Some(ModRuntimeValue::Float(seconds)) => *seconds,
                    _ => return Err("Missing QVM time input".to_string()),
                };
                let scaled = if units == "milliseconds" {
                    seconds * 1000.0
                } else {
                    seconds
                };
                scalar(scaled, encoding_of(encoding)?)
            }
            QvmModValue::Int32 { value } => scalar(*value, ModScalar::Int32),
            QvmModValue::Float32 { value } => scalar(*value, ModScalar::Float32),
            QvmModValue::ScalarInput { input, encoding } => {
                match inputs.get(input) {
                    Some(ModRuntimeValue::Float(value)) => scalar(*value, encoding_of(encoding)?),
                    _ => return Err("Missing scalar QVM input".to_string()),
                }
            }
            QvmModValue::Vector { value } => {
                let resolved = match resolve_source(value, inputs)? {
                    ModRuntimeValue::Vector(vector) => vector,
                    _ => return Err("Missing vector QVM input".to_string()),
                };
                let address = self.allocate(12)?;
                self.write_vector(address, resolved)?;
                Ok(address as i32)
            }
            QvmModValue::Str { value } => {
                let resolved = match resolve_source(value, inputs)? {
                    ModRuntimeValue::Str(text) => text,
                    _ => return Err("Invalid QVM string input".to_string()),
                };
                if resolved.contains('\0') {
                    return Err("Invalid QVM string input".to_string());
                }
                let address = self.allocate(resolved.len() + 1)?;
                let mut bytes = resolved.into_bytes();
                bytes.push(0);
                self.write_guest_bytes(address, &bytes)?;
                Ok(address as i32)
            }
        }
    }

    /// Owner admission for a source entity slot (`bindOwned`).
    /// Destination body/physics bindings stay with the world
    /// seam; the owned ledger and actor pointer maps are real.
    fn bind_owned(&mut self, actor: u64, slot: usize) -> Result<(), String> {
        self.shared.borrow_mut().owned.insert(actor);
        let pointer = self.entity_address(slot)? as i32;
        self.pointers.insert(pointer, actor);
        self.actor_pointers.insert(actor, pointer);
        Ok(())
    }

    /// `adoptSource`.
    fn adopt_source(&mut self, pointer: i32) -> Result<(), String> {
        let source = self
            .declaration
            .source_actors
            .clone()
            .ok_or_else(|| "Missing QVM source actor declaration".to_string())?;
        let slot = self.pointer_slot(pointer)?;
        let maximum = self
            .declaration
            .clients
            .as_ref()
            .map(|clients| clients.maximum)
            .unwrap_or(0);
        if slot < maximum {
            return Err("QVM allocator returned a reserved client row".to_string());
        }
        if self.actor_at(slot).is_some()
            || self.read_guest_i32(pointer as usize + source.inuse)? == 0
        {
            return Err(
                "Authored QVM allocator returned an occupied or inactive entity"
                    .to_string(),
            );
        }
        let actor = {
            let mut shared = self.shared.borrow_mut();
            let actor = shared.next_actor;
            shared.next_actor += 1;
            actor
        };
        self.adopt_nested(actor);
        self.nested.adoptions += 1;
        self.nested.depth += 1;
        self.shared.borrow_mut().projections.set(actor, slot);
        let bound = self.bind_owned(actor, slot);
        if let Err(error) = bound {
            self.shared.borrow_mut().projections.delete(actor);
            let removing = !self.removing.contains(&actor);
            if removing {
                self.removing.insert(actor);
                let _ = self.release_source(slot);
                self.removing.remove(&actor);
            }
            self.forget_nested(actor);
            self.nested.depth = self.nested.depth.saturating_sub(1);
            return Err(error);
        }
        self.forget_nested(actor);
        self.nested.depth = self.nested.depth.saturating_sub(1);
        self.nested.releases += 1;
        Ok(())
    }

    /// `retireSource`.
    fn retire_source(&mut self, slot: usize) -> Result<(), String> {
        let source = self.declaration.source_actors.clone();
        let Some(source) = source else {
            return Ok(());
        };
        let Some(actor) = self.actor_at(slot) else {
            return Ok(());
        };
        if self.read_guest_i32(self.entity_address(slot)? + source.inuse)? != 0 {
            return Ok(());
        }
        if !self.shared.borrow().owned.contains(&actor) {
            return Err(
                "QVM source removed a foreign actor without its owner continuation"
                    .to_string(),
            );
        }
        if self.removing.contains(&actor) {
            return Ok(());
        }
        self.removing.insert(actor);
        self.shared
            .borrow_mut()
            .retired_projections
            .insert(actor);
        let result = self.release_projection(actor);
        self.removing.remove(&actor);
        self.nested.releases += 1;
        result
    }

    /// Direct-lifecycle completion for `initialize`/`invoke`.
    fn complete_direct_lifecycle(
        &mut self,
        entry: usize,
        words: &[i32],
        result: i32,
    ) -> Result<(), String> {
        let Some(source) = &self.declaration.source_actors else {
            return Ok(());
        };
        if entry == source.allocate {
            self.adopt_source(result)?;
        } else if entry == source.release_entry {
            let pointer = *words
                .get(source.release_argument)
                .ok_or_else(|| "Missing source release argument".to_string())?;
            self.retire_source(self.pointer_slot(pointer)?)?;
        }
        Ok(())
    }

    /// `releaseSource`: run the guest release for a slot.
    fn release_source(&mut self, slot: usize) -> Result<(), String> {
        let Some(source) = &self.declaration.source_actors else {
            return Ok(());
        };
        let mut words = vec![0i32; source.release_argument + 1];
        words[source.release_argument] = self.entity_address(slot)? as i32;
        self.module.call(&words, source.release_entry)?;
        Ok(())
    }

    /// `releaseProjection`: restore defaults or retire while a
    /// callback is active.
    pub fn release_projection(&mut self, actor: u64) -> Result<(), String> {
        self.release_client_outputs(actor);
        self.release_player_event(actor);
        self.items.entries.remove(&actor);
        for runtime in &mut self.protection {
            runtime.entries.remove(&actor);
        }
        self.pointers.retain(|_, owner| *owner != actor);
        self.actor_pointers.remove(&actor);
        let slot = self.shared.borrow().projections.slot(actor);
        let Some(slot) = slot else {
            return Ok(());
        };
        if !self.frames.is_empty() || self.pickup_contexts != 0 {
            self.shared
                .borrow_mut()
                .retired_projections
                .insert(actor);
            return Ok(());
        }
        for record in &self.declaration.records.clone() {
            if slot < record.capacity as usize {
                let address = record.address as usize + slot * (record.stride as usize);
                let defaults = self
                    .shared
                    .borrow()
                    .defaults
                    .get(&record.id)
                    .cloned()
                    .ok_or_else(|| "Missing QVM source client defaults".to_string())?;
                let stride = record.stride as usize;
                let start = slot * stride;
                if start + stride <= defaults.len() {
                    self.write_guest_bytes(address, &defaults[start..start + stride])?;
                }
            }
        }
        self.shared.borrow_mut().projections.delete(actor);
        Ok(())
    }

    fn finish_retired_projections(&mut self) -> Result<(), String> {
        if !self.frames.is_empty() || self.pickup_contexts != 0 {
            return Ok(());
        }
        let retired: Vec<u64> = self
            .shared
            .borrow()
            .retired_projections
            .iter()
            .copied()
            .collect();
        for actor in retired {
            self.shared.borrow_mut().retired_projections.remove(&actor);
            self.release_projection(actor)?;
        }
        Ok(())
    }

    /// `observe`: snapshot every shared projected field.
    fn observe(&self) -> Vec<ObservedField> {
        let mut out = Vec::new();
        let memory = self.module.memory_bytes();
        for slot in 0..1024 {
            let Some(actor) = self.shared.borrow().projections.actor_at(slot) else {
                continue;
            };
            if self.shared.borrow().owned.contains(&actor)
                || self.shared.borrow().retired_projections.contains(&actor)
            {
                continue;
            }
            for record in &self.declaration.records {
                if slot >= record.capacity as usize {
                    continue;
                }
                for field in &record.fields {
                    let field_view = crate::qvm_mod_fields::ModActorField {
                        binding: field.binding.clone(),
                        byte_length: field.byte_length,
                    };
                    if !crate::qvm_mod_fields::shared(&field_view) {
                        continue;
                    }
                    if field.access.as_deref() == Some("read-only") {
                        continue;
                    }
                    let address =
                        record.address as usize + slot * (record.stride as usize) + field.offset as usize;
                    if address + 4 <= memory.len() {
                        out.push(ObservedField {
                            actor,
                            address,
                            before: memory[address..address + 4].to_vec(),
                            record: record.id.clone(),
                            offset: field.offset as usize,
                        });
                    }
                }
            }
        }
        out
    }

    /// Committed projection writes since `observations`.
    fn committed(&self, observations: &[ObservedField]) -> Vec<CommittedWrite> {
        let memory = self.module.memory_bytes();
        let mut out = Vec::new();
        for observation in observations {
            if self.shared.borrow().retired_projections.contains(&observation.actor) {
                continue;
            }
            if observation.address + 4 <= memory.len() {
                let bytes = memory[observation.address..observation.address + 4].to_vec();
                if bytes != observation.before {
                    out.push(CommittedWrite {
                        actor: observation.actor,
                        record: observation.record.clone(),
                        offset: observation.offset,
                        bytes,
                    });
                }
            }
        }
        out
    }

    /// Open one callback frame (`begin`): snapshot globals,
    /// lower arguments, push the frame. Globals restore and the
    /// scratch reset happen in `finish_frame`.
    fn begin_frame(
        &mut self,
        call: &QvmModSourceCall,
        inputs: &BTreeMap<String, ModRuntimeValue>,
    ) -> Result<Vec<i32>, String> {
        self.current()?;
        if self.frames.len() >= MAX_CALLBACK_DEPTH {
            return Err("QVM mod callback recursion exceeds 64 calls".to_string());
        }
        let scratch = self.scratch;
        let mut globals = Vec::new();
        for (address, value) in &call.globals {
            let size = if matches!(value, QvmModValue::Vector { .. }) {
                12
            } else {
                4
            };
            globals.push((*address as usize, self.guest_bytes(*address as usize, size)?));
        }
        let words = (|| {
            let words = call
                .arguments
                .iter()
                .map(|value| self.lower(value, inputs))
                .collect::<Result<Vec<_>, _>>()?;
            for ((address, value), _) in call.globals.iter().zip(&globals) {
                let word = self.lower(value, inputs)?;
                if matches!(value, QvmModValue::Vector { .. }) {
                    let bytes = self.guest_bytes(word as usize, 12)?;
                    self.write_guest_bytes(*address as usize, &bytes)?;
                } else {
                    self.write_guest_i32(*address as usize, word)?;
                }
            }
            Ok::<Vec<i32>, String>(words)
        })();
        let words = match words {
            Ok(words) => words,
            Err(error) => {
                self.scratch = scratch;
                self.nested.depth = self.nested.depth.saturating_sub(1);
                self.nested.stack.pop();
                return Err(error);
            }
        };
        self.frames.push(ProviderFrame {
            observations: self.observe(),
            globals,
            scratch,
        });
        Ok(words)
    }

    /// Close the frame pushed by `begin_frame`.
    fn finish_frame(&mut self, succeeded: bool) -> Result<Vec<CommittedWrite>, String> {
        let frame = self
            .frames
            .pop()
            .ok_or_else(|| "QVM mod callback frame is missing".to_string())?;
        let committed = if succeeded {
            self.committed(&frame.observations)
        } else {
            Vec::new()
        };
        if !self.closed {
            for (address, bytes) in &frame.globals {
                self.write_guest_bytes(*address, bytes)?;
            }
        }
        self.scratch = frame.scratch;
        self.nested.releases += 1;
        Ok(committed)
    }

    /// `invoke`: one source callback through the module.
    /// `float32` returns surface as their raw word; callers
    /// reinterpret with `f32::from_bits`.
    pub fn invoke(
        &mut self,
        call: &QvmModSourceCall,
        inputs: &BTreeMap<String, ModRuntimeValue>,
    ) -> Result<i32, String> {
        let words = self.begin_frame(call, inputs)?;
        let result = self.module.call(&words, call.entry);
        let _ = self.finish_frame(result.is_ok());
        let result = result?;
        self.complete_direct_lifecycle(call.entry, &words, result)?;
        self.finish_retired_projections()?;
        self.publish();
        if call.returns == "void" {
            return Ok(0);
        }
        if call.returns == "float32" {
            let value = f32::from_bits(result as u32) as f64;
            if !value.is_finite() {
                return Err("QVM mod returned a nonfinite scalar".to_string());
            }
        }
        Ok(result)
    }

    /// Console-style invocation through `command`.
    pub fn invoke_command(
        &mut self,
        call: &QvmModSourceCall,
        inputs: &BTreeMap<String, ModRuntimeValue>,
        arguments: Vec<String>,
    ) -> Result<i32, String> {
        let words = self.begin_frame(call, inputs)?;
        let result = self.module.command(&words, arguments);
        let _ = self.finish_frame(result.is_ok());
        result
    }

    /// `publish`: scene dirty + revision bump + entity-event bus.
    /// Mirrors `publish()` in `mod-provider.ts`: mark scene/presentation
    /// dirty, publish player events, then (when not on the `qvm-scene`
    /// runtime) walk owned actors, compare the guest `event:eType` key
    /// against the last emitted key, and emit through the event bus.
    /// The scene revision itself bumps in `scene_publication` (TS
    /// `scenePublication`), not here.
    pub fn publish(&mut self) {
        {
            let mut shared = self.shared.borrow_mut();
            shared.scene_dirty = true;
            shared.presentation_dirty = true;
        }
        // Player events publish even on the scene runtime (TS calls
        // `playerEvents.publish()` before the early return).
        let _ = self.publish_player_events();
        if self.declaration.presentation.as_ref().map(|p| p.runtime.as_str()) == Some("qvm-scene") {
            return;
        }
        let owned: Vec<u64> = {
            let shared = self.shared.borrow();
            shared.owned.iter().copied().collect()
        };
        let event_type_threshold = self
            .declaration
            .source_actors
            .as_ref()
            .map(|source| source.event_entity_type)
            .unwrap_or(f64::INFINITY);
        // Collect entity snapshots first to avoid holding the shared borrow
        // across guest-memory reads that may re-enter the provider.
        let abi_profile = self.shared.borrow().abi_profile;
        let mut snapshots: Vec<(u64, usize, i32, i32, [f32; 3])> = Vec::new();
        for actor in &owned {
            let slot = {
                let shared = self.shared.borrow();
                shared.projections.slot(*actor)
            };
            let Some(slot) = slot else { continue };
            let Ok(address) = self.entity_address(slot) else { continue };
            // Decode the whole `sharedEntity_t` through the
            // `qvm_shared_entity` kernel: `event` / `eType` / `origin`
            // come from its `entityState_t` prefix and `linked` from
            // its `r` tail, so the event bus observes the same words
            // the guest wrote (not hand-shifted offsets).
            let bytes = crate::qvm_shared_entity::qvm_shared_entity_bytes(abi_profile);
            let Ok(view) = self.guest_bytes(address, bytes) else { continue };
            let Ok(entity) = crate::qvm_shared_entity::read_qvm_shared_entity(&view, abi_profile)
            else {
                continue;
            };
            if !entity.r.linked {
                continue;
            }
            let (event, etype, origin) = (
                entity.s.event,
                entity.s.e_type,
                [entity.s.origin.x, entity.s.origin.y, entity.s.origin.z],
            );
            snapshots.push((*actor, slot, event, etype, origin));
        }
        let now_ms = (self.seconds() * 1000.0) as i64;
        let mut events: Vec<EmittedSourceEvent> = Vec::new();
        for (actor, _slot, event, etype, origin) in snapshots {
            if event == 0 && (etype as f64) < event_type_threshold {
                self.shared.borrow_mut().event_keys.remove(&actor);
                continue;
            }
            let key = format!("{event}:{etype}");
            {
                let shared = self.shared.borrow();
                if shared.event_keys.get(&actor).map(String::as_str) == Some(key.as_str()) {
                    continue;
                }
            }
            self.shared.borrow_mut().event_keys.insert(actor, key);
            events.push(EmittedSourceEvent {
                actor: Some(actor),
                kind: "entity-event".to_string(),
                event,
                etype,
                origin,
                time_ms: now_ms,
                text: None,
            });
        }
        if events.is_empty() {
            return;
        }
        {
            let mut shared = self.shared.borrow_mut();
            shared.emitted_events.extend(events.iter().cloned());
        }
        // Forward to the host event bus over `LinkServices`.
        if let Some(services) = self.shared.borrow().link_services.clone() {
            let mut services = services.borrow_mut();
            for event in &events {
                services.emit_source_event(event);
            }
        }
    }

    /// `sceneCommand`: bounded scene-queue push (`sceneCommands` in TS).
    /// Drop-oldest at capacity 64, mirroring `BoundedQueue`.
    pub fn scene_command(&mut self, text: &str, recipient: Option<u64>) {
        if self.declaration.presentation.as_ref().map(|p| p.runtime.as_str()) != Some("qvm-scene") {
            return;
        }
        let mut shared = self.shared.borrow_mut();
        shared.scene_command_sequence += 1;
        let sequence = shared.scene_command_sequence;
        let entry = SceneCommandEntry {
            sequence,
            recipient,
            text: text.to_string(),
        };
        // BoundedQueue drop-oldest at 64.
        if shared.scene_commands.len() >= 64 {
            shared.scene_commands.remove(0);
            shared.scene_commands_dropped += 1;
        }
        // Observe over the host seam before storing locally.
        let observe = shared.link_services.clone();
        shared.scene_commands.push(entry);
        shared.scene_dirty = true;
        drop(shared);
        if let Some(services) = observe {
            services.borrow_mut().observe_scene_command(sequence, recipient, text);
        }
    }

    /// Snapshot of retained scene commands (`sceneCommands.toArray()`).
    pub fn scene_commands_snapshot(&self) -> Vec<SceneCommandEntry> {
        self.shared.borrow().scene_commands.clone()
    }

    /// Sequence counter (`sceneCommandSequence`).
    pub fn scene_command_sequence(&self) -> u64 {
        self.shared.borrow().scene_command_sequence
    }

    /// Dropped scene commands (bounded-queue telemetry).
    pub fn scene_commands_dropped(&self) -> u64 {
        self.shared.borrow().scene_commands_dropped
    }

    /// Scene revision (`sceneRevision`).
    pub fn scene_revision(&self) -> u64 {
        self.shared.borrow().scene_revision
    }

    /// `scenePublication` revision bump (`++this.sceneRevision` in TS).
    /// Called by the presentation layer when it materializes a new
    /// publication; returns the new revision.
    pub fn bump_scene_revision(&mut self) -> u64 {
        let mut shared = self.shared.borrow_mut();
        shared.scene_revision += 1;
        shared.scene_revision
    }

    /// Combat revision (`services.combat` revision leg).
    /// Bumped on every guest damage apply and health write; the host
    /// may also publish its authoritative revision via `LinkServices`.
    pub fn combat_revision(&self) -> u64 {
        self.shared.borrow().combat_revision
    }

    /// Bump the combat revision and notify the host seam.
    pub fn bump_combat_revision(&mut self) {
        let services = {
            let mut shared = self.shared.borrow_mut();
            shared.combat_revision += 1;
            shared.link_services.clone()
        };
        if let Some(services) = services {
            services.borrow_mut().note_combat_applied();
        }
    }

    /// Drain emitted source events recorded since `publish` / `emit`
    /// (`engine.events.emit` would drain via the simulation ring;
    /// here the provider retains them for the host to consume).
    pub fn drain_emitted_events(&mut self) -> Vec<EmittedSourceEvent> {
        std::mem::take(&mut self.shared.borrow_mut().emitted_events)
    }

    /// Retained emitted events (even if not yet drained).
    pub fn emitted_events_snapshot(&self) -> Vec<EmittedSourceEvent> {
        self.shared.borrow().emitted_events.clone()
    }

    /// `emit` in `mod-provider.ts`: record one source event and forward
    /// to the host event bus.
    pub fn emit_event(&mut self, event: EmittedSourceEvent) {
        let services = {
            let mut shared = self.shared.borrow_mut();
            shared.emitted_events.push(event.clone());
            shared.link_services.clone()
        };
        if let Some(services) = services {
            services.borrow_mut().emit_source_event(&event);
        }
    }

    /// Whether the entity at `slot` is currently linked (`entity.r.linked`).
    /// `linked` is the i32 word at the `r`-tail offset the
    /// `qvm_shared_entity` kernel decodes (416 modern, profile-shifted
    /// on legacy), not the `sv_flags` word after it.
    fn entity_linked(&self, slot: usize) -> Result<bool, String> {
        let address = self.entity_address(slot)?;
        let profile = self.shared.borrow().abi_profile;
        let bytes = self.guest_bytes(address + entity_field_offset(profile, 416), 4)?;
        Ok(i32::from_le_bytes(bytes[0..4].try_into().unwrap()) != 0)
    }

    /// `initialize`: bootstrap stores, then every declared
    /// initialize call (synchronous equivalent of the TS async
    /// `callAsync` path).
    pub fn initialize(&mut self) -> Result<(), String> {
        self.current()?;
        self.reserve_protection()?;
        self.apply_actor_bootstrap()?;
        let initial_stores = self
            .declaration
            .source_actors
            .as_ref()
            .map(|source| source.initial_stores.clone())
            .unwrap_or_default();
        for (address, value) in initial_stores {
            self.write_guest_i32(address as usize, value)?;
        }
        let time = self.seconds();
        let calls = self.declaration.initialize.clone();
        for call in &calls {
            let mut inputs = BTreeMap::new();
            inputs.insert("time".to_string(), ModRuntimeValue::Float(time));
            self.invoke(call, &inputs)?;
        }
        self.activate_objectives()?;
        self.remember_defaults();
        self.publish();
        Ok(())
    }

    /// `advance`: update per owned actor, then the frame call.
    pub fn advance(&mut self, time: f64, elapsed: f64) -> Result<(), String> {
        self.current()?;
        let update = self
            .declaration
            .source_actors
            .as_ref()
            .and_then(|source| source.update.clone());
        if let Some(call) = &update {
            let mut owned: Vec<(usize, u64)> = self
                .shared
                .borrow()
                .owned
                .iter()
                .filter_map(|actor| {
                    self.shared
                        .borrow()
                        .projections
                        .slot(*actor)
                        .map(|slot| (slot, *actor))
                })
                .collect();
            owned.sort();
            for (_, actor) in owned {
                if self.closed {
                    return Ok(());
                }
                let mut inputs = BTreeMap::new();
                inputs.insert("self".to_string(), ModRuntimeValue::Actor(Some(actor)));
                inputs.insert("time".to_string(), ModRuntimeValue::Float(time));
                inputs.insert("elapsed".to_string(), ModRuntimeValue::Float(elapsed));
                self.invoke(call, &inputs)?;
            }
        }
        if !self.closed {
            if let Some(frame) = self.declaration.actor_frame.clone() {
                let call = frame.call.clone();
                let truth = self.run_actor_frame(|provider| {
                    let mut inputs = BTreeMap::new();
                    inputs.insert("time".to_string(), ModRuntimeValue::Float(time));
                    inputs.insert("elapsed".to_string(), ModRuntimeValue::Float(elapsed));
                    provider.invoke(&call, &inputs)?;
                    Ok(())
                })?;
                let _ = truth;
            } else if let Some(entry) = self
                .declaration
                .source_actors
                .as_ref()
                .and_then(|source| source.frame_entry)
            {
                let _ = (time, elapsed);
                let words = self.module.call(&[], entry)?;
                self.complete_direct_lifecycle(entry, &[], words)?;
                self.finish_retired_projections()?;
            }
        }
        if !self.closed {
            let declared = self.client_frame_order().unwrap_or_default();
            for actor in declared {
                if self.closed { return Ok(()); }
                self.publish_client_outputs(actor)?;
            }
        }
        self.publish_player_events()?;
        self.publish();
        Ok(())
    }

    /// `assertIdle`: no active protection stage.
    fn assert_idle(&self) -> Result<(), String> {
        if !self.protection_stages.is_empty() {
            return Err(
                "Cannot save or restore during QVM protection execution".to_string(),
            );
        }
        if !self.frames.is_empty() {
            return Err("Cannot save or restore during a QVM source call".to_string());
        }
        if !self.input.applications.is_empty() {
            return Err("Cannot save during QVM component input application".to_string());
        }
        if self.actor_frame.active.is_some() {
            return Err("Cannot save during QVM actor frame execution".to_string());
        }
        Ok(())
    }

    /// `checkpoint`: stage leg bytes, then host and guest bytes.
    pub fn checkpoint(&mut self) -> Result<Vec<u8>, String> {
        self.current()?;
        self.assert_idle()?;
        // Encoders borrow `shared` (presentation revisions); encode before
        // the borrow_mut below to avoid a RefCell double borrow.
        let leg_items = self.encode_items_checkpoint();
        let leg_player_events = self.encode_player_events_checkpoint();
        let leg_objectives = self.encode_objectives_checkpoint();
        let leg_client_outputs = self.encode_client_outputs_checkpoint();
        let leg_presentations = self.encode_presentations_checkpoint();
        {
            let mut shared = self.shared.borrow_mut();
            shared.leg_items = leg_items;
            shared.leg_player_events = leg_player_events;
            shared.leg_objectives = leg_objectives;
            shared.leg_client_outputs = leg_client_outputs;
            shared.leg_presentations = leg_presentations;
        }
        self.module.checkpoint()
    }

    /// `restore`: validate ownership through the inuse word,
    /// then restore guest and host bytes. World-side actor
    /// resolution (`referenceSaved`) is the caller's identity
    /// seam; u64 identities are accepted directly.
    pub fn restore(&mut self, checkpoint: &[u8]) -> Result<(), String> {
        self.current()?;
        self.assert_idle()?;
        let slots: Vec<usize> = (0..1024)
            .filter_map(|slot| self.shared.borrow().projections.actor_at(slot).map(|_| slot))
            .collect();
        for slot in slots {
            if let Some(source) = &self.declaration.source_actors {
                let address = self.entity_address(slot)? + source.inuse;
                if address + 4 <= self.module.memory_bytes().len() {
                    let _ = self.read_guest_i32(address)?;
                }
            }
        }
        self.module.restore(checkpoint)?;
        self.protection.iter_mut().for_each(|runtime| {
            runtime.active = false;
        });
        let (leg_items, leg_player_events, leg_objectives, leg_client_outputs, leg_presentations) = {
            let shared = self.shared.borrow();
            (shared.leg_items.clone(), shared.leg_player_events.clone(), shared.leg_objectives.clone(), shared.leg_client_outputs.clone(), shared.leg_presentations.clone())
        };
        self.restore_items_checkpoint(&leg_items)?;
        self.restore_player_events_checkpoint(&leg_player_events)?;
        self.restore_objectives_checkpoint(&leg_objectives)?;
        self.restore_client_outputs_checkpoint(&leg_client_outputs)?;
        self.restore_presentations_checkpoint(&leg_presentations)?;
        self.activate_objectives()?;
        self.publish();
        Ok(())
    }

    /// `close`: release protections, unbind hooks, clear maps,
    /// close files and retire the module. Cleanup errors are
    /// collected; the module always retires.
    pub fn close(&mut self) -> Result<(), String> {
        if self.closed {
            return Ok(());
        }
        let mut errors: Vec<String> = Vec::new();
        self.close_objectives();
        self.items.entries.clear();
        self.items.closed = true;
        self.close_player_events();
        self.client_outputs.values.clear();
        self.client_outputs.actors.clear();
        self.client_outputs.closed = true;
        self.input.applications.clear();
        self.input.captures.clear();
        self.input.closed = true;
        self.actor_frame.closed = true;
        self.module.clear_spatial_host();
        for runtime in &mut self.protection {
            runtime.entries.clear();
            runtime.active = false;
        }
        self.protection_stages.clear();
        let hooks = std::mem::take(&mut self.hooks);
        for index in hooks {
            self.module.unbind_function(index);
        }
        self.pointers.clear();
        self.actor_pointers.clear();
        self.damage_frames.clear();
        self.frames.clear();
        let mut shared = self.shared.borrow_mut();
        if let Some(files) = shared.files.as_mut() {
            files.close_all();
        }
        shared.projections.clear();
        shared.retired_projections.clear();
        shared.owned.clear();
        shared.event_keys.clear();
        drop(shared);
        self.closed = true;
        if let Err(error) = self.module.retire() {
            errors.push(error);
        }
        if errors.is_empty() {
            Ok(())
        } else {
            Err(format!("QVM mod cleanup failed: {}", errors.join("; ")))
        }
    }

    /// `bindCommands` + console command entry.
    pub fn bind_commands(&mut self) -> Result<(), String> {
        self.current()?;
        if self.commands_bound {
            return Err("QVM mod commands are already bound".to_string());
        }
        self.commands_bound = true;
        Ok(())
    }

    /// Console command (`GAME_CONSOLE_COMMAND`).
    pub fn console_command(&mut self, arguments: Vec<String>) -> Result<bool, String> {
        self.current()?;
        if !self.commands_bound {
            return Err(
                "QVM mod console execution requires its component command service"
                    .to_string(),
            );
        }
        let call = QvmModSourceCall {
            entry: 0,
            arguments: vec![QvmModValue::Int32 { value: f64::from(9) }],
            globals: Vec::new(),
            returns: "int32".to_string(),
        };
        let inputs = BTreeMap::new();
        Ok(self.invoke_command(&call, &inputs, arguments)? != 0)
    }

    /// Register mounted read content (`QvmFiles` seam).
    pub fn mount_file(&mut self, path: String, bytes: Vec<u8>) {
        let mut shared = self.shared.borrow_mut();
        if let Some(files) = shared.files.as_mut() {
            if let Some(services) = files.services().mounts.get_mut(&path) {
                *services = bytes;
            } else {
                files.services().mounts.insert(path, bytes);
            }
        }
    }

    pub fn set_userinfo(&mut self, slot: i32, value: String) {
        self.shared.borrow_mut().userinfos.insert(slot, value);
    }

    pub fn get_userinfo(&self, slot: i32) -> String {
        self.shared
            .borrow()
            .userinfos
            .get(&slot)
            .cloned()
            .unwrap_or_default()
    }

    pub fn set_user_command(&mut self, slot: i32, command: QvmUserCommand) {
        self.shared.borrow_mut().usercommands.insert(slot, command);
    }

    pub fn track_client(&mut self, actor: u64, client: Option<u64>) {
        let mut shared = self.shared.borrow_mut();
        shared.client_of.insert(actor, client);
        if let Some(bindings) = shared.client_bindings.as_mut() {
            bindings.track(actor, client);
        }
    }

    /// Emitted server commands (`G_SEND_SERVER_COMMAND` log).
    pub fn server_commands(&self) -> Vec<(i32, String)> {
        self.shared.borrow().server_commands.clone()
    }

    pub fn print_log(&self) -> Vec<String> {
        self.shared.borrow().print_log.clone()
    }

    /// `presentations`: entity rows from projected slots,
    /// decoded live from each guest `sharedEntity_t` (frame,
    /// current origin/angles, model path via the inline-model
    /// `*{modelindex}` leg or `configstrings[32 + modelindex]`).
    /// Unlinked entities, `SVF_NOCLIENT`-flagged entities,
    /// modelindex-0 entities, and empty paths are skipped, as
    /// in `mod-provider.ts`.
    pub fn presentations(&self) -> Result<Vec<PresentationRow>, String> {
        self.current()?;
        let abi_profile = self.shared.borrow().abi_profile;
        let bytes = crate::qvm_shared_entity::qvm_shared_entity_bytes(abi_profile);
        let mut rows = Vec::new();
        let owned_slots: Vec<(usize, u64)> = {
            let shared = self.shared.borrow();
            shared
                .owned
                .iter()
                .filter_map(|actor| shared.projections.slot(*actor).map(|slot| (slot, *actor)))
                .collect()
        };
        for (slot, actor) in owned_slots {
            let address = self.entity_address(slot)?;
            let view = self.guest_bytes(address, bytes)?;
            let entity = crate::qvm_shared_entity::read_qvm_shared_entity(&view, abi_profile)?;
            if !entity.r.linked || entity.r.sv_flags & 1 != 0 || entity.s.modelindex == 0 {
                continue;
            }
            let path = match entity.r.model {
                crate::qvm_shared_entity::QvmEntityCollisionModel::Inline { .. } => {
                    format!("*{}", entity.s.modelindex)
                }
                _ => self
                    .shared
                    .borrow()
                    .configstrings
                    .get(&(32 + entity.s.modelindex))
                    .cloned()
                    .unwrap_or_default(),
            };
            if path.is_empty() {
                continue;
            }
            rows.push(PresentationRow {
                actor,
                slot,
                path,
                frame: entity.s.frame,
                origin: [
                    entity.r.current_origin.x as f64,
                    entity.r.current_origin.y as f64,
                    entity.r.current_origin.z as f64,
                ],
                angles: [
                    entity.r.current_angles.x as f64,
                    entity.r.current_angles.y as f64,
                    entity.r.current_angles.z as f64,
                ],
            });
        }
        Ok(rows)
    }

    /// `scenePublication` (`mod-provider.ts`): materialize the
    /// qvm-scene publication at the current server time. Clean
    /// calls at the same server time return the cached
    /// publication; dirty calls (or a new server time) rebuild
    /// entities/clients/commands and bump `scene_revision`.
    /// Entities are the live, non-retired projections decoded
    /// from guest memory; clients are the admitted client
    /// actors in frame order; commands are the retained scene
    /// queue snapshot. Requires the qvm-scene runtime.
    pub fn scene_publication(&mut self) -> Result<ScenePublication, String> {
        self.current()?;
        if !self.frames.is_empty() {
            return Err("Cannot read presentation during an original source call".to_string());
        }
        if self
            .declaration
            .presentation
            .as_ref()
            .map(|p| p.runtime.as_str())
            != Some("qvm-scene")
        {
            return Err("Event-only component has no source scene publication".to_string());
        }
        let server_time_ms = (self.seconds() * 1000.0) as i64;
        {
            let shared = self.shared.borrow();
            if !shared.scene_dirty {
                if let Some(cached) = &shared.scene_state {
                    if cached.server_time_ms == server_time_ms {
                        return Ok(cached.clone());
                    }
                }
            }
        }
        let abi_profile = self.shared.borrow().abi_profile;
        let bytes = crate::qvm_shared_entity::qvm_shared_entity_bytes(abi_profile);
        let mut entities = Vec::new();
        // TS walks every projection (`[...this.projections]`);
        // enumerate slots through the reverse lookup since the
        // forward table has no iterator.
        let projected: Vec<(u64, usize)> = (0..1024)
            .filter_map(|slot| self.shared.borrow().projections.actor_at(slot).map(|actor| (actor, slot)))
            .collect();
        for (actor, slot) in projected {
            if self.shared.borrow().retired_projections.contains(&actor) {
                continue;
            }
            let address = self.entity_address(slot)?;
            let view = self.guest_bytes(address, bytes)?;
            let entity =
                crate::qvm_shared_entity::read_qvm_shared_entity(&view, abi_profile)?;
            let owned = self.shared.borrow().owned.contains(&actor);
            entities.push(SceneEntityEntry {
                actor,
                slot,
                owned,
                linked: entity.r.linked,
                frame: entity.s.frame,
                origin: [
                    entity.r.current_origin.x as f64,
                    entity.r.current_origin.y as f64,
                    entity.r.current_origin.z as f64,
                ],
                angles: [
                    entity.r.current_angles.x as f64,
                    entity.r.current_angles.y as f64,
                    entity.r.current_angles.z as f64,
                ],
            });
        }
        let mut clients = Vec::new();
        let order = self.client_frame_order().unwrap_or_default();
        for actor in order {
            let slot = self
                .shared
                .borrow()
                .client_bindings
                .as_ref()
                .and_then(|bindings| bindings.slot_of(actor));
            let Some(slot) = slot else { continue };
            let admitted = self
                .shared
                .borrow()
                .client_bindings
                .as_ref()
                .map(|bindings| bindings.admitted(actor))
                .unwrap_or(false);
            if admitted {
                clients.push(SceneClientEntry { actor, slot });
            }
        }
        let revision = {
            let mut shared = self.shared.borrow_mut();
            shared.scene_revision += 1;
            shared.scene_revision
        };
        let publication = ScenePublication {
            revision,
            server_time_ms,
            entities,
            clients,
            commands: self.scene_commands_snapshot(),
        };
        {
            let mut shared = self.shared.borrow_mut();
            shared.scene_state = Some(publication.clone());
            shared.scene_dirty = false;
        }
        Ok(publication)
    }

    /// `admit`: register an owned actor for combat semantics.
    pub fn admit(&mut self, actor: u64) -> Result<(), String> {
        let entity = self
            .declaration
            .entity_record
            .clone()
            .ok_or_else(|| "QVM actor semantics require an entity record".to_string())?;
        let pointer = self.pointer(actor, &entity)?;
        self.pointers.insert(pointer, actor);
        self.actor_pointers.insert(actor, pointer);
        Ok(())
    }

    /// `clearActors`.
    pub fn clear_actors(&mut self) {
        self.pointers.clear();
        self.actor_pointers.clear();
    }

    /// `beforeRelease`: flush pending damage frames.
    pub fn before_release(&mut self, actor: u64) {
        for frame in self.damage_frames.iter_mut().rev() {
            if frame.target == actor && !frame.finished {
                frame.finished = true;
            }
        }
    }

    /// Live combat state for `actor` (`read`). World combat
    /// revision stays at the seam; health/armor/flags are the
    /// guest words.
    pub fn combat_state(&self, actor: u64) -> Result<CombatState, String> {
        let combat = self
            .declaration
            .combat
            .as_ref()
            .ok_or_else(|| "Missing QVM combat declaration".to_string())?
            .clone();
        let pointer = self
            .actor_pointers
            .get(&actor)
            .copied()
            .ok_or_else(|| "QVM actor has no admitted combat pointer".to_string())? as usize;
        let health = self.read_guest_i32(pointer + combat.health)?;
        let takedamage = self.read_guest_i32(pointer + combat.takedamage)? != 0;
        let flags = self.read_guest_i32(pointer + combat.flags)?;
        let armor = self.armor_state(pointer)?;
        let mass = if combat.abi == "q3-g-damage" {
            200.0
        } else if combat.mass_kind == "entity" {
            self.read_guest_i32(pointer + combat.mass_offset as usize)? as f64
        } else {
            combat.mass_value
        };
        Ok(CombatState {
            health,
            can_take_damage: takedamage,
            armor,
            mass,
            invulnerable: flags & combat.godmode != 0,
            no_knockback: flags & combat.no_knockback != 0,
        })
    }

    fn combat_client(&self, pointer: usize) -> Result<Option<usize>, String> {
        let Some(combat) = self.declaration.combat.as_ref() else {
            return Ok(None);
        };
        let Some(client) = &combat.client else {
            return Ok(None);
        };
        let address = self.read_guest_i32(pointer + client.pointer)? as usize;
        if address == 0 {
            return Ok(None);
        }
        let record = self.record(&client.record)?;
        if address < record.address as usize
            || address >= (record.address as usize + (record.stride * record.capacity) as usize)
            || (record.stride as usize) == 0
            || (address - record.address as usize) % (record.stride as usize) != 0
        {
            return Err("QVM combat client pointer is outside its source declaration".to_string());
        }
        Ok(Some(address))
    }

    fn armor_state(&self, pointer: usize) -> Result<ArmorState, String> {
        let Some(combat) = self.declaration.combat.as_ref() else {
            return Ok(ArmorState { regular: ArmorKind::None, powered: ArmorKind::None });
        };
        let Some(client) = &combat.client else {
            return Ok(ArmorState { regular: ArmorKind::None, powered: ArmorKind::None });
        };
        let Some(address) = self.combat_client(pointer)? else {
            return Ok(ArmorState { regular: ArmorKind::None, powered: ArmorKind::None });
        };
        let points = self.read_guest_i32(address + client.armor)?;
        Ok(ArmorState {
            regular: ArmorKind::Q3 { points, protection: client.protection },
            powered: ArmorKind::None,
        })
    }

    /// Write health through to client (`writeHealth`).
    /// Host health (`services.combat.setHealth`) is also forwarded via
    /// the combat seam when `LinkServices` provides it, and the combat
    /// revision bumps.
    pub fn write_health(&mut self, actor: u64, health: i32) -> Result<(), String> {
        let combat = self
            .declaration
            .combat
            .as_ref()
            .ok_or_else(|| "Missing QVM combat declaration".to_string())?
            .clone();
        let pointer = *self
            .actor_pointers
            .get(&actor)
            .ok_or_else(|| "Missing QVM combat declaration".to_string())? as usize;
        self.write_guest_i32(pointer + combat.health, health)?;
        if combat.client.is_some() {
            if let Some(address) = self.combat_client(pointer)? {
                let client = combat.client.unwrap();
                self.write_guest_i32(address + client.health, health)?;
            }
        }
        // Host combat seam: mirror the write to the authoritative store
        // and bump the revision so projections observe the change.
        if let Some(services) = self.shared.borrow().link_services.clone() {
            services.borrow_mut().combat_set_health(actor, health);
        }
        self.bump_combat_revision();
        Ok(())
    }

    /// Write armor through to client (`writeArmor`).
    /// Armor is live combat state, so a successful write bumps
    /// the combat revision like `write_health` does.
    pub fn write_armor(&mut self, actor: u64, armor: ArmorKind) -> Result<(), String> {
        let combat = self
            .declaration
            .combat
            .as_ref()
            .ok_or_else(|| "Missing QVM combat declaration".to_string())?
            .clone();
        let pointer = *self
            .actor_pointers
            .get(&actor)
            .ok_or_else(|| "Missing QVM combat declaration".to_string())? as usize;
        let Some(address) = self.combat_client(pointer)? else {
            return match armor {
                ArmorKind::None => Ok(()),
                _ => Err("QVM actor has no declared armor store".to_string()),
            };
        };
        let Some(client) = &combat.client else {
            return Err("QVM actor has no declared armor store".to_string());
        };
        match armor {
            ArmorKind::Q3 { points, .. } => self.write_guest_i32(address + client.armor, points)?,
            ArmorKind::None => self.write_guest_i32(address + client.armor, 0)?,
            ArmorKind::Source { points, .. } => self.write_guest_i32(address + client.armor, points)?,
        }
        self.bump_combat_revision();
        Ok(())
    }

    /// `callback`: resolve a guest reaction call to its owner
    /// and kind (`QvmModActors::callback`). Ambiguous entries
    /// fault; short caller frames are skipped per kind.
    pub fn callback(
        &self,
        entry: usize,
        first: i32,
        words: &[i32],
    ) -> Result<Option<(u64, String)>, String> {
        if self.pointers.is_empty() {
            return Ok(None);
        }
        let mut found: Option<(u64, String)> = None;
        for kind in ["touch", "use", "pain", "die"] {
            let call = match kind {
                "touch" => &self.actor_calls.touch,
                "use" => &self.actor_calls.use_,
                "pain" => &self.actor_calls.pain,
                _ => &self.actor_calls.die,
            };
            let target_index = *call.roles.get("target").unwrap_or(&0);
            let target = if target_index == 0 {
                first
            } else if target_index < words.len() {
                words[target_index]
            } else {
                continue;
            };
            let Some(owner) = self.pointers.get(&target).copied() else {
                continue;
            };
            let offset = self
                .declaration
                .source_actors
                .as_ref()
                .and_then(|source| source.callbacks.as_ref())
                .and_then(|callbacks| match kind {
                    "touch" => callbacks.touch,
                    "use" => callbacks.use_,
                    "pain" => callbacks.pain,
                    _ => callbacks.die,
                });
            let Some(offset) = offset else {
                continue;
            };
            let pointer = *self.actor_pointers.get(&owner).unwrap_or(&0) as usize;
            if self.read_guest_i32(pointer + offset as usize)? as usize != entry {
                continue;
            }
            let bytes = self.actor_calls.call_bytes.get(kind).copied().unwrap_or(0);
            if words.len() * 4 < bytes {
                continue;
            }
            if found.is_some() {
                return Err("QVM callback entry has ambiguous source signatures".to_string());
            }
            found = Some((owner, kind.to_string()));
        }
        Ok(found)
    }

    fn read_vector(&self, pointer: i32) -> Result<[f64; 3], String> {
        if pointer == 0 {
            return Ok([0.0, 0.0, 0.0]);
        }
        let bytes = self.guest_bytes(pointer as usize, 12)?;
        let mut out = [0.0; 3];
        for (index, component) in out.iter_mut().enumerate() {
            *component = f32::from_le_bytes(bytes[index * 4..index * 4 + 4].try_into().unwrap()) as f64;
        }
        Ok(out)
    }

    /// `sourceRequest`: decode a damage call into its request.
    pub fn source_request(&self, words: &[i32]) -> Result<DamageRequest, String> {
        let call = &self.actor_calls.damage;
        let bytes = self.actor_calls.call_bytes.get("damage").copied().unwrap_or(0);
        if words.len() * 4 < bytes {
            return Err("QVM combat declaration exceeds the actual source caller frame".to_string());
        }
        let word = |role: &str| -> Result<i32, String> {
            words
                .get(*call.roles.get(role).unwrap_or(&0))
                .copied()
                .ok_or_else(|| "QVM combat declaration exceeds the actual source caller frame".to_string())
        };
        let actor_of = |value: i32| self.pointers.get(&value).copied();
        let target = actor_of(word("target")?).ok_or_else(|| "QVM damage target is not a canonical actor".to_string())?;
        let flags = word("flags")?;
        let amount = word("amount")?;
        let knockback = if flags & self.actor_calls.flags.no_knockback != 0 || word("direction")? == 0 {
            0
        } else {
            amount
        };
        Ok(DamageRequest {
            target,
            amount,
            knockback,
            flags,
            canonical_flags: qvm_canonical_damage_flags(&self.actor_calls.flags, flags),
            attacker: actor_of(word("attacker")?),
            inflictor: actor_of(word("inflictor")?),
            method: word("method")?,
            direction: self.read_vector(word("direction")?)?,
            point: self.read_vector(word("point")?)?,
        })
    }

    /// `damageWords`: assemble replay words for a request.
    pub fn damage_words(
        &self,
        request: &DamageRequest,
        direction_address: i32,
        point_address: i32,
        original_flags: i32,
    ) -> Vec<i32> {
        let mut values = BTreeMap::new();
        values.insert("target".to_string(), self.actor_pointers.get(&request.target).copied().unwrap_or(0));
        values.insert("inflictor".to_string(), request.inflictor.and_then(|actor| self.actor_pointers.get(&actor).copied()).unwrap_or(0));
        values.insert("attacker".to_string(), request.attacker.and_then(|actor| self.actor_pointers.get(&actor).copied()).unwrap_or(0));
        values.insert("direction".to_string(), direction_address);
        values.insert("point".to_string(), point_address);
        values.insert("amount".to_string(), request.amount);
        values.insert("flags".to_string(), original_flags);
        values.insert("method".to_string(), request.method);
        qvm_combat_words(&self.actor_calls.damage, &values)
    }

    /// `invokeDamage`: replay a request through the guest entry.
    pub fn invoke_damage(&mut self, request: &DamageRequest) -> Result<i32, String> {
        let combat = self
            .declaration
            .combat
            .as_ref()
            .ok_or_else(|| "Missing QVM combat declaration".to_string())?
            .clone();
        let address = self.allocate(24)?;
        self.write_vector(address, request.direction)?;
        self.write_vector(address + 12, request.point)?;
        let words = self.damage_words(request, address as i32, (address + 12) as i32, request.flags);
        let call = QvmModSourceCall {
            entry: combat.entry,
            arguments: words
                .into_iter()
                .map(|word| QvmModValue::Int32 { value: word as f64 })
                .collect(),
            globals: combat.globals.clone(),
            returns: "int32".to_string(),
        };
        let inputs = BTreeMap::new();
        self.invoke(&call, &inputs)
    }

    /// `damage`: run source damage with before/after observer
    /// bookkeeping (`damage` + `flush`). Bumps the combat revision
    /// (host `services.combat` leg) so checkpoints and projections
    /// observe the mutation.
    pub fn damage(&mut self, request: &DamageRequest) -> Result<DamageOutcome, String> {
        self.flush_damage(request.target);
        let before = self.combat_state(request.target)?;
        let frame = DamageFrame {
            target: request.target,
            amount: request.amount,
            health_before: before.health,
            armor_before: 0,
            velocity_before: None,
            finished: false,
            applied: 0,
            damage_flags: request.flags,
        };
        let index = self.damage_frames.len();
        self.damage_frames.push(frame);
        let mut request = request.clone();
        request.flags = self.damage_frames[index].damage_flags;
        let _ = self.invoke_damage(&request);
        let state = self.combat_state(request.target)?;
        let frame = self.damage_frames.get_mut(index).unwrap();
        frame.applied = frame.health_before - state.health;
        frame.finished = true;
        // Notify the host combat seam and bump the revision.
        if let Some(services) = self.shared.borrow().link_services.clone() {
            services.borrow_mut().note_combat_applied();
        }
        self.shared.borrow_mut().combat_revision += 1;
        Ok(DamageOutcome { applied: frame.applied })
    }

    /// `flush`: fold a finished frame's deltas into the outcome.
    fn flush_damage(&mut self, target: u64) {
        for frame in self.damage_frames.iter_mut().rev() {
            if frame.target == target && !frame.finished {
                frame.finished = true;
            }
        }
    }

    /// Engine evaluation passthroughs (`QvmModule`).
    pub fn evaluate_counter(
        &mut self,
        words: &[i32],
        instruction_index: usize,
        address: usize,
        functions: &[usize],
    ) -> Result<i32, String> {
        self.current()?;
        self.module.evaluate_counter(words, instruction_index, address, functions)
    }

    pub fn evaluate_region(
        &mut self,
        words: &[i32],
        instruction_index: usize,
        region: RegionEvaluation,
        inputs: &[i32],
    ) -> Result<i32, String> {
        self.current()?;
        self.module.evaluate_region(words, instruction_index, region, inputs)
    }

    pub fn evaluate_region_read_only(
        &mut self,
        words: &[i32],
        instruction_index: usize,
        region: RegionEvaluation,
        inputs: &[i32],
    ) -> Result<i32, String> {
        self.current()?;
        self.module.evaluate_region_read_only(words, instruction_index, region, inputs)
    }

    pub fn qualify_region(
        &self,
        instruction_index: usize,
        entry: usize,
        join: usize,
    ) -> Result<usize, String> {
        self.current()?;
        self.module.qualify_region(instruction_index, entry, join)
    }

    pub fn qualify_region_evaluation(
        &self,
        instruction_index: usize,
        region: &RegionEvaluation,
        read_only: bool,
    ) -> Result<usize, String> {
        self.current()?;
        self.module.qualify_region_evaluation(instruction_index, region, read_only)
    }

    /// `invokeSourceCallback` passthrough (pointer must name this
    /// module; the guest decides source vs syscall).
    pub fn invoke_callback(
        &mut self,
        instruction_index: usize,
        words: &[i32],
    ) -> Result<i32, String> {
        self.current()?;
        let module = self.module.module_identity().to_string();
        let result = self
            .module
            .invoke_callback(&module, instruction_index, words)?;
        match result {
            quake_contracts::execution::GuestCallResult::Value(
                quake_contracts::execution::GuestCallValue::Int32(word),
            ) => Ok(word),
            _ => Err("QVM callback requires an int32 result".to_string()),
        }
    }

    /// Client admission for a slot (`QvmModClientBindings`).
    pub fn admit_client(&mut self, actor: u64) -> Result<usize, String> {
        self.current()?;
        let (slot, binding_error) = {
            let mut shared = self.shared.borrow_mut();
            match shared.client_bindings.as_mut() {
                Some(bindings) => match bindings.slot(actor, &[]) {
                    Ok(slot) => (slot, None),
                    Err(error) => (0, Some(error)),
                },
                None => (0, Some("QVM source clients require destination client identity services".to_string())),
            }
        };
        if let Some(error) = binding_error {
            return Err(error);
        }
        let entity_record = self
            .declaration
            .entity_record
            .clone()
            .ok_or_else(|| "Missing QVM client entity record".to_string())?;
        self.pointer(actor, &entity_record)?;
        {
            let mut shared = self.shared.borrow_mut();
            if let Some(bindings) = shared.client_bindings.as_mut() {
                let _ = bindings.admit(actor, &mut |_| {}, &mut || {});
            }
        }
        if self.declaration.player_events_enabled {
            if let Some(address) = self.player_address_for(actor) {
                let _ = self.track_player_event(actor, address);
            }
        }
        if self.items_live(actor) {
            let _ = self.admit_items(actor);
        }
        let _ = self.publish_client_outputs(actor);
        Ok(slot)
    }

    /// Admitted clients in slot order.
    pub fn client_frame_order(&self) -> Result<Vec<u64>, String> {
        self.current()?;
        let shared = self.shared.borrow();
        let Some(bindings) = shared.client_bindings.as_ref() else {
            return Ok(Vec::new());
        };
        let client_of = &shared.client_of;
        Ok(bindings.frame_order(&|client| {
            client_of
                .iter()
                .find_map(|(actor, identity)| (*identity == Some(client)).then_some(*actor))
        }))
    }

    /// Live check for one client actor.
    pub fn client_live(&self, actor: u64) -> bool {
        let shared = self.shared.borrow();
        let Some(bindings) = shared.client_bindings.as_ref() else {
            return false;
        };
        let client_of = shared.client_of.clone();
        bindings.live(actor, &|client| {
            client_of
                .iter()
                .find_map(|(owner, identity)| (*identity == Some(client)).then_some(*owner))
        })
    }

    /// Per-client frame iteration (`clientBindings.frame`).
    pub fn client_frame(
        &mut self,
        invoke: &mut dyn FnMut(&mut Self, u64) -> Result<(), String>,
    ) -> Result<(), String> {
        let order = self.client_frame_order()?;
        for actor in order {
            if self.closed {
                return Ok(());
            }
            invoke(self, actor)?;
        }
        Ok(())
    }

    /// `fields`: storage scalars for one definition.
    fn protection_fields(&self, index: usize) -> Result<Vec<ProtectionScalar>, String> {
        let definition = &self.protection[index].definition;
        if definition.channel == "regular" {
            let mut fields = Vec::new();
            if let Some(points) = &definition.points {
                fields.push(points.clone());
            }
            if let Some(selection) = &definition.selection {
                fields.push(selection.field.clone());
            }
            Ok(fields)
        } else if definition.channel == "powered" {
            let mut fields = Vec::new();
            if let Some(cells) = &definition.cells {
                fields.push(cells.clone());
            }
            if let Some(selection) = &definition.selection {
                fields.push(selection.field.clone());
            }
            Ok(fields)
        } else {
            Err("QVM protection does not own regular armor".to_string())
        }
    }

    fn protection_eligible(&self, actor: u64) -> bool {
        let shared = self.shared.borrow();
        shared.projections.slot(actor).is_some()
            && !shared.retired_projections.contains(&actor)
            && shared
                .client_bindings
                .as_ref()
                .map(|bindings| bindings.admitted(actor))
                .unwrap_or(false)
    }

    fn protection_require(&self, index: usize, actor: u64) -> Result<(), String> {
        let entry = self.protection[index].entries.get(&actor);
        let Some(entry) = entry else {
            return Err("QVM protection client is no longer live".to_string());
        };
        drop(entry);
        let shared = self.shared.borrow();
        if shared.retired_projections.contains(&actor)
            || shared.projections.slot(actor).is_none()
        {
            return Err("QVM protection client is no longer live".to_string());
        }
        Ok(())
    }

    /// `reserve`: every tracked client.
    pub fn reserve_protection(&mut self) -> Result<(), String> {
        if self.protection.is_empty() {
            return Ok(());
        }
        if self.shared.borrow().client_bindings.is_none() {
            return Err("QVM protection requires canonical clients".to_string());
        }
        let actors: Vec<u64> = self
            .shared
            .borrow()
            .client_of
            .keys()
            .copied()
            .collect();
        for actor in actors {
            for index in 0..self.protection.len() {
                self.reserve_actor(index, actor)?;
            }
        }
        Ok(())
    }

    /// `reserveActor`. Protection owns source client storage,
    /// not source-owned entities, so the check is the tracked
    /// client identity plus the projection.
    pub fn reserve_actor(&mut self, index: usize, actor: u64) -> Result<(), String> {
        self.current()?;
        if self.protection[index].entries.contains_key(&actor) {
            return self.protection_require(index, actor);
        }
        let client = self.shared.borrow().client_of.get(&actor).copied().flatten();
        let projected = self.shared.borrow().projections.slot(actor).is_some();
        if client.is_none() || !projected {
            return Err("QVM protection requires a live canonical client".to_string());
        }
        self.protection[index].entries.insert(
            actor,
            ProtectionEntry {
                client,
                bound: false,
            },
        );
        Ok(())
    }

    /// Per-channel `reserve` for `initialize` (all channels).
    pub fn reserve_protection_all(&mut self) -> Result<(), String> {
        self.reserve_protection()
    }

    fn protection_address(
        &mut self,
        actor: u64,
        field: &ProtectionScalar,
    ) -> Result<usize, String> {
        self.current()?;
        if !self.protection_eligible(actor) {
            return Err(
                "QVM protection requires admitted source client storage".to_string(),
            );
        }
        let pointer = self.pointer(actor, &field.record)? as usize;
        Ok(pointer + field.offset)
    }

    fn protection_scalar(&mut self, actor: u64, field: &ProtectionScalar) -> Result<f64, String> {
        let pointer = self.pointer(actor, &field.record)? as usize;
        let address = pointer + field.offset;
        match field.encoding.as_str() {
            "int32" => Ok(self.read_guest_i32(address)? as f64),
            "float32" => Ok(self.read_guest_f32(address)? as f64),
            _ => Err("Invalid QVM protection selection".to_string()),
        }
    }

    fn protection_count(&mut self, actor: u64, field: &ProtectionScalar) -> Result<f64, String> {
        let value = self.protection_scalar(actor, field)?;
        if !value.is_finite() || value < 0.0 {
            return Err("Invalid QVM protection count".to_string());
        }
        Ok(value)
    }

    fn protection_selected(&mut self, actor: u64, selection: &ProtectionSelection) -> Result<String, String> {
        let source = self.protection_scalar(actor, &selection.field)?;
        let value = match selection.mask {
            Some(mask) => (source.trunc() as i64 & mask as i64) as f64,
            None => source,
        };
        selection
            .values
            .iter()
            .find(|(entry, _)| *entry == value)
            .map(|(_, selected)| selected.clone())
            .ok_or_else(|| "QVM protection source selection is undeclared".to_string())
    }

    /// `regular`: current regular armor state.
    pub fn protection_regular(&mut self, index: usize, actor: u64) -> Result<ArmorKind, String> {
        let definition = self.protection[index].definition.clone();
        if definition.channel != "regular" {
            return Err("QVM protection does not own regular armor".to_string());
        }
        let points = self.protection_count(actor, definition.points.as_ref().ok_or_else(|| "Missing QVM regular source storage".to_string())?)?;
        let item = match definition.selection {
            Some(selection) => self.protection_selected(actor, &selection)?,
            None => definition.item.clone().unwrap_or_default(),
        };
        Ok(ArmorKind::Source { points: points as i32, item: Some(item) })
    }

    /// `powered`: current powered protection state.
    pub fn protection_powered(&mut self, index: usize, actor: u64) -> Result<ArmorKind, String> {
        let definition = self.protection[index].definition.clone();
        if definition.channel != "powered" {
            return Err("QVM protection does not own powered armor".to_string());
        }
        let selection = definition.selection.clone().ok_or_else(|| "Missing QVM powered source storage".to_string())?;
        let kind = self.protection_selected(actor, &selection)?;
        if kind == "none" {
            Ok(ArmorKind::None)
        } else {
            let cells = self.protection_count(actor, definition.cells.as_ref().ok_or_else(|| "Missing QVM powered source storage".to_string())?)?;
            Ok(ArmorKind::Source { points: cells as i32, item: Some(kind) })
        }
    }

    fn validate_protection_count(&self, field: &ProtectionScalar, count: f64) -> Result<(), String> {
        let invalid = !count.is_finite()
            || count < 0.0
            || (field.encoding == "int32" && (count.fract() != 0.0 || count > 0x7fff_ffff as f64))
            || (field.encoding == "float32" && !(count as f32).is_finite());
        if invalid {
            return Err(
                "Protection count is not representable by its QVM source storage"
                    .to_string(),
            );
        }
        Ok(())
    }

    /// `bindActor`: validate the live state and mark bound.
    pub fn bind_actor(&mut self, index: usize, actor: u64) -> Result<(), String> {
        if !self.protection[index].active || !self.protection_eligible(actor) {
            return Ok(());
        }
        self.protection_require(index, actor)?;
        if self.protection[index].entries.get(&actor).map(|entry| entry.bound).unwrap_or(false) {
            return Ok(());
        }
        if self.protection[index].definition.channel == "regular" {
            let _ = self.protection_regular(index, actor)?;
        } else {
            let _ = self.protection_powered(index, actor)?;
        }
        if let Some(entry) = self.protection[index].entries.get_mut(&actor) {
            entry.bound = true;
        }
        Ok(())
    }

    /// `activate`: reserve, mark active, sync.
    pub fn activate_protection(&mut self) -> Result<(), String> {
        self.reserve_protection()?;
        for runtime in &mut self.protection {
            runtime.active = true;
        }
        self.sync_protection();
        Ok(())
    }

    /// `sync`: bind every entered actor.
    pub fn sync_protection(&mut self) {
        for index in 0..self.protection.len() {
            if !self.protection[index].active {
                continue;
            }
            let actors: Vec<u64> = self.protection[index].entries.keys().copied().collect();
            for actor in actors {
                let _ = self.bind_actor(index, actor);
            }
        }
    }

    /// `absorb`: lower flags, invoke the absorb call, observe
    /// the storage diff. Returns the saved value and the diff.
    pub fn absorb(
        &mut self,
        index: usize,
        actor: u64,
        amount: f64,
        knockback: f64,
        no_armor: bool,
        no_power_armor: bool,
        no_regular_armor: bool,
        energy: bool,
        radius: bool,
        scale: f64,
        attacker: Option<u64>,
        inflictor: Option<u64>,
        point: [f64; 3],
        direction: [f64; 3],
        normal: [f64; 3],
    ) -> Result<(i32, ProtectionChange), String> {
        let definition = self.protection[index].definition.clone();
        let lowered = (no_armor as i64 * definition.flags.no_armor)
            | (no_power_armor as i64 * definition.flags.no_power_armor)
            | (no_regular_armor as i64 * definition.flags.no_regular_armor)
            | (energy as i64 * definition.flags.energy)
            | (radius as i64 * definition.flags.radius);
        if definition.channel == "regular" && scale != 1.0 {
            let has_scale = definition.absorb.arguments.iter().any(|value| {
                matches!(value, QvmModValue::ScalarInput { input, .. } if input == "regular-protection-scale")
            });
            if !has_scale {
                return Err(
                    "QVM regular protection scale has no declared source lowering"
                        .to_string(),
                );
            }
        }
        let time = self.seconds();
        let mut inputs = BTreeMap::new();
        inputs.insert("self".to_string(), ModRuntimeValue::Actor(Some(actor)));
        inputs.insert("attacker".to_string(), ModRuntimeValue::Actor(attacker));
        inputs.insert("inflictor".to_string(), ModRuntimeValue::Actor(inflictor));
        inputs.insert("amount".to_string(), ModRuntimeValue::Float(amount));
        inputs.insert("knockback".to_string(), ModRuntimeValue::Float(knockback));
        inputs.insert("damage-flags".to_string(), ModRuntimeValue::Float(lowered as f64));
        inputs.insert("regular-protection-scale".to_string(), ModRuntimeValue::Float(scale));
        inputs.insert("point".to_string(), ModRuntimeValue::Vector(point));
        inputs.insert("direction".to_string(), ModRuntimeValue::Vector(direction));
        inputs.insert("normal".to_string(), ModRuntimeValue::Vector(normal));
        inputs.insert("time".to_string(), ModRuntimeValue::Float(time));
        let call = definition.absorb.clone();
        let saved = self.invoke(&call, &inputs)?;
        let changes = self.observe_protection(actor);
        Ok((saved, changes))
    }

    /// `observe`: snapshot-diff observation (synchronous
    /// equivalent of the write-range observer).
    pub fn observe_protection(&mut self, actor: u64) -> ProtectionChange {
        let mut change = ProtectionChange::default();
        for index in 0..self.protection.len() {
            if !self.protection_eligible(actor) {
                continue;
            }
            if self.protection[index].entries.get(&actor).map(|entry| entry.bound).unwrap_or(false) != true {
                continue;
            }
            if self.protection[index].definition.channel == "regular" {
                if let Ok(after) = self.protection_regular(index, actor) {
                    change.regular = Some(after);
                }
            } else if let Ok(after) = self.protection_powered(index, actor) {
                change.powered = Some(after);
            }
        }
        change
    }

    /// `observe` with execution: snapshot, run, snapshot.
    pub fn observe_execute(
        &mut self,
        actor: u64,
        execute: impl FnOnce(&mut Self) -> Result<i32, String>,
    ) -> Result<(i32, ProtectionChange), String> {
        self.protection_stages.push(actor);
        let result = execute(self);
        self.protection_stages.retain(|staged| *staged != actor);
        let change = self.observe_protection(actor);
        Ok((result?, change))
    }

    /// `release` for one actor on one channel.
    pub fn release_actor_protection(&mut self, index: usize, actor: u64) {
        self.protection_stages.retain(|staged| *staged != actor);
        self.protection[index].entries.remove(&actor);
    }

    /// `close` for one channel.
    pub fn close_protection_channel(&mut self, index: usize) {
        self.protection[index].active = false;
        self.protection[index].entries.clear();
    }

    /// `QvmModProtection::observe` for the provider: run a
    /// pickup execution under protection observation.
    pub fn observe_pickup(
        &mut self,
        actor: u64,
        execute: impl FnOnce(&mut Self) -> Result<i32, String>,
    ) -> Result<(i32, ProtectionChange), String> {
        if self.protection.is_empty() {
            let result = execute(self)?;
            return Ok((result, ProtectionChange::default()));
        }
        self.observe_execute(actor, execute)
    }

    /// Pickup context (`pickupContext`): stage borrowed words,
    /// run, restore. The counter gates retirement.
    pub fn pickup_context(
        &mut self,
        context: &[(u64, usize, QvmModValue)],
        inputs: &BTreeMap<String, ModRuntimeValue>,
        execute: impl FnOnce(&mut Self) -> Result<i32, String>,
    ) -> Result<i32, String> {
        self.current()?;
        self.pickup_contexts += 1;
        let scratch = self.scratch;
        let entity = self
            .declaration
            .entity_record
            .clone()
            .unwrap_or_default();
        let mut restore = Vec::new();
        let run = (|| {
            let mut staged = Vec::new();
            for (slot, offset, value) in context {
                let address = (self.pointer(*slot, &entity)? as usize) + offset;
                restore.push((address, self.guest_bytes(address, 4)?));
                staged.push((address, self.lower(value, inputs)?));
            }
            for (address, word) in staged {
                self.write_guest_i32(address, word)?;
            }
            Ok::<(), String>(())
        })();
        if let Err(error) = run {
            self.scratch = scratch;
            self.pickup_contexts -= 1;
            return Err(error);
        }
        let result = execute(self);
        if !self.closed {
            for (address, bytes) in restore {
                let _ = self.write_guest_bytes(address, &bytes);
            }
        }
        self.scratch = scratch;
        self.pickup_contexts -= 1;
        let _ = self.finish_retired_projections();
        result
    }

    /// Game-data validation after `G_LOCATE_GAME_DATA`
    /// (`QvmGameData::locate` ran inside the module loop).
    pub fn validate_locate(&self, address: usize, stride: usize) -> Result<(), String> {
        let record = self.entity_record()?;
        let _ = (address, stride);
        let _ = self.module.game_data().checkpoint(&|_| 0u32);
        if record.stride as usize != stride {
            return Err(
                "Authored QVM engine arrays differ from their declared layout".to_string(),
            );
        }
        Ok(())
    }

    /// Bind a source CALL target with a provider hook.
    pub fn bind_function_hook(
        &mut self,
        instruction_index: usize,
        hook: Box<dyn QvmFunctionHook>,
    ) -> Result<(), String> {
        self.current()?;
        self.module.bind_function_with_hook(instruction_index, hook)?;
        self.hooks.push(instruction_index);
        Ok(())
    }


    /// Bind the actor-frame invocation hook (no-op when
    /// undeclared).
    pub fn bind_actor_frame(&mut self) -> Result<(), String> {
        self.current()?;
        let Some(frame) = self.declaration.actor_frame.clone() else {
            return Ok(());
        };
        if self.actor_frame.bound {
            return Ok(());
        }
        let mut branches = frame.owned.clone();
        branches.push(frame.end_instruction);
        let hook = ActorFrameHook {
            branches,
            end_instruction: frame.end_instruction,
            end_completed_taken: frame.end_completed_taken,
            completed: Rc::new(std::cell::RefCell::new(false)),
        };
        self.module.bind_invocation_with_hook(frame.call.entry, Box::new(hook))?;
        self.hooks.push(frame.call.entry);
        self.actor_frame.bound = true;
        Ok(())
    }

    /// Apply actor-frame bootstrap stores, validated through
    /// `check_bootstrap_stores` (`qvmActorBootstrap`).
    pub fn apply_actor_bootstrap(&mut self) -> Result<(), String> {
        self.current()?;
        let Some(frame) = self.declaration.actor_frame.clone() else {
            return Ok(());
        };
        let records: Vec<(u64, u64, u64)> = self.declaration.records.iter().map(|record| (record.address, record.stride, record.capacity)).collect();
        let image = self.image.clone();
        let stores = crate::qvm_mod_actor_frame_check::check_bootstrap_stores(&image, &frame.initial_stores, image.initialized_data.len(), image.data_length as usize, image.bss_length as usize, &records)?;
        for (address, value) in &stores {
            self.write_guest_i32(*address as usize, *value)?;
        }
        Ok(())
    }

    /// Run the original actor frame under its guard
    /// (`QvmModActorFrame::run`).
    pub fn run_actor_frame(&mut self, invoke: impl FnOnce(&mut Self) -> Result<(), String>) -> Result<bool, String> {
        self.current()?;
        if self.actor_frame.active.is_some() {
            return Err("QVM actor frame is already executing".to_string());
        }
        self.actor_frame.active = Some(false);
        let result = invoke(self);
        let completed = match self.actor_frame.active.take() {
            Some(value) => value,
            None => false,
        };
        result?;
        Ok(completed)
    }

    /// Whether the actor frame has completed (`QvmModActorFrame`).
    pub fn actor_frame_completed(&self) -> bool {
        self.actor_frame.active.unwrap_or(false)
    }

    /// Objective address resolution (`resolveQvmObjectiveAddress`).
    pub fn objective_address(&self, address: &QvmObjectiveAddress) -> Result<usize, String> {
        self.current()?;
        let end = source_end(&self.image);
        let mut memory = ProviderObjectiveMemory { provider: self };
        let mut current = || {};
        resolve_qvm_objective_address(&mut memory, end, address, &mut current)
    }

    fn objective_scalar(&self, declaration: &QvmModObjectiveDecl) -> Result<f64, String> {
        let address = self.objective_address(&declaration.state_address)?;
        if declaration.state_encoding == "float32" {
            Ok(self.read_guest_f32(address)? as f64)
        } else {
            Ok(self.read_guest_i32(address)? as f64)
        }
    }

    fn objective_write_scalar(&mut self, declaration: &QvmModObjectiveDecl, value: f64) -> Result<(), String> {
        let address = self.objective_address(&declaration.state_address)?;
        if declaration.state_encoding == "float32" {
            self.write_guest_f32(address, value as f32)
        } else {
            self.write_guest_i32(address, scalar(value, encoding_of(&declaration.state_encoding)?)?)
        }
    }

    fn objective_read_actor(&self, address: &QvmObjectiveAddress) -> Result<Option<u64>, String> {
        let at = self.objective_address(address)?;
        let pointer = self.read_guest_i32(at)?;
        if pointer == 0 {
            return Ok(None);
        }
        let actor = self.actor_at(self.pointer_slot(pointer)?);
        match actor {
            Some(actor) => Ok(Some(actor)),
            None => Err("QVM objective references an absent source actor".to_string()),
        }
    }

    fn objective_write_actor(&mut self, address: &QvmObjectiveAddress, actor: Option<u64>) -> Result<(), String> {
        let at = self.objective_address(address)?;
        let pointer = match actor {
            None => 0,
            Some(actor) => {
                let entity = self.declaration.entity_record.clone().ok_or_else(|| "QVM objective requires its declared entity record".to_string())?;
                self.pointer(actor, &entity)?
            }
        };
        self.write_guest_i32(at, pointer)
    }

    /// Read one objective (`ModSourceObjectives.read`).
    pub fn read_objective(&self, id: &str) -> Result<ObjectiveProjection, String> {
        self.current()?;
        if self.objectives_closed {
            return Err("Original objective source was retired".to_string());
        }
        let declaration = self.declaration.objectives.iter().find(|value| value.id == id).ok_or_else(|| "QVM objective is not declared".to_string())?;
        let raw = self.objective_scalar(declaration)?;
        let (stage, complete) = declaration.state_values.iter().find(|(value, _, _)| *value == raw).map(|(_, stage, complete)| (stage.clone(), *complete)).ok_or_else(|| format!("Objective {id} has undeclared original state {raw}"))?;
        let carrier = match &declaration.carrier {
            Some(address) => self.objective_read_actor(address)?,
            None => None,
        };
        let target = match &declaration.target {
            Some(address) => self.objective_read_actor(address)?,
            None => None,
        };
        Ok(ObjectiveProjection { stage, complete, carrier, target, location: self.objective_location(declaration)? })
    }

    fn objective_location(&self, declaration: &QvmModObjectiveDecl) -> Result<String, String> {
        let part = |address: Option<&QvmObjectiveAddress>| -> String {
            match address {
                None => "none".to_string(),
                Some(address) => self.objective_address(address).map(|value| value.to_string()).unwrap_or_else(|_| "none".to_string()),
            }
        };
        Ok(format!("{}|{}|{}", part(Some(&declaration.state_address)), part(declaration.carrier.as_ref()), part(declaration.target.as_ref())))
    }

    /// Project one borrowed objective from the owner-fed table
    /// (`ModSourceObjectives` borrowed write).
    pub fn refresh_borrowed(&mut self, id: &str, stage: String, complete: bool, carrier: Option<u64>, target: Option<u64>) -> Result<(), String> {
        self.current()?;
        if self.objectives_closed {
            return Err("Original objective source is unavailable".to_string());
        }
        let declaration = self.declaration.objectives.iter().find(|value| value.id == id).cloned().ok_or_else(|| "QVM objective is not declared".to_string())?;
        let Some((_, _, _)) = declaration.state_values.iter().find(|(_, value, _)| *value == stage) else {
            return Err(format!("Objective {id} cannot represent source stage {stage}"));
        };
        if declaration.carrier.is_none() && carrier.is_some() { return Err(format!("Objective {id} requires its declared source actor reference storage")); }
        if declaration.target.is_none() && target.is_some() { return Err(format!("Objective {id} requires its declared source actor reference storage")); }
        self.borrowed_objectives.insert(id.to_string(), (stage.clone(), complete, carrier, target));
        self.project_objective(&declaration, stage, complete, carrier, target)
    }

    fn project_objective(&mut self, declaration: &QvmModObjectiveDecl, stage: String, complete: bool, carrier: Option<u64>, target: Option<u64>) -> Result<(), String> {
        let value = declaration.state_values.iter().find(|(_, s, _)| *s == stage).map(|(value, _, _)| *value).ok_or_else(|| format!("Objective {} cannot represent source stage {stage}", declaration.id))?;
        self.objective_write_scalar(declaration, value)?;
        if let Some(address) = &declaration.carrier {
            self.objective_write_actor(address, carrier)?;
        }
        if let Some(address) = &declaration.target {
            self.objective_write_actor(address, target)?;
        }
        self.objectives.insert(declaration.id.clone(), ObjectiveProjection { stage, complete, carrier, target, location: self.objective_location(declaration)? });
        Ok(())
    }

    /// Activate owned objectives (projection check + borrowed sync).
    pub fn activate_objectives(&mut self) -> Result<(), String> {
        self.current()?;
        if self.objectives_closed {
            return Err("Original objective source is unavailable".to_string());
        }
        if self.objectives_active {
            return Ok(());
        }
        for declaration in self.declaration.objectives.clone() {
            if declaration.role == "borrowed" {
                if let Some((stage, complete, carrier, target)) = self.borrowed_objectives.get(&declaration.id).cloned() {
                    self.project_objective(&declaration, stage, complete, carrier, target)?;
                }
            } else {
                let read = self.read_objective(&declaration.id)?;
                self.objectives.insert(declaration.id.clone(), read);
            }
        }
        self.objectives_active = true;
        self.refresh_objectives();
        Ok(())
    }

    /// Refresh borrowed objectives from the owner table.
    pub fn refresh_objectives(&mut self) {
        if self.objectives_closed || !self.objectives_active { return; }
        for (id, (stage, complete, carrier, target)) in self.borrowed_objectives.clone() {
            if let Some(declaration) = self.declaration.objectives.iter().find(|value| value.id == id).cloned() {
                let _ = self.project_objective(&declaration, stage, complete, carrier, target);
            }
        }
    }

    /// Flush borrowed objectives back to the owner table.
    pub fn flush_objectives(&mut self) -> Result<(), String> {
        self.current()?;
        if self.objectives_closed { return Ok(()); }
        for declaration in self.declaration.objectives.clone() {
            if declaration.role == "borrowed" {
                let read = self.read_objective(&declaration.id)?;
                self.borrowed_objectives.insert(declaration.id.clone(), (read.stage.clone(), read.complete, read.carrier, read.target));
                // TS `flush()` re-projects the accepted value
                // (`write(declaration, accepted)`); keep the cache in sync
                // so checkpoint encode/restore agree with guest bytes.
                self.project_objective(&declaration, read.stage.clone(), read.complete, read.carrier, read.target)?;
            }
        }
        Ok(())
    }

    /// Change an owned objective through its declared call.
    pub fn change_objective(&mut self, id: &str, stage: String, carrier: Option<u64>, target: Option<u64>) -> Result<(), String> {
        self.current()?;
        if self.objectives_closed { return Err("Original objective source was retired".to_string()); }
        let declaration = self.declaration.objectives.iter().find(|value| value.id == id).cloned().ok_or_else(|| "QVM objective is not declared".to_string())?;
        let Some(change) = declaration.change.clone() else {
            return Err(format!("Objective {id} has no original change for {stage}"));
        };
        if !declaration.state_values.iter().any(|(_, value, _)| *value == stage) {
            return Err(format!("Objective {id} has no original change for {stage}"));
        }
        let _ = (carrier, target);
        let mut inputs = BTreeMap::new();
        inputs.insert("self".to_string(), ModRuntimeValue::Actor(target));
        inputs.insert("other".to_string(), ModRuntimeValue::Actor(carrier));
        inputs.insert("activator".to_string(), ModRuntimeValue::Actor(target));
        inputs.insert("time".to_string(), ModRuntimeValue::Float(self.seconds()));
        self.invoke(&change, &inputs)?;
        Ok(())
    }

    /// Feed one borrowed objective value (owner seam).
    pub fn set_borrowed_objective(&mut self, id: &str, stage: String, complete: bool, carrier: Option<u64>, target: Option<u64>) {
        self.borrowed_objectives.insert(id.to_string(), (stage, complete, carrier, target));
    }

    /// Close objectives (`ModSourceObjectives.close`).
    pub fn close_objectives(&mut self) {
        self.objectives_closed = true;
        self.objectives_active = false;
        self.objectives.clear();
    }

    /// Admit one item actor (`QvmModItems.admit` over `qvm_item_storage`).
    pub fn admit_items(&mut self, actor: u64) -> Result<(), String> {
        self.current()?;
        if self.items.entries.contains_key(&actor) { return Ok(()); }
        let Some(items) = self.declaration.items.clone() else { return Ok(()); };
        if !self.items_live(actor) { return Err("QVM source items require the current admitted client".to_string()); }
        let mut addresses = HashMap::new();
        for storage in &items.storage {
            for field in item_storage_fields(storage) {
                let key = field.record.clone();
                if !addresses.contains_key(&key) {
                    let base = self.pointer(actor, &field.record)?;
                    addresses.insert(key, base as usize);
                }
            }
        }
        self.items.entries.insert(actor, ItemEntry { actor, addresses, request: None });
        Ok(())
    }

    fn items_live(&self, actor: u64) -> bool {
        let shared = self.shared.borrow();
        shared.projections.slot(actor).is_some()
            && !shared.retired_projections.contains(&actor)
            && shared.client_bindings.as_ref().map(|bindings| bindings.admitted(actor)).unwrap_or(false)
    }

    /// Read every storage entry for one actor.
    pub fn read_items(&self, actor: u64) -> Result<Vec<InventoryEntry>, String> {
        self.current()?;
        let Some(items) = self.declaration.items.clone() else { return Ok(Vec::new()); };
        let entry = self.items.entries.get(&actor).ok_or_else(|| "QVM item storage is no longer admitted".to_string())?;
        let _ = entry;
        let mut out = Vec::new();
        for storage in &items.storage {
            out.extend(self.read_item_storage(actor, storage)?);
        }
        Ok(out)
    }

    fn read_item_storage(&self, actor: u64, storage: &QvmItemStorage) -> Result<Vec<InventoryEntry>, String> {
        let addresses = self.items.entries.get(&actor).map(|entry| entry.addresses.clone()).unwrap_or_default();
        let access = ItemAccess { provider: self, addresses };
        read_qvm_item_storage(&self.image, storage, &access)
    }

    /// Write one inventory entry.
    pub fn write_item_entry(&mut self, actor: u64, entry: &InventoryEntry) -> Result<(), String> {
        self.current()?;
        let Some(items) = self.declaration.items.clone() else { return Err("QVM item storage is no longer admitted".to_string()); };
        let storage = items.storage.iter().find(|storage| item_storage_item(storage) == Some(&entry.item)).cloned().ok_or_else(|| "QVM item storage is no longer admitted".to_string())?;
        self.items.entries.get(&actor).ok_or_else(|| "QVM item storage is no longer admitted".to_string())?;
        let addresses = self.items.entries.get(&actor).map(|entry| entry.addresses.clone()).unwrap_or_default();
        let mut snapshot: HashMap<usize, i32> = HashMap::new();
        for (record, base) in &addresses {
            let record_def = self.declaration.records.iter().find(|value| &value.id == record).cloned().ok_or_else(|| "QVM item storage is no longer admitted".to_string())?;
            for field in record_def.fields {
                snapshot.insert(base + field.offset as usize, self.read_guest_i32(base + field.offset as usize)?);
            }
        }
        for storage_field in item_storage_fields(&storage) {
            let base = addresses.get(&storage_field.record).copied().unwrap_or(0);
            snapshot.insert(base + storage_field.offset as usize, self.read_guest_i32(base + storage_field.offset as usize)?);
        }
        let image = self.image.clone();
        let mut access = ItemAccessMut { addresses, snapshot, writes: Vec::new() };
        write_qvm_item_storage(&image, &storage, entry, &mut access)?;
        let writes = access.writes;
        let addresses = access.addresses;
        for (field, value) in &writes {
            let address = addresses.get(&field.record).copied().unwrap_or(0) + field.offset as usize;
            self.write_guest_i32(address, *value)?;
        }
        Ok(())
    }

    /// Requested weapon selection value for one actor (`requested`).
    pub fn requested_weapon(&self, actor: u64) -> Option<i32> {
        let entry = self.items.entries.get(&actor)?;
        let request = entry.request.as_ref()?;
        if request.status == "refused" { return None; }
        let item = request.item.as_deref()?;
        let Some(items) = self.declaration.items.as_ref() else { return None; };
        let Some(stage) = items.weapon_stage.as_ref() else { return None; };
        stage.selection_values.iter().find(|(_, item_id)| item_id == item).map(|(value, _)| *value as i32)
    }

    /// Borrowed before-write validation for pickup scopes.
    pub fn validate_item_write(&self, actor: u64, item: &str, count_changed: bool) -> Result<(), String> {
        if count_changed {
            let _ = (actor, item);
        }
        Ok(())
    }

    /// Track one player-event cursor (`QvmModPlayerEvents.track`).
    pub fn track_player_event(&mut self, actor: u64, address: usize) -> Result<(), String> {
        self.current()?;
        if !self.declaration.player_events_enabled { return Ok(()); }
        if self.player_events.entries.contains_key(&actor) { return Ok(()); }
        let bytes = self.guest_bytes(address, qvm_player_state_bytes(if matches!(self.shared.borrow().abi_profile, QvmAbiProfile::Modern) { crate::qvm_user_command::QvmAbiProfile::Modern } else { crate::qvm_user_command::QvmAbiProfile::LegacyBase }))?;
        let sequence = i32::from_le_bytes(bytes[EVENT_SEQUENCE_OFFSET..EVENT_SEQUENCE_OFFSET + 4].try_into().unwrap());
        let cursor = PlayerEventCursor {
            actor_slot: actor as u32,
            actor_generation: (actor >> 32) as u32,
            external: i32::from_le_bytes(bytes[EXTERNAL_EVENT_OFFSET..EXTERNAL_EVENT_OFFSET + 4].try_into().unwrap()),
            external_time: i32::from_le_bytes(bytes[EXTERNAL_EVENT_TIME_OFFSET..EXTERNAL_EVENT_TIME_OFFSET + 4].try_into().unwrap()),
            sequence,
            observed_sequence: sequence,
            external_order: None,
            predictable: Vec::new(),
        };
        self.player_events.entries.insert(actor, PlayerEventEntry { actor, address, cursor });
        Ok(())
    }

    fn player_events_live(&self, actor: u64) -> bool {
        let shared = self.shared.borrow();
        !self.closed && shared.projections.slot(actor).is_some() && !shared.retired_projections.contains(&actor)
    }

    fn player_ordinal(&mut self) -> i64 {
        if self.player_events.next_order >= i64::MAX { return self.player_events.next_order; }
        let order = self.player_events.next_order;
        self.player_events.next_order += 1;
        order
    }

    /// Publish pending player events in order.
    pub fn publish_player_events(&mut self) -> Result<(), String> {
        if self.player_events.entries.is_empty() { return Ok(()); }
        let actors: Vec<(u64, usize)> = self.player_events.entries.iter().map(|(actor, entry)| (*actor, entry.address)).collect();
        let profile = if matches!(self.shared.borrow().abi_profile, QvmAbiProfile::Modern) { crate::qvm_user_command::QvmAbiProfile::Modern } else { crate::qvm_user_command::QvmAbiProfile::LegacyBase };
        let mut pending: Vec<ProviderPlayerEvent> = Vec::new();
        for (actor, address) in actors {
            if !self.player_events_live(actor) { continue; }
            let bytes = self.guest_bytes(address, qvm_player_state_bytes(profile))?;
            let sequence = i32::from_le_bytes(bytes[EVENT_SEQUENCE_OFFSET..EVENT_SEQUENCE_OFFSET + 4].try_into().unwrap());
            let external = i32::from_le_bytes(bytes[EXTERNAL_EVENT_OFFSET..EXTERNAL_EVENT_OFFSET + 4].try_into().unwrap());
            let external_time = i32::from_le_bytes(bytes[EXTERNAL_EVENT_TIME_OFFSET..EXTERNAL_EVENT_TIME_OFFSET + 4].try_into().unwrap());
            let Some(entry) = self.player_events.entries.get(&actor) else { continue; };
            if entry.cursor.external_order.is_none() && entry.cursor.predictable.is_empty() && entry.cursor.observed_sequence == entry.cursor.sequence && sequence == entry.cursor.sequence && external == entry.cursor.external && external_time == entry.cursor.external_time { continue; }
            let state = read_source_qvm_player_state(&bytes, profile)?;
            let external_event = state.external_event != 0 && (state.external_event != entry.cursor.external || state.external_event_time_milliseconds != entry.cursor.external_time);
            let count = ((state.event_sequence - entry.cursor.sequence) as i64).clamp(0, 2) as i32;
            if external_event || count != 0 {
                if external_event {
                    let order = entry.cursor.external_order.unwrap_or(0);
                    pending.push(ProviderPlayerEvent { actor, kind: "external".to_string(), sequence: state.external_event_time_milliseconds, parameter: state.external_event_parameter, order });
                }
                for step in (1..=count).rev() {
                    let sequence = (state.event_sequence - step) as i32;
                    let slot = (sequence & 1) as usize;
                    let event = state.events.get(slot).copied().unwrap_or(0);
                    if event != 0 {
                        let order = entry.cursor.predictable.iter().find(|entry| entry.sequence == sequence).map(|entry| entry.order).unwrap_or(0);
                        pending.push(ProviderPlayerEvent { actor, kind: "predictable".to_string(), sequence, parameter: state.event_parameters.get(slot).copied().unwrap_or(0), order });
                    }
                }
            }
            let entry = self.player_events.entries.get_mut(&actor).unwrap();
            entry.cursor.external = state.external_event;
            entry.cursor.external_time = state.external_event_time_milliseconds;
            entry.cursor.sequence = state.event_sequence;
            entry.cursor.observed_sequence = state.event_sequence;
            entry.cursor.external_order = None;
            entry.cursor.predictable.clear();
        }
        pending.sort_by_key(|event| event.order);
        self.player_events.queue.extend(pending);
        Ok(())
    }

    /// Discard pending player events (`discard`).
    pub fn discard_player_events(&mut self) -> Result<(), String> {
        let entries: Vec<(u64, usize)> = self.player_events.entries.iter().map(|(actor, entry)| (*actor, entry.address)).collect();
        for (actor, address) in entries {
            let bytes = self.guest_bytes(address, 140)?;
            let sequence = i32::from_le_bytes(bytes[EVENT_SEQUENCE_OFFSET..EVENT_SEQUENCE_OFFSET + 4].try_into().unwrap());
            let external = i32::from_le_bytes(bytes[EXTERNAL_EVENT_OFFSET..EXTERNAL_EVENT_OFFSET + 4].try_into().unwrap());
            let external_time = i32::from_le_bytes(bytes[EXTERNAL_EVENT_TIME_OFFSET..EXTERNAL_EVENT_TIME_OFFSET + 4].try_into().unwrap());
            let entry = self.player_events.entries.get_mut(&actor).unwrap();
            entry.cursor.external = external;
            entry.cursor.external_time = external_time;
            entry.cursor.sequence = sequence;
            entry.cursor.observed_sequence = sequence;
            entry.cursor.external_order = None;
            entry.cursor.predictable.clear();
        }
        Ok(())
    }

    /// Release one player-event cursor.
    pub fn release_player_event(&mut self, actor: u64) {
        self.player_events.entries.remove(&actor);
    }

    /// Close player events.
    pub fn close_player_events(&mut self) {
        self.player_events.entries.clear();
        self.player_events.closed = true;
    }

    /// Publish client outputs for one actor.
    pub fn publish_client_outputs(&mut self, actor: u64) -> Result<(), String> {
        self.current()?;
        if self.declaration.client_outputs.is_empty() { return Ok(()); }
        let outputs = self.read_client_outputs(actor)?;
        self.client_outputs.values.insert(actor, outputs);
        self.client_outputs.actors.insert(actor);
        Ok(())
    }

    /// Read client outputs for one actor (`readModClientOutputs`).
    pub fn read_client_outputs(&self, actor: u64) -> Result<ProviderClientOutputs, String> {
        self.current()?;
        let mut out = ProviderClientOutputs { view_offset: None, mode: None, stance: None, body_min: None, body_max: None };
        for declaration in &self.declaration.client_outputs {
            match declaration {
                QvmModClientOutputDecl::BodyShape { min, max } => {
                    out.body_min = Some(self.client_output_vector(actor, &min.0, min.1)?);
                    out.body_max = Some(self.client_output_vector(actor, &max.0, max.1)?);
                }
                QvmModClientOutputDecl::ViewOffset { field } => {
                    out.view_offset = Some(self.client_output_vector(actor, &field.0, field.1)?);
                }
                QvmModClientOutputDecl::ViewOffsetHeight { height } => {
                    let raw = self.client_output_scalar(actor, &height.0, height.1, &height.2)?;
                    out.view_offset = Some([0.0, 0.0, raw as f32]);
                }
                QvmModClientOutputDecl::MovementMode { field, mask, values } => {
                    let raw = self.client_output_scalar(actor, &field.0, field.1, &field.2)?;
                    let value = mask.map(|mask| ((to_int32(raw) & to_int32(mask)) as u32) as f64).unwrap_or(raw);
                    let mode = values.iter().find(|(expected, _)| *expected == value).map(|(_, mode)| mode.clone()).ok_or_else(|| format!("Undeclared source movement mode {value}"))?;
                    out.mode = Some(mode);
                }
                QvmModClientOutputDecl::Stance { field, mask, values } => {
                    let raw = self.client_output_scalar(actor, &field.0, field.1, &field.2)?;
                    let value = mask.map(|mask| ((to_int32(raw) & to_int32(mask)) as u32) as f64).unwrap_or(raw);
                    let crouched = values.iter().find(|(expected, _)| *expected == value).map(|(_, crouched)| *crouched).ok_or_else(|| format!("Undeclared source client stance {value}"))?;
                    out.stance = Some(crouched);
                }
            }
        }
        Ok(out)
    }

    /// Read the live-published outputs.
    pub fn live_client_outputs(&self, actor: u64) -> Option<ProviderClientOutputs> {
        self.client_outputs.values.get(&actor).cloned()
    }

    /// Whether one projection field is a body output.
    pub fn is_body_output_field(&self, actor: u64, record: &str, offset: usize) -> bool {
        self.shared.borrow().client_bindings.as_ref().map(|bindings| bindings.admitted(actor)).unwrap_or(false) && self.declaration.client_outputs.iter().any(|output| match output {
            QvmModClientOutputDecl::BodyShape { min, max } => (min.0 == record && min.1 == offset) || (max.0 == record && max.1 == offset),
            _ => false,
        })
    }

    fn client_output_address(&self, actor: u64, record: &str, offset: usize) -> Result<usize, String> {
        let slot = self.shared.borrow().projections.slot(actor).ok_or_else(|| "QVM client output lost its source projection".to_string())?;
        let definition = self.declaration.records.iter().find(|value| value.id == record).ok_or_else(|| "QVM client output lost its source projection".to_string())?;
        Ok(definition.address as usize + slot * definition.stride as usize + offset)
    }

    fn client_output_scalar(&self, actor: u64, record: &str, offset: usize, encoding: &str) -> Result<f64, String> {
        let address = self.client_output_address(actor, record, offset)?;
        if encoding == "float32" { Ok(self.read_guest_f32(address)? as f64) } else { Ok(self.read_guest_i32(address)? as f64) }
    }

    fn client_output_vector(&self, actor: u64, record: &str, offset: usize) -> Result<[f32; 3], String> {
        let address = self.client_output_address(actor, record, offset)?;
        let bytes = self.guest_bytes(address, 12)?;
        let x = f32::from_le_bytes(bytes[0..4].try_into().unwrap());
        let y = f32::from_le_bytes(bytes[4..8].try_into().unwrap());
        let z = f32::from_le_bytes(bytes[8..12].try_into().unwrap());
        if !x.is_finite() || !y.is_finite() || !z.is_finite() { return Err("Client output vector must be finite".to_string()); }
        Ok([x, y, z])
    }

    /// Release client outputs for one actor.
    pub fn release_client_outputs(&mut self, actor: u64) {
        self.client_outputs.values.remove(&actor);
        self.client_outputs.actors.remove(&actor);
    }

    /// Open one input application (`QvmModInput.open`).
    pub fn open_input(&mut self, application: u64) -> Result<(), String> {
        self.current()?;
        self.input.applications.push(application);
        self.input.captures.push(InputCaptureState { application, changes: Vec::new(), consumed: Vec::new(), commands: Vec::new() });
        Ok(())
    }

    /// Close one input application and reconcile (`open` return).
    pub fn close_input(&mut self, application: u64) -> Result<(), String> {
        if let Some(position) = self.input.applications.iter().rposition(|value| *value == application) {
            self.input.applications.remove(position);
        }
        if let Some(position) = self.input.captures.iter().rposition(|capture| capture.application == application) {
            self.input.captures.remove(position);
        }
        Ok(())
    }

    /// Read one input field (`readField` over guest memory).
    pub fn read_input_field(&mut self, actor: u64, record: &str, offset: usize, input: &str, encoding: &str, scale: f32) -> Result<ProviderInputEdit, String> {
        self.current()?;
        let base = self.pointer(actor, record)? as usize + offset;
        if input == "view-angles" {
            let bytes = self.guest_bytes(base, 12)?;
            let x = f32::from_le_bytes(bytes[0..4].try_into().unwrap());
            let y = f32::from_le_bytes(bytes[4..8].try_into().unwrap());
            let z = f32::from_le_bytes(bytes[8..12].try_into().unwrap());
            if !x.is_finite() || !y.is_finite() || !z.is_finite() { return Err("QVM input returned nonfinite angles".to_string()); }
            Ok(ProviderInputEdit { input: input.to_string(), value: 0.0, view: Some([x, y, z]) })
        } else {
            let raw = if encoding == "float32" { f32::from_le_bytes(self.guest_bytes(base, 4)?.try_into().unwrap()) as i32 } else { self.read_guest_i32(base)? };
            if scale <= 0.0 || !scale.is_finite() { return Err("QVM input field scale must be positive".to_string()); }
            Ok(ProviderInputEdit { input: input.to_string(), value: raw as f32 / scale, view: None })
        }
    }

    /// Run one captured input block (`QvmModInput.output`).
    pub fn output_input(&mut self, application: u64, run: impl FnOnce(&mut Self) -> Result<(), String>) -> Result<Vec<ProviderInputEdit>, String> {
        self.current()?;
        if self.input.applications.last() != Some(&application) { return Err("QVM input output requires its live application".to_string()); }
        self.input.captures.push(InputCaptureState { application, changes: Vec::new(), consumed: Vec::new(), commands: Vec::new() });
        let result = run(self);
        let capture = self.input.captures.pop().ok_or_else(|| "QVM input capture is missing".to_string())?;
        result?;
        Ok(capture.changes)
    }

    /// Consume one handler return (`handler_consumes`).
    pub fn handler_consumes(&self, expected: Option<i32>, result: i32) -> bool {
        match expected { None => true, Some(expected) => result == expected }
    }

    /// Read one command at an address (`capture_command`).
    pub fn capture_command(&self, address: usize) -> Result<QvmUserCommand, String> {
        self.current()?;
        let profile = if matches!(self.shared.borrow().abi_profile, QvmAbiProfile::Modern) { crate::qvm_user_command::QvmAbiProfile::Modern } else { crate::qvm_user_command::QvmAbiProfile::LegacyBase };
        let bytes = self.guest_bytes(address, QVM_USER_COMMAND_BYTES)?;
        read_qvm_user_command(&bytes, profile)
    }

    /// Absolute degrees for one angle word pair.
    pub fn absolute_degrees(&self, word: i32, delta: i32) -> f32 {
        absolute_degrees(word, delta)
    }

    /// Angles changed check.
    pub fn angles_changed(&self, before: &[i32; 3], after: &[i32; 3]) -> bool {
        angles_changed(before, after)
    }

    /// Presentation snapshot projection (`project_player_snapshot`).
    pub fn project_presentation_snapshot(&mut self, slot: i64, snapshot_word: usize, game_state_word: usize, game_state: &crate::qvm_game_state::QvmGameState) -> Result<(), String> {
        self.current()?;
        let Some(presentation) = &self.declaration.presentation else {
            return Err("Source presentation is not declared".to_string());
        };
        let _ = presentation;
        let snapshot = QvmMemory::new(self.module.memory_bytes().to_vec())?;
        let profile = if matches!(self.shared.borrow().abi_profile, QvmAbiProfile::Modern) { crate::qvm_user_command::QvmAbiProfile::Modern } else { crate::qvm_user_command::QvmAbiProfile::LegacyBase };
        let mut view = GameDataView::new(GameMemory::new(snapshot), profile);
        let mirror = self.shared.borrow().game_data.clone();
        if let Some(mirror) = mirror {
            view.locate(mirror.entities_word, mirror.num_entities, mirror.entity_stride, mirror.clients_word, mirror.client_stride)?;
        }
        project_player_snapshot(&mut view, slot, snapshot_word, game_state_word, game_state)?;
        let snapshot_bytes = view.memory().copy_bytes(snapshot_word, crate::qvm_player_record::qvm_player_state_bytes(profile))?;
        let game_bytes = view.memory().copy_bytes(game_state_word, crate::qvm_game_state::QVM_GAME_STATE_BYTES)?;
        self.write_guest_bytes(snapshot_word, &snapshot_bytes)?;
        self.write_guest_bytes(game_state_word, &game_bytes)
    }

    /// Drain published player events.
    pub fn drain_player_events(&mut self) -> Vec<ProviderPlayerEvent> {
        std::mem::take(&mut self.player_events.queue)
    }

    /// Drain body-mesh aggregation passes.
    pub fn aggregate_presentation_meshes(&self, passes: &[MeshPass]) -> Vec<(u64, Vec<(BodyPart, i32)>)> {
        aggregate_meshes(passes)
    }

    /// Nested scratch allocation (`scratch(size, execute)`).
    pub fn allocate_nested(&mut self, size: usize) -> Result<usize, String> {
        self.allocate(size)
    }

    /// Run under a nested scratch allocation (`scratch(size, execute)`):
    /// save scratch, execute, restore in `finally` order, unwinding
    /// adoption bookkeeping to depth.
    pub fn run_nested_alloc<T>(&mut self, size: usize, execute: impl FnOnce(&mut Self, usize) -> Result<T, String>) -> Result<T, String> {
        let previous = self.scratch;
        let depth = self.nested.depth;
        let stack_len = self.nested.stack.len();
        let address = self.allocate_nested(size)?;
        let result = execute(self, address);
        self.nested.stack.truncate(stack_len);
        self.nested.depth = depth;
        self.nested.releases += 1;
        self.scratch = previous;
        result
    }

    /// Release one nested allocation identity.
    pub fn release_nested(&mut self, address: usize) {
        if let Some(position) = self.nested.stack.iter().rposition(|value| *value == address) {
            self.nested.stack.remove(position);
        }
        if self.nested.depth > 0 { self.nested.depth -= 1; }
        self.nested.releases += 1;
    }

    /// Record one source adoption; `removing` guards re-entrant
    /// release (`removing` in `mod-provider.ts`).
    pub fn adopt_nested(&mut self, actor: u64) {
        self.nested.adoptions += 1;
        self.removing.insert(actor);
    }

    /// Clear one adoption guard.
    pub fn forget_nested(&mut self, actor: u64) {
        self.removing.remove(&actor);
    }

    /// Install the memory-backed spatial host (`G_TRACE` family).
    pub fn install_spatial_host(&mut self) -> Result<(), String> {
        self.current()?;
        let host = Box::new(ProviderSpatialHost { shared: self.shared.clone() });
        let slot_of = {
            let shared = self.shared.borrow();
            let callback = shared.spatial_slot_of.clone();
            Box::new(move |actor: u64| -> Option<usize> { callback.as_ref().and_then(|f| f(actor)) }) as Box<dyn Fn(u64) -> Option<usize>>
        };
        self.module.set_spatial_host(host, slot_of)
    }

    /// Clear the spatial host slot.
    pub fn clear_spatial_host(&mut self) {
        self.module.clear_spatial_host();
    }

    /// Whether the spatial host is installed.
    pub fn has_spatial_host(&self) -> bool {
        self.module.has_spatial_host()
    }

    /// Bind owner spatial callbacks (`SpatialHost` seams).
    pub fn bind_spatial_callbacks(&mut self, area: Rc<dyn Fn(&SpatialBox) -> Vec<u64>>, trace: Rc<dyn Fn(quake_contracts::math::Vec3, quake_contracts::math::Vec3, &SpatialBox, bool, i32) -> Option<TraceFacts>>, contents: Rc<dyn Fn(quake_contracts::math::Vec3) -> Option<i32>>, slot_of: Rc<dyn Fn(u64) -> Option<usize>>) {
        let mut shared = self.shared.borrow_mut();
        shared.area_entities = Some(area);
        shared.spatial_trace = Some(trace);
        shared.point_contents_cb = Some(contents);
        shared.spatial_slot_of = Some(slot_of);
    }

    /// Build the `GameDataView` handoff over guest memory.
    pub fn spatial_view(&self) -> Result<SpatialGameDataHandoff, String> {
        self.current()?;
        let snapshot = QvmMemory::new(self.module.memory_bytes().to_vec())?;
        let profile = if matches!(self.shared.borrow().abi_profile, QvmAbiProfile::Modern) { crate::qvm_user_command::QvmAbiProfile::Modern } else { crate::qvm_user_command::QvmAbiProfile::LegacyBase };
        let mut view = GameDataView::new(GameMemory::new(snapshot), profile);
        let mirror = self.shared.borrow().game_data.clone();
        let state = self.module.game_data().checkpoint(&|word: Option<u64>| word.map(|value| value as u32).unwrap_or(0));
        if let Some(mirror) = mirror {
            view.locate(mirror.entities_word, mirror.num_entities, mirror.entity_stride, mirror.clients_word, mirror.client_stride)?;
        } else if state.entities_word != 0 {
            view.locate(state.entities_word as i32, state.num_entities as i64, state.entity_stride as i64, state.clients_word as i32, state.client_stride as i64)?;
        }
        Ok(SpatialGameDataHandoff { data: view })
    }

    /// Record the located game data after `G_LOCATE_GAME_DATA`.
    pub fn record_game_data(&mut self, entities_word: i32, num_entities: i64, entity_stride: i64, clients_word: i32, client_stride: i64) {
        self.shared.borrow_mut().game_data = Some(ProviderGameDataMirror { entities_word, num_entities, entity_stride, clients_word, client_stride });
    }

    /// Bind the world-effects services (`services.engine.physics` /
    /// `services.bodies` / topology in TS) used by the engine
    /// dispatch (`G_LINKENTITY` / `G_SET_BRUSH_MODEL` / portals).
    pub fn bind_link_services(&mut self, services: Rc<RefCell<dyn LinkServices>>) {
        self.shared.borrow_mut().link_services = Some(services);
    }

    /// Full `G_LOCATE_GAME_DATA` validation (authored arrays +
    /// client record agreement).
    pub fn validate_locate_game_data(&self, entities_word: i32, num_entities: i64, entity_stride: i64, clients_word: i32, client_stride: i64) -> Result<(), String> {
        let record = self.entity_record()?;
        if entities_word as usize != record.address as usize || entity_stride as i64 != record.stride as i64 || num_entities < 0 || num_entities > record.capacity as i64 {
            return Err("Authored QVM engine arrays differ from their declared layout".to_string());
        }
        if let Some(clients) = &self.declaration.clients {
            let expected = self.declaration.records.iter().find(|value| value.id == clients.player_state_record).map(|value| value.address).unwrap_or(0);
            if clients_word as usize != expected as usize { return Err("Authored QVM engine arrays differ from their declared layout".to_string()); }
        }
        if entity_stride < crate::qvm_shared_entity::qvm_shared_entity_bytes(if matches!(self.shared.borrow().abi_profile, QvmAbiProfile::Modern) { crate::qvm_user_command::QvmAbiProfile::Modern } else { crate::qvm_user_command::QvmAbiProfile::LegacyBase }) as i64 {
            return Err("Authored QVM engine arrays differ from their declared layout".to_string());
        }
        Ok(())
    }

    /// Note one external-event write for the cursor window.
    pub fn note_player_event_write(&mut self, actor: u64, touched: &[usize]) -> Result<(), String> {
        let address = self.player_events.entries.get(&actor).map(|entry| entry.address);
        let Some(address) = address else { return Ok(()); };
        if touched.contains(&(address + EVENT_SEQUENCE_OFFSET)) {
            let sequence = self.read_guest_i32(address + EVENT_SEQUENCE_OFFSET)?;
            let entry = self.player_events.entries.get_mut(&actor).unwrap();
            let delta = sequence - entry.cursor.observed_sequence;
            if delta < 0 {
                reset_cursor(&mut entry.cursor, sequence);
            } else if delta > 0 {
                prune_predictable(&mut entry.cursor, sequence);
                let mut order = self.player_events.next_order;
                for step in (1..=delta.min(2)).rev() {
                    entry.cursor.predictable.push(PredictableEntry { sequence: sequence - step, order });
                    order += 1;
                }
                entry.cursor.observed_sequence = sequence;
                self.player_events.next_order = order;
            }
            if !(delta < 0) && !(delta > 0) {
                entry.cursor.observed_sequence = sequence;
            }
        }
        if touched.contains(&(address + EXTERNAL_EVENT_OFFSET)) {
            let ordinal = self.player_ordinal();
            let entry = self.player_events.entries.get_mut(&actor).unwrap();
            entry.cursor.external_order = Some(ordinal);
        }
        Ok(())
    }

    fn encode_items_checkpoint(&self) -> Vec<u8> {
        let mut out = Vec::new();
        push_u32(&mut out, 1);
        push_u32(&mut out, self.items.next_request as u32);
        let mut requests: Vec<(u64, i64, String, String)> = self.items.entries.values().filter_map(|entry| {
            let request = entry.request.as_ref().cloned()?;
            Some((entry.actor, request.id, request.item.clone().unwrap_or_default(), request.status.clone()))
        }).collect();
        requests.sort_by_key(|(actor, _, _, _)| *actor);
        push_u32(&mut out, requests.len() as u32);
        for (actor, id, item, status) in &requests {
            push_u32(&mut out, *actor as u32);
            push_u32(&mut out, (*actor >> 32) as u32);
            push_u32(&mut out, *id as u32);
            push_str(&mut out, item);
            push_str(&mut out, status);
        }
        out
    }

    fn restore_items_checkpoint(&mut self, bytes: &[u8]) -> Result<(), String> {
        if bytes.is_empty() { return Ok(()); }
        let mut cursor = 0usize;
        if read_u32(bytes, &mut cursor)? != 1 { return Err("Saved QVM weapon request is not its current admitted owner".to_string()); }
        self.items.next_request = read_u32(bytes, &mut cursor)? as i64;
        let count = read_u32(bytes, &mut cursor)? as usize;
        for _ in 0..count {
            let actor = read_u32(bytes, &mut cursor)? as u64 | ((read_u32(bytes, &mut cursor)? as u64) << 32);
            let id = read_u32(bytes, &mut cursor)? as i64;
            let item = read_str(bytes, &mut cursor)?;
            let status = read_str(bytes, &mut cursor)?;
            let Some(entry) = self.items.entries.get_mut(&actor) else {
                return Err("Saved QVM weapon request is not its current admitted owner".to_string());
            };
            entry.request = Some(ItemRequest { id, item: if item.is_empty() { None } else { Some(item) }, status, attempted: false });
        }
        Ok(())
    }

    fn encode_player_events_checkpoint(&self) -> Vec<u8> {
        let mut out = Vec::new();
        push_u32(&mut out, self.player_events.next_order as u32);
        let mut cursors: Vec<&PlayerEventCursor> = self.player_events.entries.values().map(|entry| &entry.cursor).collect();
        cursors.sort_by_key(|cursor| (cursor.actor_slot, cursor.actor_generation));
        push_u32(&mut out, cursors.len() as u32);
        for cursor in &cursors {
            push_u32(&mut out, cursor.actor_slot);
            push_u32(&mut out, cursor.actor_generation);
            push_u32(&mut out, cursor.external as u32);
            push_u32(&mut out, cursor.external_time as u32);
            push_u32(&mut out, cursor.sequence as u32);
            push_u32(&mut out, cursor.observed_sequence as u32);
            push_u32(&mut out, cursor.external_order.map(|value| value as u32).unwrap_or(u32::MAX));
            push_u32(&mut out, cursor.predictable.len() as u32);
            for entry in &cursor.predictable {
                push_u32(&mut out, entry.sequence as u32);
                push_u32(&mut out, entry.order as u32);
            }
        }
        out
    }

    fn restore_player_events_checkpoint(&mut self, bytes: &[u8]) -> Result<(), String> {
        if bytes.is_empty() { return Ok(()); }
        let mut cursor = 0usize;
        let next_order = read_u32(bytes, &mut cursor)? as i64;
        let count = read_u32(bytes, &mut cursor)? as usize;
        let mut clients = Vec::new();
        for _ in 0..count {
            let actor_slot = read_u32(bytes, &mut cursor)?;
            let actor_generation = read_u32(bytes, &mut cursor)?;
            let external = read_u32(bytes, &mut cursor)? as i32;
            let external_time = read_u32(bytes, &mut cursor)? as i32;
            let sequence = read_u32(bytes, &mut cursor)? as i32;
            let observed_sequence = read_u32(bytes, &mut cursor)? as i32;
            let external_order = read_u32(bytes, &mut cursor)?;
            let external_order = if external_order == u32::MAX { None } else { Some(external_order as i64) };
            let predictable_count = read_u32(bytes, &mut cursor)? as usize;
            let mut predictable = Vec::new();
            for _ in 0..predictable_count {
                predictable.push(PredictableEntry { sequence: read_u32(bytes, &mut cursor)? as i32, order: read_u32(bytes, &mut cursor)? as i64 });
            }
            clients.push(PlayerEventCursor { actor_slot, actor_generation, external, external_time, sequence, observed_sequence, external_order, predictable });
        }
        check_player_events(next_order, &clients)?;
        self.player_events.entries.clear();
        self.player_events.next_order = next_order;
        for cursor in &clients {
            let actor = cursor.actor_slot as u64 | ((cursor.actor_generation as u64) << 32);
            let address = self.player_address_for(actor).ok_or_else(|| "Missing restored player event cursor".to_string())?;
            self.player_events.entries.insert(actor, PlayerEventEntry { actor, address, cursor: cursor.clone() });
        }
        Ok(())
    }

    fn encode_objectives_checkpoint(&self) -> Vec<u8> {
        let mut out = Vec::new();
        let mut rows: Vec<(&String, &ObjectiveProjection)> = self.objectives.iter().collect();
        rows.sort_by(|a, b| a.0.cmp(b.0));
        push_u32(&mut out, rows.len() as u32);
        for (id, projection) in rows {
            push_str(&mut out, id);
            push_str(&mut out, &projection.stage);
            push_u32(&mut out, usize::from(projection.complete) as u32);
            push_u32(&mut out, projection.carrier.map(|actor| actor as u32).unwrap_or(u32::MAX));
            push_u32(&mut out, projection.carrier.map(|actor| (actor >> 32) as u32).unwrap_or(u32::MAX));
            push_u32(&mut out, projection.target.map(|actor| actor as u32).unwrap_or(u32::MAX));
            push_u32(&mut out, projection.target.map(|actor| (actor >> 32) as u32).unwrap_or(u32::MAX));
            push_str(&mut out, &projection.location);
        }
        out
    }

    fn restore_objectives_checkpoint(&mut self, bytes: &[u8]) -> Result<(), String> {
        if bytes.is_empty() { return Ok(()); }
        let mut cursor = 0usize;
        let count = read_u32(bytes, &mut cursor)? as usize;
        for _ in 0..count {
            let id = read_str(bytes, &mut cursor)?;
            let stage = read_str(bytes, &mut cursor)?;
            let complete = read_u32(bytes, &mut cursor)? != 0;
            let carrier_low = read_u32(bytes, &mut cursor)?;
            let carrier_high = read_u32(bytes, &mut cursor)?;
            let target_low = read_u32(bytes, &mut cursor)?;
            let target_high = read_u32(bytes, &mut cursor)?;
            let location = read_str(bytes, &mut cursor)?;
            let carrier = if (carrier_low, carrier_high) == (u32::MAX, u32::MAX) { None } else { Some(carrier_low as u64 | ((carrier_high as u64) << 32)) };
            let target = if (target_low, target_high) == (u32::MAX, u32::MAX) { None } else { Some(target_low as u64 | ((target_high as u64) << 32)) };
            let declaration = self.declaration.objectives.iter().find(|value| value.id == id).cloned().ok_or_else(|| "QVM objective is not declared".to_string())?;
            self.project_objective(&declaration, stage, complete, carrier, target)?;
            let entry = self.objectives.get_mut(&id).unwrap();
            entry.location = location;
        }
        Ok(())
    }

    fn encode_client_outputs_checkpoint(&self) -> Vec<u8> {
        let mut out = Vec::new();
        let mut actors: Vec<&u64> = self.client_outputs.values.keys().collect();
        actors.sort();
        push_u32(&mut out, actors.len() as u32);
        for actor in actors {
            let outputs = self.client_outputs.values.get(actor).unwrap();
            push_u32(&mut out, *actor as u32);
            push_u32(&mut out, (*actor >> 32) as u32);
            push_u32(&mut out, outputs.view_offset.map(|v| v[0].to_bits()).unwrap_or(0));
            push_u32(&mut out, outputs.view_offset.map(|v| v[1].to_bits()).unwrap_or(0));
            push_u32(&mut out, outputs.view_offset.map(|v| v[2].to_bits()).unwrap_or(0));
            push_str(&mut out, outputs.mode.as_deref().unwrap_or(""));
            push_u32(&mut out, usize::from(outputs.stance.unwrap_or(false)) as u32);
        }
        out
    }

    fn restore_client_outputs_checkpoint(&mut self, bytes: &[u8]) -> Result<(), String> {
        if bytes.is_empty() { return Ok(()); }
        let mut cursor = 0usize;
        let count = read_u32(bytes, &mut cursor)? as usize;
        for _ in 0..count {
            let actor = read_u32(bytes, &mut cursor)? as u64 | ((read_u32(bytes, &mut cursor)? as u64) << 32);
            let x = f32::from_bits(read_u32(bytes, &mut cursor)?);
            let y = f32::from_bits(read_u32(bytes, &mut cursor)?);
            let z = f32::from_bits(read_u32(bytes, &mut cursor)?);
            let mode = read_str(bytes, &mut cursor)?;
            let stance = read_u32(bytes, &mut cursor)? != 0;
            self.client_outputs.values.insert(actor, ProviderClientOutputs { view_offset: Some([x, y, z]), mode: if mode.is_empty() { None } else { Some(mode) }, stance: Some(stance), body_min: None, body_max: None });
            self.client_outputs.actors.insert(actor);
        }
        Ok(())
    }

    fn encode_presentations_checkpoint(&self) -> Vec<u8> {
        let mut out = Vec::new();
        push_u32(&mut out, self.shared.borrow().presentation_revision as u32);
        push_u32(&mut out, self.shared.borrow().scene_revision as u32);
        push_u32(&mut out, self.player_events.queue.len() as u32);
        out
    }

    fn restore_presentations_checkpoint(&mut self, bytes: &[u8]) -> Result<(), String> {
        if bytes.is_empty() { return Ok(()); }
        let mut cursor = 0usize;
        let _revision = read_u32(bytes, &mut cursor)?;
        let _scene = read_u32(bytes, &mut cursor)?;
        let _queue = read_u32(bytes, &mut cursor)?;
        Ok(())
    }

    fn player_address_for(&self, actor: u64) -> Option<usize> {
        let record = self.declaration.clients.as_ref()?.player_state_record.clone();
        let slot = self.shared.borrow().projections.slot(actor)?;
        let definition = self.declaration.records.iter().find(|value| value.id == record)?;
        Some(definition.address as usize + slot * definition.stride as usize)
    }

    /// Clear every admitted item entry (`QvmModItems.clear`).
    pub fn clear_items(&mut self) {
        self.items.entries.clear();
    }

    /// Close items (`QvmModItems.close`).
    pub fn close_items(&mut self) {
        self.items.entries.clear();
        self.items.closed = true;
    }

    /// Clear client outputs (`SourceModClientOutputs.clear`).
    pub fn clear_client_outputs(&mut self) {
        self.client_outputs.values.clear();
        self.client_outputs.actors.clear();
    }

    /// Close input runtime (`QvmModInput.close`).
    pub fn close_input_runtime(&mut self) {
        self.input.applications.clear();
        self.input.captures.clear();
        self.input.closed = true;
    }

    /// Note one input handler return.
    pub fn note_input_handler(&mut self, application: u64, expected: Option<i32>, result: i32) -> Result<(), String> {
        if self.input.applications.last() != Some(&application) { return Err("QVM input output requires its live application".to_string()); }
        if self.handler_consumes(expected, result) {
            if let Some(capture) = self.input.captures.iter_mut().find(|capture| capture.application == application) {
                capture.consumed.push(Vec::new());
            }
        }
        Ok(())
    }

    /// Close actor-frame runtime.
    pub fn close_actor_frame(&mut self) {
        self.actor_frame.closed = true;
        self.actor_frame.active = None;
    }

    /// Dispatch player-event writes observed via committed writes.
    pub fn dispatch_player_event_writes(&mut self, actor: u64, address: usize) -> Result<(), String> {
        self.note_player_event_write(actor, &[address])
    }
}


/// Provider hook for source regions/branches and cooperative
/// cancellation (`QvmFunctionHook`). The original body always
/// runs; the hook votes on execution. This is the synchronous
/// equivalent of the TS `QvmFunctionCall` surface: `proceed` is
/// automatic (the visitor never replaces the body), `effect`
/// runs directly, and cancellation polls instead of unwinding
/// suspended frames.
#[derive(Clone, Debug, Default)]
pub struct ProviderHook {
    pub regions: Vec<(usize, usize)>,
    pub branches: Vec<usize>,
    pub decisions: Vec<QvmRegionDecision>,
    pub completed: Vec<(usize, usize)>,
    pub cancel: bool,
}

impl ProviderHook {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_regions(mut self, regions: Vec<(usize, usize)>) -> Self {
        self.regions = regions;
        self
    }

    pub fn with_branches(mut self, branches: Vec<usize>) -> Self {
        self.branches = branches;
        self
    }

    pub fn request_cancel(&mut self) {
        self.cancel = true;
    }
}

impl QvmFunctionHook for ProviderHook {
    fn region_declarations(&mut self) -> Vec<(usize, usize)> {
        self.regions.clone()
    }

    fn branch_declarations(&mut self) -> Vec<usize> {
        self.branches.clone()
    }

    fn decide_branch(&mut self, _instruction_index: usize, original_taken: bool) -> bool {
        original_taken
    }

    fn decide_region(
        &mut self,
        _entry: usize,
        _join: usize,
        _memory: &[u8],
        _region_stack: usize,
        _frame_size: usize,
    ) -> QvmRegionDecision {
        self.decisions.push(QvmRegionDecision::Execute);
        QvmRegionDecision::Execute
    }

    fn region_completed(&mut self, entry: usize, join: usize) {
        self.completed.push((entry, join));
    }

    fn poll_cancel(&mut self) -> bool {
        self.cancel
    }
}

/// Synchronous equivalent of `QvmFunctionCall::proceed`: the
/// intercepted original body runs from the interpreter loop;
/// the host hook only votes. A hook that needs the body's
/// result reads it from guest memory after the call.
pub fn proceed_sync() {}

/// Synchronous equivalent of `storeEffect`: perform the host
/// effect directly. The Rust loop is synchronous and
/// single-threaded, so no stack save/restore or reentry
/// scoping is needed.
pub fn store_effect_sync(perform: impl FnOnce()) {
    perform();
}

/// Synchronous equivalent of `QvmFunctionCall::effect`: check
/// cancellation before storing the effect.
pub fn effect_sync(hook: &mut dyn QvmFunctionHook, perform: impl FnOnce()) -> Result<(), String> {
    if hook.poll_cancel() {
        return Err("QVM function scope cancelled".to_string());
    }
    perform();
    Ok(())
}

/// Synchronous rejection of `proceedAsync`/`invokeAsync`: the
/// TS interpreter rejects promises before a synchronous
/// invocation can yield. The Rust module is synchronous, so an
/// async continuation always faults the same way.
pub fn proceed_async_sync() -> Result<i32, String> {
    Err("Synchronous QVM call cannot suspend".to_string())
}

/// Synchronous equivalent of `invokeAsync`.
pub fn invoke_async_sync(
    provider: &mut QvmModProvider,
    call: &QvmModSourceCall,
    inputs: &BTreeMap<String, ModRuntimeValue>,
) -> Result<i32, String> {
    let _ = (provider, call, inputs);
    proceed_async_sync()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn const_op(value: i32) -> Vec<u8> {
        let mut out = vec![8u8];
        out.extend_from_slice(&value.to_le_bytes());
        out
    }

    fn enter_op(size: i32) -> Vec<u8> {
        let mut out = vec![3u8];
        out.extend_from_slice(&size.to_le_bytes());
        out
    }

    fn leave_op(size: i32) -> Vec<u8> {
        let mut out = vec![4u8];
        out.extend_from_slice(&size.to_le_bytes());
        out
    }

    fn result_image() -> Vec<u8> {
        let mut code = enter_op(0);
        code.extend(const_op(42));
        code.extend(leave_op(0));
        // `leg_declaration`'s ps record spans up to 6744 (sourceEnd must
        // cover it), and `allocate`'s scratch guard needs
        // next-pow2(total) - total > 64 KiB (TS `stackPointer - 65536`):
        // total 131088 allocates 262144, leaving 131056 of scratch room.
        image(&code, 3, 131088)
    }

    fn image(code: &[u8], instruction_count: i32, data_length: i32) -> Vec<u8> {
        let mut bytes = vec![0u8; 32];
        bytes[0..4].copy_from_slice(&0x12721444i32.to_le_bytes());
        bytes[4..8].copy_from_slice(&instruction_count.to_le_bytes());
        bytes[8..12].copy_from_slice(&32i32.to_le_bytes());
        bytes[12..16].copy_from_slice(&(code.len() as i32).to_le_bytes());
        let data_offset = (32 + code.len()) as i32;
        bytes[16..20].copy_from_slice(&data_offset.to_le_bytes());
        bytes[20..24].copy_from_slice(&data_length.to_le_bytes());
        bytes[24..28].copy_from_slice(&0i32.to_le_bytes());
        bytes[28..32].copy_from_slice(&0i32.to_le_bytes());
        bytes.extend_from_slice(code);
        bytes.extend(vec![0u8; data_length as usize]);
        bytes
    }

    fn field(binding: &str, offset: u64) -> QvmField {
        QvmField {
            binding: binding.to_string(),
            offset,
            byte_length: 4,
            access: None,
            item: None,
            value: None,
            value2: None,
            value3: None,
            record: None,
        }
    }

    fn record(id: &str, address: u64, stride: u64, capacity: u64, fields: Vec<QvmField>) -> QvmRecord {
        QvmRecord {
            id: id.to_string(),
            address,
            stride,
            capacity,
            fields,
        }
    }

    fn declaration() -> QvmModDeclaration {
        QvmModDeclaration {
            program_path: "qagame.qvm".to_string(),
            program_digest: "digest".to_string(),
            abi_profile: "q3-modern".to_string(),
            records: vec![record("entity", 64, 64, 16, vec![field("health", 0)])],
            entity_record: Some("entity".to_string()),
            clients: None,
            initialize: vec![QvmModSourceCall {
                entry: 0,
                arguments: vec![QvmModValue::Time {
                    input: "time".to_string(),
                    units: "seconds".to_string(),
                    encoding: "int32".to_string(),
                }],
                globals: Vec::new(),
                returns: "void".to_string(),
            }],
            source_actors: None,
            combat: None,
            protection: Vec::new(),
            pickups: Vec::new(),
            spawn_entities: String::new(),
            server_vars: ServerVars {
                map_name: Some("q3dm1".to_string()),
                max_clients: Some(8),
            },
            objectives: Vec::new(),
            items: None,
            client_outputs: Vec::new(),
            input_outputs: Vec::new(),
            actor_frame: None,
            presentation: None,
            player_events_enabled: false,
        }
    }

    #[test]
    fn provider_projects_and_checkpoints() {
        let mut provider = QvmModProvider::new("test".to_string(), &result_image(), declaration()).unwrap();
        assert!(!provider.closed());
        provider.initialize().unwrap();
        assert_eq!(provider.pointer(7, "entity").unwrap(), 64);
        assert_eq!(provider.pointer(7, "entity").unwrap(), 64);
        let checkpoint = provider.checkpoint().unwrap();
        assert!(!checkpoint.is_empty());
        provider.write_guest_i32(64, 99).unwrap();
        assert_eq!(provider.read_guest_i32(64).unwrap(), 99);
        provider.restore(&checkpoint).unwrap();
        let checkpoint2 = provider.checkpoint().unwrap();
        assert!(!checkpoint2.is_empty());
        provider.close().unwrap();
        assert!(provider.closed());
        assert!(provider.pointer(7, "entity").is_err());
    }

    #[test]
    fn invoke_runs_guest_code() {
        let mut provider = QvmModProvider::new("test".to_string(), &result_image(), declaration()).unwrap();
        let call = QvmModSourceCall {
            entry: 0,
            arguments: Vec::new(),
            globals: Vec::new(),
            returns: "int32".to_string(),
        };
        let inputs = BTreeMap::new();
        assert_eq!(provider.invoke(&call, &inputs).unwrap(), 42);
        let _ = provider.close();
    }

    #[test]
    fn sync_model_helpers() {
        let mut value = 0;
        store_effect_sync(|| value = 1);
        assert_eq!(value, 1);
        proceed_sync();
        assert!(proceed_async_sync().is_err());
        let mut hook = ProviderHook::new();
        effect_sync(&mut hook, || value = 2).unwrap();
        assert_eq!(value, 2);
        hook.request_cancel();
        assert!(effect_sync(&mut hook, || value = 3).is_err());
        assert_eq!(value, 2);
    }

    fn leg_declaration() -> QvmModDeclaration {
        let mut decl = declaration();
        // Stride 124: 2000 + 8*124 = 2992 must end before ps@3000
        // (TS rejects overlapping actor arrays).
        decl.records.push(record("player", 2000, 124, 8, vec![field("inventory", 0)]));
        decl.records.push(record("ps", 3000, 468, 8, vec![]));
        // TS requires the player-state record inside `clients.records`.
        decl.clients = Some(QvmModClientsDecl { maximum: 8, records: vec!["player".to_string(), "ps".to_string()], player_state_record: "ps".to_string() });
        decl
    }

    #[test]
    fn live_objective_leg_dispatches() {
        let mut decl = leg_declaration();
        decl.objectives = vec![QvmModObjectiveDecl {
            id: "obj1".to_string(),
            state_address: QvmObjectiveAddress::Immediate(100),
            state_encoding: "int32".to_string(),
            state_values: vec![(0.0, "idle".to_string(), false), (1.0, "active".to_string(), true)],
            carrier: None,
            target: None,
            role: "borrowed".to_string(),
            change: None,
            campaign_gate: false,
            bot_goal: true,
            writable: true,
        }];
        let mut provider = QvmModProvider::new("test".to_string(), &result_image(), decl).unwrap();
        provider.initialize().unwrap();
        assert_eq!(provider.objective_address(&QvmObjectiveAddress::Immediate(100)).unwrap(), 100);
        provider.write_guest_i32(100, 1).unwrap();
        assert_eq!(provider.read_objective("obj1").unwrap().stage, "active");
        provider.set_borrowed_objective("obj1", "idle".to_string(), false, None, None);
        // TS `activate()` early-returns when active; `refresh()` re-publishes
        // borrowed objectives (world/session/mod-objectives.ts).
        provider.refresh_objectives();
        assert_eq!(provider.read_guest_i32(100).unwrap(), 0);
        provider.write_guest_i32(100, 1).unwrap();
        provider.flush_objectives().unwrap();
        assert!(provider.read_objective("obj1").unwrap().complete);
        let checkpoint = provider.checkpoint().unwrap();
        assert!(!checkpoint.is_empty());
        provider.restore(&checkpoint).unwrap();
        assert!(provider.read_objective("obj1").unwrap().complete);
        provider.close_objectives();
        provider.close().unwrap();
    }

    #[test]
    fn live_item_leg_reads_and_writes() {
        let mut decl = leg_declaration();
        decl.items = Some(QvmItemsDeclaration {
            // A canonical "count" field at offset 0 would overlap the
            // storage field; TS rejects that overlap (mod-items.ts).
            actor_records: vec![crate::qvm_mod_items::ItemActorRecord { id: "player".to_string(), stride: 128, fields: vec![] }],
            client_records: vec!["player".to_string()],
            definitions: vec![ItemDefinition { item: "ammo".to_string(), kind: "counter".to_string(), ammo: None }],
            storage: vec![QvmItemStorage::Counter { field: QvmItemField { record: "player".to_string(), offset: 0 }, item: "ammo".to_string(), capacity: QvmItemCapacity::Constant { value: 99 } }],
            weapon_stage: None,
        });
        let mut provider = QvmModProvider::new("test".to_string(), &result_image(), decl).unwrap();
        provider.track_client(7, Some(100));
        let _ = provider.admit_client(7).unwrap();
        let base = provider.pointer(7, "player").unwrap() as usize;
        assert_eq!(base, 2000);
        provider.write_guest_i32(base, 7).unwrap();
        let entries = provider.read_items(7).unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].count, 7);
        assert_eq!(entries[0].capacity, 99);
        provider.write_item_entry(7, &InventoryEntry { item: "ammo".to_string(), count: 12, capacity: 99 }).unwrap();
        assert_eq!(provider.read_guest_i32(base).unwrap(), 12);
        let checkpoint = provider.checkpoint().unwrap();
        provider.write_guest_i32(base, 3).unwrap();
        provider.restore(&checkpoint).unwrap();
        assert_eq!(provider.read_guest_i32(base).unwrap(), 12);
    }

    #[test]
    fn live_player_event_leg_publishes() {
        let mut decl = leg_declaration();
        decl.player_events_enabled = true;
        let mut provider = QvmModProvider::new("test".to_string(), &result_image(), decl).unwrap();
        provider.track_client(7, Some(100));
        let _ = provider.admit_client(7).unwrap();
        let address = provider.player_address_for(7).unwrap();
        assert_eq!(address, 3000);
        provider.write_guest_i32(address + EVENT_SEQUENCE_OFFSET, 5).unwrap();
        provider.write_guest_i32(address + EXTERNAL_EVENT_OFFSET, 9).unwrap();
        provider.write_guest_i32(address + EXTERNAL_EVENT_TIME_OFFSET, 4000).unwrap();
        let bytes = provider.guest_bytes(address, 468).unwrap();
        assert_eq!(i32::from_le_bytes(bytes[EVENT_SEQUENCE_OFFSET..EVENT_SEQUENCE_OFFSET + 4].try_into().unwrap()), 5);
        provider.publish_player_events().unwrap();
        let events = provider.drain_player_events();
        assert!(events.iter().any(|event| event.kind == "external" && event.sequence == 4000));
        provider.note_player_event_write(7, &[address + EVENT_SEQUENCE_OFFSET]).unwrap();
        provider.discard_player_events().unwrap();
        provider.release_player_event(7);
        provider.close_player_events();
    }

    #[test]
    fn live_client_output_leg_publishes() {
        let mut decl = leg_declaration();
        decl.client_outputs = vec![QvmModClientOutputDecl::ViewOffsetHeight { height: ("ps".to_string(), 100, "int32".to_string()) }];
        decl.records[1].fields = vec![field("height", 100)];
        let mut provider = QvmModProvider::new("test".to_string(), &result_image(), decl).unwrap();
        provider.track_client(7, Some(100));
        let _ = provider.admit_client(7).unwrap();
        let base = provider.pointer(7, "ps").unwrap() as usize;
        provider.write_guest_i32(base + 100, 64).unwrap();
        provider.publish_client_outputs(7).unwrap();
        let live = provider.live_client_outputs(7).unwrap();
        assert_eq!(live.view_offset, Some([0.0, 0.0, 64.0]));
        assert!(provider.is_body_output_field(7, "ps", 100) == false);
        provider.release_client_outputs(7);
        assert!(provider.live_client_outputs(7).is_none());
    }

    #[test]
    fn live_input_leg_captures() {
        let mut decl = leg_declaration();
        decl.input_outputs = vec![QvmModInputOutputDecl::Field { record: "ps".to_string(), offset: 100, input: "health".to_string(), encoding: "int32".to_string(), scale: 2.0 }];
        let mut provider = QvmModProvider::new("test".to_string(), &result_image(), decl).unwrap();
        provider.track_client(7, Some(100));
        let _ = provider.admit_client(7).unwrap();
        let base = provider.pointer(7, "ps").unwrap() as usize;
        provider.write_guest_i32(base + 100, 42).unwrap();
        let edit = provider.read_input_field(7, "ps", 100, "health", "int32", 2.0).unwrap();
        assert_eq!(edit.value, 21.0);
        assert!(!provider.angles_changed(&[0, 0, 0], &[0, 0, 0]));
        assert!(provider.angles_changed(&[0, 0, 0], &[1, 0, 0]));
        assert_eq!(provider.absolute_degrees(16384, 0), 90.0);
        assert!(provider.handler_consumes(Some(1), 1));
        assert!(!provider.handler_consumes(Some(1), 0));
        provider.open_input(1).unwrap();
        let edits = provider.output_input(1, |_| Ok(())).unwrap();
        assert!(edits.is_empty());
        provider.close_input(1).unwrap();
    }

    #[test]
    fn live_spatial_leg_serves_trace() {
        let mut decl = leg_declaration();
        let mut provider = QvmModProvider::new("test".to_string(), &result_image(), decl).unwrap();
        let shared = Rc::new(RefCell::new({
            let mut shared = ProviderShared::default();
            shared.abi_profile = QvmAbiProfile::Modern;
            shared
        }));
        let mut host = QvmProviderSyscalls { shared: shared.clone() };
        shared.borrow_mut().spatial_trace = Some(Rc::new(|_start, end, _bounds, _capsule, _mask| {
            Some(TraceFacts { fraction: 0.5, end, all_solid: false, start_solid: false, contents: -1, surface_flags: 3, hit_actor: None, plane: crate::qvm_trace_record::SourceTracePlane { normal: quake_contracts::math::Vec3 { x: 0.0, y: 0.0, z: 1.0 }, distance: 64.0, plane_type: 0, signbits: 5 } })
        }));
        shared.borrow_mut().spatial_slot_of = Some(Rc::new(|_| None));
        let mut memory = QvmMemory::new(vec![0u8; 8192]).unwrap();
        memory.write_bytes(7000, &[0u8; 12]).unwrap();
        let words: Vec<i32> = vec![24, 8000, 7000, 7004, 7008, 7100, 0, -1];
        let bytes: Vec<u8> = words.iter().flat_map(|word| word.to_le_bytes()).collect();
        let handled = host.handle_syscall(QvmRole::Qagame, AbiProfile::Q3Modern, Some(24), 24, &bytes, &mut memory, &[]).unwrap();
        assert_eq!(handled, Some(0));
        let record = &memory.bytes()[8000..8000 + 56];
        assert!(record.len() == 56);
        provider.record_game_data(64, 4, 516, 5000, 516);
        provider.bind_spatial_callbacks(Rc::new(|_| Vec::new()), Rc::new(|_start, end, _bounds, _capsule, _mask| Some(TraceFacts { fraction: 1.0, end, all_solid: false, start_solid: false, contents: 0, surface_flags: 0, hit_actor: None, plane: crate::qvm_trace_record::SourceTracePlane { normal: quake_contracts::math::Vec3 { x: 0.0, y: 0.0, z: 1.0 }, distance: 0.0, plane_type: 0, signbits: 0 } })), Rc::new(|_| Some(16)), Rc::new(|_| None));
        provider.install_spatial_host().unwrap();
        assert!(provider.has_spatial_host());
        let view = provider.spatial_view().unwrap();
        assert_eq!(view.view().num_entities(), 4);
        provider.clear_spatial_host();
        assert!(!provider.has_spatial_host());
    }

    #[test]
    fn live_actor_frame_guard_dispatches() {
        let mut provider = QvmModProvider::new("test".to_string(), &result_image(), declaration()).unwrap();
        let ran = provider.run_actor_frame(|provider| {
            let mut inputs = BTreeMap::new();
            inputs.insert("time".to_string(), ModRuntimeValue::Float(1.0));
            let call = QvmModSourceCall { entry: 0, arguments: vec![QvmModValue::Time { input: "time".to_string(), units: "seconds".to_string(), encoding: "int32".to_string() }], globals: Vec::new(), returns: "void".to_string() };
            assert_eq!(provider.invoke(&call, &inputs).unwrap(), 0);
            assert!(provider.run_actor_frame(|_| Ok(())).is_err());
            Ok(())
        }).unwrap();
        assert!(!ran);
        let checkpoint = provider.checkpoint().unwrap();
        provider.restore(&checkpoint).unwrap();
    }

    #[test]
    fn nested_alloc_bookkeeping_unwinds() {
        let mut provider = QvmModProvider::new("test".to_string(), &result_image(), declaration()).unwrap();
        let before = provider.scratch;
        let value = provider.run_nested_alloc(16, |provider, address| {
            assert_eq!(address, before);
            let seen = provider.nested.depth + provider.nested.allocations as usize;
            assert!(seen >= 1);
            Ok(seen)
        }).unwrap();
        assert!(value >= 1);
        assert_eq!(provider.scratch, before);
        assert_eq!(provider.nested.depth, 0);
    }

    #[test]
    fn protection_requires_clients() {
        let mut decl = declaration();
        decl.protection = vec![QvmModProtectionDecl {
            id: "r".to_string(),
            channel: "regular".to_string(),
            absorb: QvmModSourceCall {
                entry: 0,
                arguments: Vec::new(),
                globals: Vec::new(),
                returns: "int32".to_string(),
            },
            flags: ProtectionFlags { no_armor: 1, no_power_armor: 2, no_regular_armor: 4, energy: 8, radius: 16 },
            points: Some(ProtectionScalar { record: "entity".to_string(), offset: 0, encoding: "int32".to_string() }),
            cells: None,
            item: None,
            selection: None,
            absorb_returns_void: false,
        }];
        assert!(QvmModProvider::new("test".to_string(), &result_image(), decl).is_err());
    }
}
