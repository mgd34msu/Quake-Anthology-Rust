// SPDX-License-Identifier: GPL-2.0-or-later
//! QVM server game syscall dispatch.
//! Port of `src/compat/qvm/server-game-syscalls.ts`
//! (`qvmServerGameSyscall`, `QvmServerGameServices`,
//! `QvmServerSpatialOperations`, `QvmServerTraceQuery`):
//! client-game traps delegate to `qvm_client_game_syscall`,
//! server-info traps to `qvm_server_information_syscall`,
//! the entity token trap to `qvm_entity_token_syscall`, and
//! the spatial traps answer from the host spatial seam with
//! `write_qvm_trace` for trace records. `None` delegates to
//! another trap owner. `QvmServerGameHost` plugs the same
//! dispatcher into `qvm_syscall_host` as the live host
//! registration for the qagame role.

use quake_contracts::math::{Bounds, Vec3};

use crate::qvm_client_game::{
    qvm_client_game_syscall, QvmClientGameServices, G_DROP_CLIENT, G_GET_USERCMD, G_GET_USERINFO,
    G_SEND_SERVER_COMMAND, G_SET_USERINFO,
};
use crate::qvm_entity_tokens::{qvm_entity_token_syscall, QvmEntityTokens, G_GET_ENTITY_TOKEN};
use crate::qvm_game_data::QvmGameData;
use crate::qvm_import::{AbiProfile, QvmRole};
use crate::qvm_memory::QvmMemory;
use crate::qvm_server_info_syscalls::{
    qvm_server_information_syscall, QvmServerInformationServices, G_GET_CONFIGSTRING,
    G_GET_SERVERINFO, G_SET_CONFIGSTRING,
};
use crate::qvm_syscall_host::QvmSyscallHost;
use crate::qvm_trace_record::{write_qvm_trace, QvmTraceRecord, QVM_TRACE_BYTES};
use crate::qvm_user_command::{QvmAbiProfile, QvmUserCommand};

/// `QvmGameImport` values used here (`src/compat/qvm/abi.ts`).
pub const G_SET_BRUSH_MODEL: i32 = 23;
pub const G_TRACE: i32 = 24;
pub const G_POINT_CONTENTS: i32 = 25;
pub const G_IN_PVS: i32 = 26;
pub const G_IN_PVS_IGNORE_PORTALS: i32 = 27;
pub const G_ADJUST_AREA_PORTAL_STATE: i32 = 28;
pub const G_AREAS_CONNECTED: i32 = 29;
pub const G_LINKENTITY: i32 = 30;
pub const G_UNLINKENTITY: i32 = 31;
pub const G_ENTITIES_IN_BOX: i32 = 32;
pub const G_ENTITY_CONTACT: i32 = 33;
pub const G_TRACECAPSULE: i32 = 43;
pub const G_ENTITY_CONTACTCAPSULE: i32 = 44;

/// Delegating dispatch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ServerGameDispatch {
    ClientGame,
    ServerInfo,
    BrushModel,
    Trace,
    EntityTokens,
}

/// `SV_SetBrushModel` name check: NULL is a drop, and the name
/// must start with `*`.
pub fn check_brush_model(name: Option<&str>) -> Result<String, String> {
    let Some(name) = name else {
        return Err("SV_SetBrushModel: NULL".to_string());
    };
    if !name.starts_with('*') {
        return Err(format!("SV_SetBrushModel: {name} isn't a brush model"));
    }
    Ok(name.to_string())
}

/// One spatial trace query (`QvmServerTraceQuery`): `capsule`
/// selects the capsule shape (bounds) over the box shape.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct QvmServerTraceQuery {
    pub start: Vec3,
    pub end: Vec3,
    pub capsule: bool,
    pub min: Vec3,
    pub max: Vec3,
    pub pass_entity_num: i32,
    pub mask: i32,
}

/// Server game services (`QvmServerGameServices` +
/// `QvmServerSpatialOperations`): the host owns game data, cvar
/// and configstring state, client state, the entity-token
/// cursor, and the spatial queries. Slot conversion runs here
/// through `QvmGameData::number_from_pointer`.
pub trait QvmServerGameServices {
    fn game_data(&self) -> &QvmGameData;
    fn abi_profile(&self) -> QvmAbiProfile;
    fn max_clients(&self) -> i64;
    fn configstring_get(&self, index: usize) -> String;
    fn configstring_set(&mut self, index: usize, value: &str);
    fn info_string(&self) -> String;
    fn get_userinfo(&self, slot: i64) -> String;
    fn set_userinfo(&mut self, slot: i64, value: &str);
    fn get_user_command(&self, slot: i64) -> QvmUserCommand;
    fn drop_client(&mut self, slot: i64, reason: &str);
    fn send_server_command(&mut self, slot: i64, text: &str);
    fn entity_tokens(&mut self) -> &mut QvmEntityTokens;
    fn trace(&mut self, query: &QvmServerTraceQuery) -> QvmTraceRecord;
    fn point_contents(&mut self, point: Vec3, pass_entity_num: i32) -> i32;
    fn area_entities(&mut self, bounds: Bounds, maximum: i32) -> Vec<i32>;
    fn entity_contact(&mut self, bounds: Bounds, slot: i64, capsule: bool) -> bool;
    fn set_brush_model(&mut self, slot: i64, name: &str);
    fn adjust_area_portal_state(&mut self, slot: i64, open: bool);
    fn in_pvs(&mut self, first: Vec3, second: Vec3, ignore_portals: bool) -> bool;
    fn areas_connected(&mut self, first: i32, second: i32) -> bool;
    fn link_entity(&mut self, slot: i64);
    fn unlink_entity(&mut self, slot: i64);
}

struct ClientAdapter<'a> {
    services: &'a mut dyn QvmServerGameServices,
}

impl QvmClientGameServices for ClientAdapter<'_> {
    fn abi_profile(&self) -> QvmAbiProfile {
        self.services.abi_profile()
    }
    fn max_clients(&self) -> i64 {
        self.services.max_clients()
    }
    fn get_userinfo(&self, slot: i64) -> String {
        self.services.get_userinfo(slot)
    }
    fn set_userinfo(&mut self, slot: i64, value: &str) {
        self.services.set_userinfo(slot, value);
    }
    fn get_user_command(&self, slot: i64) -> QvmUserCommand {
        self.services.get_user_command(slot)
    }
    fn drop_client(&mut self, slot: i64, reason: &str) {
        self.services.drop_client(slot, reason);
    }
    fn send_server_command(&mut self, slot: i64, text: &str) {
        self.services.send_server_command(slot, text);
    }
}

struct ServerInfoAdapter<'a> {
    services: &'a mut dyn QvmServerGameServices,
}

impl QvmServerInformationServices for ServerInfoAdapter<'_> {
    fn abi_profile(&self) -> QvmAbiProfile {
        self.services.abi_profile()
    }
    fn configstring_get(&self, index: usize) -> String {
        self.services.configstring_get(index)
    }
    fn configstring_set(&mut self, index: usize, value: &str) {
        self.services.configstring_set(index, value);
    }
    fn info_string(&self) -> String {
        self.services.info_string()
    }
}

fn word(words: &[u8], index: usize) -> i32 {
    i32::from_le_bytes(words[index * 4..index * 4 + 4].try_into().unwrap())
}

fn offset(memory: &QvmMemory, word: i32) -> Result<usize, String> {
    memory
        .pointer(word)?
        .ok_or_else(|| "QVM string requires a nonnull pointer".to_string())
}

/// Read a `vec3_t` argument (`vector` in the TS dispatcher).
fn vector(memory: &QvmMemory, words: &[u8], index: usize) -> Result<Vec3, String> {
    let start = offset(memory, word(words, index))?;
    if start + 12 > memory.bytes().len() {
        return Err("QVM vector exceeds allocation".to_string());
    }
    let bytes = memory.bytes();
    let f32_at = |at: usize| -> Result<f32, String> {
        bytes[at..at + 4]
            .try_into()
            .map(f32::from_le_bytes)
            .map_err(|_| "QVM vector exceeds allocation".to_string())
    };
    Ok(Vec3 {
        x: f32_at(start)?,
        y: f32_at(start + 4)?,
        z: f32_at(start + 8)?,
    })
}

fn bounds(memory: &QvmMemory, words: &[u8]) -> Result<Bounds, String> {
    Ok(Bounds {
        min: vector(memory, words, 1)?,
        max: vector(memory, words, 2)?,
    })
}

fn slot(
    memory: &QvmMemory,
    words: &[u8],
    services: &dyn QvmServerGameServices,
    index: usize,
) -> Result<i64, String> {
    let at = offset(memory, word(words, index))?;
    services.game_data().number_from_pointer(at as u64)
}

/// `qvmServerGameSyscall`: `None` means unhandled; zero means
/// the operation completed. `words` is the live trap window
/// (trap number first); `code` is the classified engine import.
pub fn qvm_server_game_syscall(
    memory: &mut QvmMemory,
    code: i32,
    words: &[u8],
    services: &mut dyn QvmServerGameServices,
) -> Result<Option<i32>, String> {
    match code {
        G_DROP_CLIENT | G_SEND_SERVER_COMMAND | G_GET_USERINFO | G_SET_USERINFO | G_GET_USERCMD => {
            let mut adapter = ClientAdapter {
                services: &mut *services,
            };
            qvm_client_game_syscall(memory, code, words, &mut adapter)
        }
        G_SET_CONFIGSTRING | G_GET_CONFIGSTRING | G_GET_SERVERINFO => {
            let mut adapter = ServerInfoAdapter {
                services: &mut *services,
            };
            qvm_server_information_syscall(memory, code, words, &mut adapter)
        }
        G_SET_BRUSH_MODEL => {
            if word(words, 2) == 0 {
                return Err("SV_SetBrushModel: NULL".to_string());
            }
            let name = memory.read_string(word(words, 2))?;
            let name = check_brush_model(Some(&name))?;
            let slot = slot(memory, words, services, 1)?;
            services.set_brush_model(slot, &name);
            Ok(Some(0))
        }
        G_TRACE | G_TRACECAPSULE => {
            let zero = Vec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            };
            let query = QvmServerTraceQuery {
                start: vector(memory, words, 2)?,
                end: vector(memory, words, 5)?,
                capsule: code == G_TRACECAPSULE,
                min: if word(words, 3) == 0 {
                    zero
                } else {
                    vector(memory, words, 3)?
                },
                max: if word(words, 4) == 0 {
                    zero
                } else {
                    vector(memory, words, 4)?
                },
                pass_entity_num: word(words, 6),
                mask: word(words, 7),
            };
            let result = services.trace(&query);
            let (start, _) = memory.span(word(words, 1), QVM_TRACE_BYTES, 0)?;
            let mut record = vec![0u8; QVM_TRACE_BYTES];
            write_qvm_trace(&mut record, &result)?;
            memory.write_bytes(start, &record)?;
            Ok(Some(0))
        }
        G_POINT_CONTENTS => Ok(Some(
            services.point_contents(vector(memory, words, 1)?, word(words, 2)),
        )),
        G_IN_PVS | G_IN_PVS_IGNORE_PORTALS => Ok(Some(
            services
                .in_pvs(
                    vector(memory, words, 1)?,
                    vector(memory, words, 2)?,
                    code == G_IN_PVS_IGNORE_PORTALS,
                )
                .into(),
        )),
        G_ADJUST_AREA_PORTAL_STATE => {
            let slot = slot(memory, words, services, 1)?;
            services.adjust_area_portal_state(slot, word(words, 2) != 0);
            Ok(Some(0))
        }
        G_AREAS_CONNECTED => Ok(Some(
            services
                .areas_connected(word(words, 1), word(words, 2))
                .into(),
        )),
        G_LINKENTITY => {
            let slot = slot(memory, words, services, 1)?;
            services.link_entity(slot);
            Ok(Some(0))
        }
        G_UNLINKENTITY => {
            let slot = slot(memory, words, services, 1)?;
            services.unlink_entity(slot);
            Ok(Some(0))
        }
        G_ENTITIES_IN_BOX => {
            let input = bounds(memory, words)?;
            let maximum = word(words, 4);
            let result = services.area_entities(input, maximum);
            if maximum >= 0 && result.len() as i64 > maximum as i64 {
                return Err("Area entity owner exceeded output capacity".to_string());
            }
            if !result.is_empty() {
                let start = offset(memory, word(words, 3))?;
                let mut buffer = Vec::with_capacity(result.len() * 4);
                for number in &result {
                    buffer.extend_from_slice(&number.to_le_bytes());
                }
                memory.write_bytes(start, &buffer)?;
            }
            Ok(Some(result.len() as i32))
        }
        G_ENTITY_CONTACT | G_ENTITY_CONTACTCAPSULE => {
            let slot = slot(memory, words, services, 3)?;
            Ok(Some(
                services
                    .entity_contact(
                        bounds(memory, words)?,
                        slot,
                        code == G_ENTITY_CONTACTCAPSULE,
                    )
                    .into(),
            ))
        }
        G_GET_ENTITY_TOKEN => qvm_entity_token_syscall(
            memory,
            code,
            word(words, 1),
            word(words, 2),
            services.entity_tokens(),
        ),
        _ => Ok(None),
    }
}

/// Live host registration over `qvm_syscall_host`: the qagame
/// role answers every server-game trap through this dispatcher;
/// other roles stay unbound. `AbiProfile` comes from the module
/// at the syscall seam; the dispatcher itself reads the profile
/// from `services` (the `QvmGameData.abiProfile` source in TS).
pub struct QvmServerGameHost<S: QvmServerGameServices> {
    pub services: S,
}

impl<S: QvmServerGameServices> QvmServerGameHost<S> {
    pub fn new(services: S) -> Self {
        Self { services }
    }
}

impl<S: QvmServerGameServices> QvmSyscallHost for QvmServerGameHost<S> {
    fn handle_syscall(
        &mut self,
        role: QvmRole,
        _abi_profile: AbiProfile,
        classified: Option<i32>,
        _raw_trap: i32,
        words: &[u8],
        memory: &mut QvmMemory,
        _command_arguments: &[String],
    ) -> Result<Option<i32>, String> {
        if role != QvmRole::Qagame {
            return Ok(None);
        }
        let Some(code) = classified else {
            return Ok(None);
        };
        qvm_server_game_syscall(memory, code, words, &mut self.services)
    }
}
