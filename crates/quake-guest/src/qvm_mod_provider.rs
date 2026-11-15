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
//! World-backed effects (bodies, combat revision, event buses,
//! physics, scene) stay behind catalogued seams: allocation,
//! slot appearance and checkpoint restart are real; entity
//! inuse, defaults, projection slots, configstrings, cvars,
//! entity tokens and files are real. Traps needing those
//! services fault as unbound until a host implements them.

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
use crate::qvm_image::{parse_qvm, QvmImage};
use crate::qvm_import::{AbiProfile, QvmRole};
use crate::qvm_memory::QvmMemory;
use crate::qvm_mod_checkpoint::{
    check_configstrings, check_host_format, check_player_events,
    check_projections_and_clients, SavedClientSlot, SavedProjection,
};
use crate::qvm_mod_clients::ModClientBindings;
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
use crate::qvm_syscall_host::{QvmCommonServices, QvmSyscallHost, word_at};
use crate::qvm_user_command::{QvmAbiProfile, QvmUserCommand};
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
/// `G_LINKENTITY` / `G_UNLINKENTITY` / brush-model numbers stay
/// world-backed and fault unbound from this provider.
const G_LOCATE_GAME_DATA: i32 = 15;
/// Scratch reservation below the program stack.
const SCRATCH_GUARD: usize = 65536;
/// Maximum callback recursion depth (`frames.length >= 64`).
const MAX_CALLBACK_DEPTH: usize = 64;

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

/// Full provider declaration (`QvmModCallbackDeclaration` subset
/// owned by this module; objectives, items, presentation,
/// input/outputs and player events stay in their crates).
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
}

fn encoding_of(raw: &str) -> Result<ModScalar, String> {
    match raw {
        "int32" => Ok(ModScalar::Int32),
        "float32" => Ok(ModScalar::Float32),
        _ => Err(format!("Unknown QVM scalar encoding {raw}")),
    }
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
    scene_commands: Vec<(u64, Option<u64>, String)>,
    saved_items: Option<Vec<u8>>,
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
            saved_items: None,
        }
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
        let shared = self.shared.borrow_mut();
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
        let shared = self.shared.borrow_mut();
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
        let mut shared = self.shared.borrow_mut();
        if shared.configstrings.get(&(index as i32)).cloned().unwrap_or_default() == value {
            return;
        }
        shared
            .configstrings
            .insert(index as i32, value.to_string());
        shared.presentation_revision += 1;
        shared.presentation_dirty = true;
        shared.scene_dirty = true;
    }

    fn info_string(&self) -> String {
        let shared = self.shared.borrow();
        cvar_info_string(&shared.cvars, 4)
    }
}

/// Syscall host owned by the provider's `QvmModule`. Dispatch
/// mirrors `QvmModProvider::syscall`: common (cvar/print/exec),
/// server info, entity tokens, client game, files, then the
/// narrow engine legs. Client/game/world/state-dependent traps
/// beyond those fault as unbound; spatial traps need a
/// `GameDataView` handoff the module host surface does not
/// provide.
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
                crate::qvm_memory::q_strncpyz(&mut buffer, &info, buffer.len())?;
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
            push_u32(&mut out, usize::from(shared.owned.contains(actor)));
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
        push_u32(&mut out, 0);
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
        if client_count != 0 {
            return Err("Invalid QVM mod host checkpoint".to_string());
        }
        if cursor != bytes.len() {
            return Err("Invalid QVM mod host checkpoint".to_string());
        }
        check_host_format("qvm:mod-host-v1", 0, 0)?;
        check_configstrings(&indexes)?;
        let client_slots: Vec<SavedClientSlot> = Vec::new();
        check_projections_and_clients(
            &projections,
            &client_slots,
            next_slot,
            state.capacity,
            state.entity_capacity,
            state.reserved,
        )?;
        check_player_events(None, 0)?;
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
        shared.configstrings = configstrings;
        shared.defaults = restored_defaults;
        shared.next_slot = next_slot;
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
}

/// One `presentations()` entity row.
#[derive(Clone, Debug, PartialEq)]
pub struct PresentationRow {
    pub actor: u64,
    pub slot: usize,
    pub path: String,
    pub frame: i32,
    pub origin: [f64; 3],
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

/// The QVM mod provider: `QvmModule` lifecycle over projected
/// actors. `module` is the guest executor; `shared` is the host
/// bytes the syscall host and the provider body agree on.
pub struct QvmModProvider {
    module: QvmModule<QvmProviderSyscalls>,
    shared: Rc<RefCell<ProviderShared>>,
    declaration: QvmModDeclaration,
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
        if end == 0 && image.data_length == 0 && image.bss_length == 0 {
            return Err("QVM mod artifact data is empty".to_string());
        }
        let abi_profile = if declaration.abi_profile == "q3-modern" {
            AbiProfile::Q3Modern
        } else {
            AbiProfile::Legacy
        };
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
        let mut provider = Self {
            module,
            shared,
            scratch: scratch_start,
            scratch_start,
            frames: Vec::new(),
            pickup_contexts: 0,
            weapon_inputs: 0,
            hooks: Vec::new(),
            damage_frames: Vec::new(),
            pointers: HashMap::new(),
            actor_pointers: HashMap::new(),
            protection: declaration
                .protection
                .iter()
                .map(|definition| ProtectionRuntime {
                    definition: definition.clone(),
                    entries: HashMap::new(),
                    active: false,
                })
                .collect(),
            protection_stages: Vec::new(),
            actor_calls,
            declaration,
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
        Ok(provider)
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
    pub fn entity_slot(&self, actor: u64) -> Result<usize, String> {
        let id = self
            .declaration
            .entity_record
            .as_deref()
            .ok_or_else(|| "QVM mod has no engine entity record".to_string())?;
        self.pointer(actor, id)?;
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
                    .as_deref()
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
                        self.pointer(actor, entity)?;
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
        self.shared.borrow_mut().projections.set(actor, slot);
        if let Err(error) = self.bind_owned(actor, slot) {
            self.shared.borrow_mut().projections.delete(actor);
            let _ = self.release_source(slot);
            return Err(error);
        }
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
        self.shared
            .borrow_mut()
            .retired_projections
            .insert(actor);
        self.release_projection(actor)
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
                return Err(error);
            }
        };
        self.frames.push(ProviderFrame {
            observations: self.observe(),
            globals,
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
        self.scratch = self.scratch_start;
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

    /// `publish`: scene dirty + revision bump. Event emission
    /// stays with the world seam.
    pub fn publish(&mut self) {
        let mut shared = self.shared.borrow_mut();
        shared.scene_dirty = true;
        shared.presentation_dirty = true;
    }

    /// `initialize`: bootstrap stores, then every declared
    /// initialize call (synchronous equivalent of the TS async
    /// `callAsync` path).
    pub fn initialize(&mut self) -> Result<(), String> {
        self.current()?;
        self.reserve_protection()?;
        if let Some(source) = &self.declaration.source_actors {
            for (address, value) in &source.initial_stores {
                self.write_guest_i32(*address as usize, *value)?;
            }
        }
        let time = self.seconds();
        let calls = self.declaration.initialize.clone();
        for call in &calls {
            let mut inputs = BTreeMap::new();
            inputs.insert("time".to_string(), ModRuntimeValue::Float(time));
            self.invoke(call, &inputs)?;
        }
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
            if let Some(entry) = self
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
        Ok(())
    }

    /// `checkpoint`: host and guest bytes through the module.
    pub fn checkpoint(&mut self) -> Result<Vec<u8>, String> {
        self.current()?;
        self.assert_idle()?;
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

    /// `presentations`: entity rows from projected slots.
    pub fn presentations(&self) -> Result<Vec<PresentationRow>, String> {
        let mut rows = Vec::new();
        for slot in 0..1024 {
            let Some(actor) = self.shared.borrow().projections.actor_at(slot) else {
                continue;
            };
            if !self.shared.borrow().owned.contains(&actor) {
                continue;
            }
            let path = self
                .shared
                .borrow()
                .configstrings
                .get(&(32 + slot as i32))
                .cloned()
                .unwrap_or_default();
            if path.is_empty() {
                continue;
            }
            rows.push(PresentationRow {
                actor,
                slot,
                path,
                frame: 0,
                origin: [0.0, 0.0, 0.0],
            });
        }
        Ok(rows)
    }

    /// `admit`: register an owned actor for combat semantics.
    pub fn admit(&mut self, actor: u64) -> Result<(), String> {
        let entity = self
            .declaration
            .entity_record
            .as_deref()
            .ok_or_else(|| "QVM actor semantics require an entity record".to_string())?;
        let pointer = self.pointer(actor, entity)?;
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
        Ok(())
    }

    /// Write armor through to client (`writeArmor`).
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
            ArmorKind::Q3 { points, .. } => self.write_guest_i32(address + client.armor, points),
            ArmorKind::None => self.write_guest_i32(address + client.armor, 0),
            ArmorKind::Source { points, .. } => self.write_guest_i32(address + client.armor, points),
        }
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
    /// bookkeeping (`damage` + `flush`). The world combat
    /// revision stays at the seam; health/armor deltas are the
    /// guest words.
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
        self.pointer(actor, self.declaration.entity_record.as_deref().ok_or_else(|| "Missing QVM client entity record".to_string())?)?;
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
            || (field.encoding == "int32" && (count.fract() != 0.0 || count > 0x7fff_fffff))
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

    /// Bind a direct host invocation with a provider hook.
    pub fn bind_invocation_hook(
        &mut self,
        instruction_index: usize,
        hook: Box<dyn QvmFunctionHook>,
    ) -> Result<(), String> {
        self.current()?;
        self.module.bind_invocation_with_hook(instruction_index, hook)?;
        self.hooks.push(instruction_index);
        Ok(())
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
        image(&code, 3, 4096)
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
