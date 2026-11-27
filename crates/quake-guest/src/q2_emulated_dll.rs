// SPDX-License-Identifier: GPL-2.0-or-later
//! Cross-OS emulated Windows Quake II DLL host (`gamex86.dll` API 3 and
//! `game_x64.dll` API 2023).
//!
//! Fixes every structural gap of flat-memory/null-import emulation:
//! - Backed by [`SparseGuestMemory`] so PE32+ image bases (e.g. `0x1_8000_0000`)
//!   never allocate multi-gigabyte contiguous buffers.
//! - Real x87 + SSE numeric execution via [`X86NumericTransport`] (no `NullNumeric`).
//! - Persists [`I386Cpu`] and x64 [`DecodeCache`] across calls/frames.
//! - Populates every slot of `game_import_t` (all 44 Classic API 3 callbacks and
//!   all 68 Rerelease API 2023 callbacks + `tick_rate`/`frame_time_s`/`frame_time_ms`)
//!   with real host callback traps (never zeroed NULL pointers).
//! - Binds Rerelease x64 (`GAME_API_VERSION = 2023`) with 64-bit
//!   `q2_rerelease_layout` export pointers.
//! - Computes real `ge->edicts + slot * ge->edict_size` for `Client*` exports.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use quake_contracts::execution::{
    GuestAddress, GuestCallResult, GuestCallValue, GuestExecutionStop, GuestStorage,
    GuestValueLayout,
};

use crate::abi_plan::{CallAbiKind, GuestCallSignature, I386Call};
use crate::classic_layout::{
    classic_q2_exports, classic_q2_imports, CLASSIC_Q2_EXPORT_BYTES, CLASSIC_Q2_IMPORT_BYTES,
};
use crate::exports::{ExportSymbol, ExportTarget};
use crate::guest_regs::{
    create_guest_processor_state, Architecture, ProcessorInitialState, ProcessorState, Segment,
};
use crate::guest_runner::{
    CallbackContext, GuestCallRequest, GuestCallRunner, GuestCallbackTable, GuestHostCallback,
    RunnerScope,
};
use crate::imports::{bind_imports_mapped, ImportSymbol, MappedImport};
use crate::map::map_pe_image_full;
use crate::q2_classic_hosts::{
    CLASSIC_API_VERSION, EDICT_EXPORT_BASE_OFFSET, EDICT_EXPORT_CAPACITY_OFFSET,
    EDICT_EXPORT_COUNT_OFFSET, EDICT_EXPORT_STRIDE_OFFSET,
};
use crate::q2_rerelease_api::{
    game_exports as rerelease_game_exports, game_imports as rerelease_game_imports,
    Scalar as RereleaseScalar, Shape as RereleaseShape, Signature as RereleaseSignature,
};
use crate::q2_rerelease_layout::{
    export_table_layout as rerelease_export_table_layout, field_offset as rerelease_field_offset,
    import_table_layout as rerelease_import_table_layout, GuestLayout as RereleaseLayout,
};
use crate::sparse_memory::{GuestMapOptions, GuestPermissions, SparseGuestMemory};
use crate::x64_cache::DecodeCache;
use crate::x64_cpu::X64Cpu;
use crate::x64_plan::X86NumericTransport;
use crate::x86_cpu::{Execution, I386Cpu};
use crate::x87::X87Memory;

/// Rerelease `GAME_API_VERSION = 2023`.
pub const RERELEASE_API_VERSION: i32 = 2023;
/// Classic API v3 32-bit `trace_t` byte length (`quake-2/game/q_shared.h:445-455`).
pub const CLASSIC_Q2_TRACE_BYTES: usize = 56;
/// Rerelease API v2023 64-bit `trace_t` byte length (`rerelease/game.h:345-359`).
pub const RERELEASE_Q2_TRACE_BYTES: usize = 96;
/// Classic API v3 32-bit `cvar_t` byte length (`quake-2/game/q_shared.h:316-325`).
pub const CLASSIC_Q2_CVAR_BYTES: usize = 28;
/// Rerelease API v2023 64-bit `cvar_t` byte length (`rerelease/game.h:193-203`).
pub const RERELEASE_Q2_CVAR_BYTES: usize = 56;

/// Encode an unobstructed Classic API v3 32-bit `trace_t` (56 bytes, all
/// fields initialized including `ent` at `52..56`).
pub fn encode_classic_trace_32(endpos: [f32; 3], ent: u32) -> [u8; CLASSIC_Q2_TRACE_BYTES] {
    let mut bytes = [0u8; CLASSIC_Q2_TRACE_BYTES];
    // allsolid(0..4) = 0, startsolid(4..8) = 0
    bytes[8..12].copy_from_slice(&1.0f32.to_le_bytes());
    bytes[12..16].copy_from_slice(&endpos[0].to_le_bytes());
    bytes[16..20].copy_from_slice(&endpos[1].to_le_bytes());
    bytes[20..24].copy_from_slice(&endpos[2].to_le_bytes());
    // plane(24..44) = 0, surface(44..48) = 0, contents(48..52) = 0
    bytes[52..56].copy_from_slice(&ent.to_le_bytes());
    bytes
}

/// Encode an unobstructed Rerelease API v2023 64-bit `trace_t` (96 bytes:
/// `allsolid` +0, `startsolid` +1, `fraction` +4, `endpos` 8..20, `plane`
/// 20..40, `surface` 40..48, `contents` 48..52, `ent` 56..64, `plane2`
/// 64..84, `surface2` 88..96 — zero uninitialized bytes).
pub fn encode_rerelease_trace_64(endpos: [f32; 3], ent: u64) -> [u8; RERELEASE_Q2_TRACE_BYTES] {
    let mut bytes = [0u8; RERELEASE_Q2_TRACE_BYTES];
    // allsolid(0) = 0, startsolid(1) = 0, pad(2..4) = 0
    bytes[4..8].copy_from_slice(&1.0f32.to_le_bytes());
    bytes[8..12].copy_from_slice(&endpos[0].to_le_bytes());
    bytes[12..16].copy_from_slice(&endpos[1].to_le_bytes());
    bytes[16..20].copy_from_slice(&endpos[2].to_le_bytes());
    // plane(20..40) = 0, surface(40..48) = 0, contents(48..52) = 0, pad(52..56) = 0
    bytes[56..64].copy_from_slice(&ent.to_le_bytes());
    // plane2(64..84) = 0, pad(84..88) = 0, surface2(88..96) = 0
    bytes
}

/// Edition of an emulated Q2 Windows DLL.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EmulatedQ2Edition {
    ClassicApi3,
    RereleaseApi2023,
}

#[derive(Clone, Debug)]
struct GuestCvarRecord {
    address: u64,
    value: String,
    flags: u32,
    modified_count: i32,
}

/// Shared host state backing emulated `game_import_t` callbacks.
struct EmulatedQ2ImportState {
    module: String,
    pointer_bytes: u8,
    heap_cursor: u64,
    heap_limit: u64,
    tagged_allocs: Vec<(u64, i32)>,
    cvars: HashMap<String, GuestCvarRecord>,
    configstrings: HashMap<i32, String>,
    models: Vec<String>,
    sounds: Vec<String>,
    images: Vec<String>,
    empty_string_addr: u64,
    logs: Vec<String>,
    commands: Vec<String>,
    import_calls: Vec<String>,
    server_frame: u32,
}

impl EmulatedQ2ImportState {
    fn alloc_aligned(&mut self, size: u64, align: u64) -> Result<u64, String> {
        let mask = align.saturating_sub(1);
        let addr = (self.heap_cursor + mask) & !mask;
        let next = addr
            .checked_add(size.max(16))
            .ok_or_else(|| "emulated Q2 guest heap overflow".to_string())?;
        if next > self.heap_limit {
            return Err("emulated Q2 guest heap exhausted".to_string());
        }
        self.heap_cursor = next;
        Ok(addr)
    }

    fn intern(table: &mut Vec<String>, name: &str) -> i32 {
        if name.is_empty() {
            return 0;
        }
        if let Some(pos) = table.iter().position(|s| s == name) {
            return (pos + 1) as i32;
        }
        table.push(name.to_string());
        table.len() as i32
    }
}

fn cdecl_signature(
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

fn stdcall_signature(
    parameters: Vec<GuestStorage>,
    result: Option<GuestStorage>,
) -> GuestCallSignature {
    GuestCallSignature {
        abi: CallAbiKind::WindowsI386 {
            call: I386Call::Stdcall,
        },
        parameters: parameters
            .into_iter()
            .map(|storage| GuestValueLayout::Scalar { storage })
            .collect(),
        result: result.map(|storage| GuestValueLayout::Scalar { storage }),
        variadic: false,
    }
}

fn win64_signature(
    parameters: Vec<GuestStorage>,
    result: Option<GuestStorage>,
) -> GuestCallSignature {
    GuestCallSignature {
        abi: CallAbiKind::WindowsX8664,
        parameters: parameters
            .into_iter()
            .map(|storage| GuestValueLayout::Scalar { storage })
            .collect(),
        result: result.map(|storage| GuestValueLayout::Scalar { storage }),
        variadic: false,
    }
}

fn rerelease_shape_to_storage(shape: RereleaseShape) -> GuestStorage {
    match shape {
        RereleaseShape::Scalar(RereleaseScalar::Pointer) => GuestStorage::Pointer,
        RereleaseShape::Scalar(RereleaseScalar::Int32) => GuestStorage::Int32,
        RereleaseShape::Scalar(RereleaseScalar::Uint32) => GuestStorage::Uint32,
        RereleaseShape::Scalar(RereleaseScalar::Uint64) => GuestStorage::Uint64,
        RereleaseShape::Scalar(RereleaseScalar::Float32) => GuestStorage::Float32,
        RereleaseShape::Scalar(RereleaseScalar::Uint8) => GuestStorage::Uint8,
        RereleaseShape::Scalar(RereleaseScalar::Int16) => GuestStorage::Int16,
        RereleaseShape::Scalar(RereleaseScalar::Uint16) => GuestStorage::Uint16,
        // Aggregate values passed/returned by hidden pointer on Win64 ABI.
        RereleaseShape::Trace | RereleaseShape::Rectangle | RereleaseShape::Vec2 => {
            GuestStorage::Pointer
        }
    }
}

fn rerelease_sig_to_call_sig(sig: &RereleaseSignature) -> GuestCallSignature {
    let mut params: Vec<GuestStorage> = sig
        .parameters
        .iter()
        .map(|s| rerelease_shape_to_storage(*s))
        .collect();
    let result = match sig.result {
        Some(RereleaseShape::Trace) => {
            // Win64 returns >8-byte structs via hidden RCX sret pointer.
            params.insert(0, GuestStorage::Pointer);
            Some(GuestStorage::Pointer)
        }
        Some(other) => Some(rerelease_shape_to_storage(other)),
        None => None,
    };
    win64_signature(params, result)
}

fn execution_to_stop(exec: Execution) -> GuestExecutionStop {
    match exec {
        Execution::Budget { instructions } => GuestExecutionStop::Budget { instructions },
        Execution::Return {
            instructions,
            address,
        } => GuestExecutionStop::Return {
            instructions,
            byte_offset: address as i64,
        },
        Execution::HostCall {
            instructions,
            address,
        } => GuestExecutionStop::HostCall {
            instructions,
            byte_offset: address as i64,
        },
        Execution::Halt {
            instructions,
            address,
        } => GuestExecutionStop::Halt {
            instructions,
            byte_offset: address as i64,
        },
        Execution::MemoryException {
            instructions,
            fault,
            detail,
        } => GuestExecutionStop::Exception {
            instructions,
            exception: quake_contracts::execution::GuestException::Memory {
                access: fault.access.name().to_string(),
                byte_offset: fault.address as i64,
                byte_length: fault.byte_length as i64,
                detail,
            },
        },
        Execution::ProcessorException {
            instructions,
            vector,
            error_code,
            instruction,
            detail,
        } => GuestExecutionStop::Exception {
            instructions,
            exception: quake_contracts::execution::GuestException::Processor {
                vector: vector as u32,
                error_code: error_code.map(|v| v as i64),
                instruction_byte_offset: instruction as i64,
                detail,
            },
        },
        Execution::Unsupported {
            instructions,
            address,
            bytes,
            detail,
        } => GuestExecutionStop::Unsupported {
            instructions,
            instruction: quake_contracts::execution::GuestInstruction {
                byte_offset: address as i64,
                bytes,
                mnemonic: String::new(),
            },
            detail,
        },
    }
}

fn win32_arity(name: &str) -> usize {
    match name {
        "GetACP"
        | "GetCommandLineA"
        | "GetCommandLineW"
        | "GetCurrentProcess"
        | "GetCurrentThreadId"
        | "GetEnvironmentStrings"
        | "GetEnvironmentStringsW"
        | "GetLastError"
        | "GetOEMCP"
        | "GetVersion"
        | "GetProcessHeap"
        | "TlsAlloc" => 0,
        "CloseHandle"
        | "DeleteCriticalSection"
        | "EnterCriticalSection"
        | "ExitProcess"
        | "FlushFileBuffers"
        | "FreeEnvironmentStringsA"
        | "FreeEnvironmentStringsW"
        | "GetFileType"
        | "GetLocalTime"
        | "GetModuleHandleA"
        | "GetModuleHandleW"
        | "GetStartupInfoA"
        | "GetStartupInfoW"
        | "GetStdHandle"
        | "GetSystemTime"
        | "GetTimeZoneInformation"
        | "HeapDestroy"
        | "InitializeCriticalSection"
        | "InterlockedDecrement"
        | "InterlockedIncrement"
        | "LeaveCriticalSection"
        | "LoadLibraryA"
        | "LoadLibraryW"
        | "FreeLibrary"
        | "SetEndOfFile"
        | "SetHandleCount"
        | "SetLastError"
        | "Sleep"
        | "TlsFree"
        | "TlsGetValue" => 1,
        "GetCPInfo" | "GetProcAddress" | "SetStdHandle" | "TerminateProcess" | "TlsSetValue"
        | "GetModuleHandleExA" | "GetModuleHandleExW" => 2,
        "GetModuleFileNameA" | "GetModuleFileNameW" | "HeapAlloc" | "HeapCreate" | "HeapFree"
        | "HeapSize" | "LoadLibraryExA" | "LoadLibraryExW" | "VirtualFree" | "VirtualQuery" => 3,
        "GetLocaleInfoA" | "GetLocaleInfoW" | "GetStringTypeW" | "HeapReAlloc"
        | "RaiseException" | "RtlUnwind" | "SetFilePointer" | "VirtualAlloc" => 4,
        "GetStringTypeA" | "ReadFile" | "WriteFile" => 5,
        "CompareStringA"
        | "CompareStringW"
        | "LCMapStringA"
        | "LCMapStringW"
        | "MultiByteToWideChar" => 6,
        "CreateFileA" | "CreateFileW" => 7,
        "WideCharToMultiByte" => 8,
        _ => 2,
    }
}

fn arg_as_u64(args: &[GuestCallValue], index: usize) -> u64 {
    match args.get(index) {
        Some(GuestCallValue::Pointer(Some(addr))) => addr.byte_offset as u64,
        Some(GuestCallValue::Int32(v)) => *v as u32 as u64,
        Some(GuestCallValue::Uint32(v)) => *v as u64,
        Some(GuestCallValue::Int64(v)) => *v as u64,
        Some(GuestCallValue::Uint64(v)) => *v,
        _ => 0,
    }
}

fn arg_as_i32(args: &[GuestCallValue], index: usize) -> i32 {
    match args.get(index) {
        Some(GuestCallValue::Int32(v)) => *v,
        Some(GuestCallValue::Uint32(v)) => *v as i32,
        Some(GuestCallValue::Int64(v)) => *v as i32,
        Some(GuestCallValue::Uint64(v)) => *v as i32,
        _ => 0,
    }
}

fn read_arg_cstring(scope: &RunnerScope<'_>, args: &[GuestCallValue], index: usize) -> String {
    let ptr = arg_as_u64(args, index);
    if ptr == 0 {
        return String::new();
    }
    scope.read_cstring(ptr, 4096).unwrap_or_default()
}

fn write_guest_cstring(
    scope: &mut RunnerScope<'_>,
    state: &mut EmulatedQ2ImportState,
    text: &str,
) -> Result<u64, String> {
    let mut bytes = text.as_bytes().to_vec();
    bytes.push(0);
    let addr = state.alloc_aligned(bytes.len() as u64, 8)?;
    scope
        .memory_mut()
        .write(addr, &bytes)
        .map_err(|e| format!("guest string write failed: {e}"))?;
    Ok(addr)
}

fn upsert_guest_cvar(
    scope: &mut RunnerScope<'_>,
    state: &mut EmulatedQ2ImportState,
    name: &str,
    value: Option<&str>,
    flags: i32,
    overwrite: bool,
) -> Result<u64, String> {
    if let Some(existing) = state.cvars.get_mut(name) {
        let record_addr = existing.address;
        if !overwrite {
            let new_flags = existing.flags | (flags as u32);
            if new_flags != existing.flags {
                existing.flags = new_flags;
                let flags_off = if state.pointer_bytes == 4 { 12 } else { 24 };
                scope
                    .memory_mut()
                    .write(record_addr + flags_off, &new_flags.to_le_bytes())
                    .map_err(|e| e.to_string())?;
            }
            return Ok(record_addr);
        }
        let Some(new_val) = value else {
            return Ok(record_addr);
        };
        if existing.value != new_val {
            let next_count = crate::native_so::next_modified_count(existing.modified_count);
            existing.value = new_val.to_string();
            existing.modified_count = next_count;
            let val_num = new_val.trim().parse::<f32>().unwrap_or(0.0);
            let val_int = val_num as i32;
            let val_ptr = write_guest_cstring(scope, state, new_val)?;
            if state.pointer_bytes == 4 {
                scope
                    .memory_mut()
                    .write(record_addr + 4, &(val_ptr as u32).to_le_bytes())
                    .map_err(|e| e.to_string())?;
                scope
                    .memory_mut()
                    .write(record_addr + 16, &1i32.to_le_bytes())
                    .map_err(|e| e.to_string())?;
                scope
                    .memory_mut()
                    .write(record_addr + 20, &val_num.to_le_bytes())
                    .map_err(|e| e.to_string())?;
            } else {
                // Rerelease x64 cvar_t: name(0), string(8), latched_string(16), flags(24),
                // modified_count(28), value(32), next(40), integer(48)
                scope
                    .memory_mut()
                    .write(record_addr + 8, &val_ptr.to_le_bytes())
                    .map_err(|e| e.to_string())?;
                scope
                    .memory_mut()
                    .write(record_addr + 28, &next_count.to_le_bytes())
                    .map_err(|e| e.to_string())?;
                scope
                    .memory_mut()
                    .write(record_addr + 32, &val_num.to_le_bytes())
                    .map_err(|e| e.to_string())?;
                scope
                    .memory_mut()
                    .write(record_addr + 48, &val_int.to_le_bytes())
                    .map_err(|e| e.to_string())?;
            }
        }
        return Ok(record_addr);
    }
    let Some(init_val) = value else {
        return Ok(0);
    };
    let val_num = init_val.trim().parse::<f32>().unwrap_or(0.0);
    let val_int = val_num as i32;
    let val_ptr = write_guest_cstring(scope, state, init_val)?;
    let name_ptr = write_guest_cstring(scope, state, name)?;
    let record_size = if state.pointer_bytes == 4 {
        CLASSIC_Q2_CVAR_BYTES as u64
    } else {
        RERELEASE_Q2_CVAR_BYTES as u64
    };
    let record_addr = state.alloc_aligned(record_size, 8)?;
    let mut rec = vec![0u8; record_size as usize];
    if state.pointer_bytes == 4 {
        rec[0..4].copy_from_slice(&(name_ptr as u32).to_le_bytes());
        rec[4..8].copy_from_slice(&(val_ptr as u32).to_le_bytes());
        rec[8..12].copy_from_slice(&0u32.to_le_bytes());
        rec[12..16].copy_from_slice(&flags.to_le_bytes());
        rec[16..20].copy_from_slice(&1i32.to_le_bytes());
        rec[20..24].copy_from_slice(&val_num.to_le_bytes());
    } else {
        rec[0..8].copy_from_slice(&name_ptr.to_le_bytes());
        rec[8..16].copy_from_slice(&val_ptr.to_le_bytes());
        rec[16..24].copy_from_slice(&0u64.to_le_bytes());
        rec[24..28].copy_from_slice(&(flags as u32).to_le_bytes());
        // Rerelease `modified_count` starts at 1 ("never zero", `rerelease/game.h:199`).
        rec[28..32].copy_from_slice(&1i32.to_le_bytes());
        rec[32..36].copy_from_slice(&val_num.to_le_bytes());
        rec[48..52].copy_from_slice(&val_int.to_le_bytes());
    }
    scope
        .memory_mut()
        .write(record_addr, &rec)
        .map_err(|e| e.to_string())?;
    state.cvars.insert(
        name.to_string(),
        GuestCvarRecord {
            address: record_addr,
            value: init_val.to_string(),
            flags: flags as u32,
            modified_count: 1,
        },
    );
    Ok(record_addr)
}

fn make_q2_import_callback(
    name: &'static str,
    signature: GuestCallSignature,
    shared: Rc<RefCell<EmulatedQ2ImportState>>,
) -> GuestHostCallback {
    let id = format!("q2_import:{name}");
    GuestHostCallback {
        id,
        signature: signature.clone(),
        invoke: Rc::new(
            move |scope: &mut RunnerScope<'_>,
                  _ctx: &CallbackContext,
                  args: &[GuestCallValue]|
                  -> Result<GuestCallResult, String> {
                let mut st = shared.borrow_mut();
                st.import_calls.push(name.to_string());
                let module = st.module.clone();
                let ptr_val = |addr: u64| {
                    GuestCallResult::Value(GuestCallValue::Pointer(if addr == 0 {
                        None
                    } else {
                        Some(GuestAddress {
                            address_space: module.clone(),
                            byte_offset: addr as i64,
                        })
                    }))
                };
                match name {
                    "TagMalloc" => {
                        let size = arg_as_u64(args, 0);
                        let tag = arg_as_i32(args, 1);
                        let addr = st.alloc_aligned(size, 16)?;
                        let zeroes = vec![0u8; size.min(4 * 1024 * 1024) as usize];
                        if !zeroes.is_empty() {
                            scope
                                .memory_mut()
                                .write(addr, &zeroes)
                                .map_err(|e| e.to_string())?;
                        }
                        st.tagged_allocs.push((addr, tag));
                        Ok(ptr_val(addr))
                    }
                    "TagFree" => {
                        let ptr = arg_as_u64(args, 0);
                        st.tagged_allocs.retain(|(a, _)| *a != ptr);
                        Ok(GuestCallResult::Void)
                    }
                    "FreeTags" => {
                        let tag = arg_as_i32(args, 0);
                        st.tagged_allocs.retain(|(_, t)| *t != tag);
                        Ok(GuestCallResult::Void)
                    }
                    "cvar" => {
                        let cname = read_arg_cstring(scope, args, 0);
                        let cval =
                            (arg_as_u64(args, 1) != 0).then(|| read_arg_cstring(scope, args, 1));
                        let flags = arg_as_i32(args, 2);
                        let addr = upsert_guest_cvar(
                            scope,
                            &mut st,
                            &cname,
                            cval.as_deref(),
                            flags,
                            false,
                        )?;
                        Ok(ptr_val(addr))
                    }
                    "cvar_set" | "cvar_forceset" => {
                        let cname = read_arg_cstring(scope, args, 0);
                        let cval = read_arg_cstring(scope, args, 1);
                        let addr = upsert_guest_cvar(scope, &mut st, &cname, Some(&cval), 0, true)?;
                        Ok(ptr_val(addr))
                    }
                    "configstring" => {
                        let num = arg_as_i32(args, 0);
                        let text = read_arg_cstring(scope, args, 1);
                        st.configstrings.insert(num, text);
                        Ok(GuestCallResult::Void)
                    }
                    "get_configstring" => {
                        let num = arg_as_i32(args, 0);
                        if let Some(text) = st.configstrings.get(&num).cloned() {
                            let addr = write_guest_cstring(scope, &mut st, &text)?;
                            Ok(ptr_val(addr))
                        } else {
                            Ok(ptr_val(st.empty_string_addr))
                        }
                    }
                    "modelindex" => {
                        let n = read_arg_cstring(scope, args, 0);
                        Ok(GuestCallResult::Value(GuestCallValue::Int32(
                            EmulatedQ2ImportState::intern(&mut st.models, &n),
                        )))
                    }
                    "soundindex" => {
                        let n = read_arg_cstring(scope, args, 0);
                        Ok(GuestCallResult::Value(GuestCallValue::Int32(
                            EmulatedQ2ImportState::intern(&mut st.sounds, &n),
                        )))
                    }
                    "imageindex" => {
                        let n = read_arg_cstring(scope, args, 0);
                        Ok(GuestCallResult::Value(GuestCallValue::Int32(
                            EmulatedQ2ImportState::intern(&mut st.images, &n),
                        )))
                    }
                    "bprintf" | "Broadcast_Print" => {
                        let msg = read_arg_cstring(scope, args, 1);
                        st.logs.push(msg);
                        Ok(GuestCallResult::Void)
                    }
                    "dprintf" | "Com_Print" | "Com_Error" | "error" => {
                        let msg = read_arg_cstring(scope, args, 0);
                        st.logs.push(msg);
                        Ok(GuestCallResult::Void)
                    }
                    "cprintf" | "Client_Print" => {
                        let msg = read_arg_cstring(scope, args, 2);
                        st.logs.push(msg);
                        Ok(GuestCallResult::Void)
                    }
                    "centerprintf" | "Center_Print" => {
                        let msg = read_arg_cstring(scope, args, 1);
                        st.logs.push(msg);
                        Ok(GuestCallResult::Void)
                    }
                    "AddCommandString" => {
                        let cmd = read_arg_cstring(scope, args, 0);
                        st.commands.push(cmd);
                        Ok(GuestCallResult::Void)
                    }
                    "inPVS" | "inPHS" | "AreasConnected" => {
                        Ok(GuestCallResult::Value(GuestCallValue::Int32(1)))
                    }
                    "pointcontents" | "argc" | "BoxEdicts" | "Bot_MoveToPoint"
                    | "Bot_FollowActor" => Ok(GuestCallResult::Value(GuestCallValue::Int32(0))),
                    "ServerFrame" => Ok(GuestCallResult::Value(GuestCallValue::Uint32(
                        st.server_frame,
                    ))),
                    "argv" | "args" => Ok(ptr_val(st.empty_string_addr)),
                    "GetExtension" => Ok(ptr_val(0)),
                    "trace" | "clip" => {
                        let read_vec3 = |ptr: u64| -> [f32; 3] {
                            if ptr == 0 {
                                return [0.0; 3];
                            }
                            match scope.memory().copy(ptr, 12) {
                                Ok(b) => [
                                    f32::from_le_bytes([b[0], b[1], b[2], b[3]]),
                                    f32::from_le_bytes([b[4], b[5], b[6], b[7]]),
                                    f32::from_le_bytes([b[8], b[9], b[10], b[11]]),
                                ],
                                Err(_) => [0.0; 3],
                            }
                        };
                        // Classic API v3 returns a 56-byte `trace_t` aggregate via
                        // `AbiResult::Memory` (`x86_abi_leave` writes all 56 bytes,
                        // including `ent` at 52..56, into the caller's hidden sret).
                        if let Some(GuestValueLayout::Aggregate { layout }) = &signature.result {
                            let endpos = read_vec3(arg_as_u64(args, 3));
                            let trace_bytes = encode_classic_trace_32(endpos, 0);
                            return Ok(GuestCallResult::Value(GuestCallValue::Aggregate {
                                layout: layout.clone(),
                                bytes: trace_bytes.to_vec(),
                            }));
                        }
                        // Rerelease API v2023 passes the hidden Win64 `sret` pointer in
                        // `args[0]` (`RCX`) and expects the full 96-byte `trace_t` layout
                        // with zero uninitialized bytes.
                        let sret = arg_as_u64(args, 0);
                        if sret != 0 {
                            let end_arg_idx = if name == "clip" { 5 } else { 4 };
                            let endpos = read_vec3(arg_as_u64(args, end_arg_idx));
                            if st.pointer_bytes == 8 {
                                let trace_bytes = encode_rerelease_trace_64(endpos, 0);
                                scope
                                    .memory_mut()
                                    .write(sret, &trace_bytes)
                                    .map_err(|e| e.to_string())?;
                            } else {
                                let trace_bytes = encode_classic_trace_32(endpos, 0);
                                scope
                                    .memory_mut()
                                    .write(sret, &trace_bytes)
                                    .map_err(|e| e.to_string())?;
                            }
                            return Ok(ptr_val(sret));
                        }
                        Ok(GuestCallResult::Void)
                    }
                    _ => match &signature.result {
                        None => Ok(GuestCallResult::Void),
                        Some(GuestValueLayout::Scalar {
                            storage: GuestStorage::Pointer,
                        }) => Ok(ptr_val(0)),
                        Some(GuestValueLayout::Scalar {
                            storage: GuestStorage::Uint64,
                        }) => Ok(GuestCallResult::Value(GuestCallValue::Uint64(0))),
                        Some(GuestValueLayout::Scalar {
                            storage: GuestStorage::Uint32,
                        }) => Ok(GuestCallResult::Value(GuestCallValue::Uint32(0))),
                        Some(GuestValueLayout::Scalar {
                            storage: GuestStorage::Float32,
                        }) => Ok(GuestCallResult::Value(GuestCallValue::Float32(0.0))),
                        _ => Ok(GuestCallResult::Value(GuestCallValue::Int32(0))),
                    },
                }
            },
        ),
    }
}

/// Complete cross-OS emulated Windows Q2 DLL host (`gamex86.dll` & `game_x64.dll`).
pub struct EmulatedQ2DllHost {
    edition: EmulatedQ2Edition,
    module: String,
    image_base: u64,
    memory: SparseGuestMemory,
    runner: GuestCallRunner,
    state: ProcessorState,
    /// Persisted i386 CPU (retains decode cache across calls/frames).
    i386_cpu: I386Cpu,
    /// Persisted x64 decode cache (retains semantic blocks across calls/frames).
    x64_cache: Option<DecodeCache>,
    trap_addresses: HashSet<u64>,
    exports: Vec<(String, u64)>,
    entry_point: Option<u64>,
    import_table_addr: u64,
    export_table_addr: Option<u64>,
    rerelease_export_layout: Option<RereleaseLayout>,
    import_state: Rc<RefCell<EmulatedQ2ImportState>>,
    scratch_base: u64,
    scratch_cursor: u64,
    scratch_limit: u64,
    instruction_budget: u64,
    frames: u64,
}

impl EmulatedQ2DllHost {
    /// Load a Windows Q2 DLL (`gamex86.dll` PE32 or `game_x64.dll` PE32+) into
    /// [`SparseGuestMemory`], populate all `game_import_t` callbacks, run
    /// `DllMain`, and bind `GetGameAPI` (verifying API version 3 or 2023).
    pub fn load(module: &str, pe_bytes: &[u8], instruction_budget: u64) -> Result<Self, String> {
        Self::load_with_base(module, pe_bytes, None, instruction_budget)
    }

    /// Load a Windows Q2 DLL into [`SparseGuestMemory`], optionally rebasing
    /// the image to `base` via PE base relocations.
    pub fn load_with_base(
        module: &str,
        pe_bytes: &[u8],
        base: Option<u64>,
        instruction_budget: u64,
    ) -> Result<Self, String> {
        if pe_bytes.is_empty() {
            return Err("Guest PE artifact is empty".to_string());
        }
        if instruction_budget == 0 {
            return Err("Guest instruction budget must be positive".to_string());
        }
        match crate::native_so::detect_guest_module_format(pe_bytes) {
            crate::native_so::GuestModuleFormat::Pe32
            | crate::native_so::GuestModuleFormat::Pe64 => {}
            crate::native_so::GuestModuleFormat::Elf32
            | crate::native_so::GuestModuleFormat::Elf64 => {
                return Err(
                    "ELF shared library cannot be loaded by EmulatedQ2DllHost; dispatch to NativeQ2Library or elf_load"
                        .to_string(),
                );
            }
            other => {
                return Err(format!(
                    "Guest PE artifact has unsupported module format {other:?}"
                ));
            }
        }
        let mapped = map_pe_image_full(pe_bytes, base, None)
            .map_err(|e| format!("Guest PE mapping failed: {e}"))?;
        let pointer_bytes = mapped.file.pointer_bytes;
        let edition = match pointer_bytes {
            4 => EmulatedQ2Edition::ClassicApi3,
            8 => EmulatedQ2Edition::RereleaseApi2023,
            other => return Err(format!("Unsupported PE pointer width {other}")),
        };
        let image_base = mapped.base;
        let image_len = ((mapped.image.len() + 0xfff) & !0xfff).max(0x1000);
        let image_end = image_base
            .checked_add(image_len as u64)
            .ok_or_else(|| "PE image end overflow".to_string())?;

        // Choose sparse regions right above the mapped PE image (works identically
        // whether image_base is 0x1000_0000 on PE32 or 0x1_8000_0000 on PE32+!),
        // falling back below the image when image_base sits near the address limit.
        let trap_len: usize = 0x8000; // 32 KB: enough for >2000 16-byte INT3 trampolines
        let return_len: usize = 0x1000;
        let teb_len: usize = 0x4000;
        let stack_len: usize = 0x4_0000; // 256 KB guest stack
        let scratch_len: usize = 0x2_0000; // 128 KB call scratch
        let heap_len: usize = 0x100_0000; // 16 MB sparse guest heap
        let aux_total =
            (trap_len + return_len + teb_len + stack_len + scratch_len + heap_len) as u64;
        let addr_limit: u128 = 1u128 << (pointer_bytes as u32 * 8);
        let above_base = image_end.checked_add(0x1_0000).map(|v| v & !0xffff);
        let region_base = match above_base {
            Some(candidate) if (candidate as u128) + (aux_total as u128) <= addr_limit => candidate,
            _ if image_base >= 0x1000_0000 + aux_total => 0x1000_0000,
            _ => {
                return Err(format!(
                    "Unable to place sparse runtime regions around PE image base {image_base:#x}"
                ));
            }
        };
        let trap_base = region_base;
        let return_address = trap_base + trap_len as u64;
        let teb_base = return_address + return_len as u64;
        let stack_base = teb_base + teb_len as u64;
        let stack_top = stack_base + stack_len as u64 - 0x100;
        let scratch_base = stack_base + stack_len as u64;
        let heap_base = scratch_base + scratch_len as u64;

        let mut memory = SparseGuestMemory::new(
            module.to_string(),
            pointer_bytes,
            Some(heap_base + heap_len as u64),
        );

        let map_rw = |mem: &mut SparseGuestMemory,
                      base: u64,
                      len: usize,
                      perms: GuestPermissions,
                      label: &str,
                      bytes: Option<Vec<u8>>|
         -> Result<(), String> {
            mem.map(GuestMapOptions {
                base,
                byte_length: len,
                permissions: perms,
                label: label.to_string(),
                bytes,
            })
            .map(|_| ())
            .map_err(|e| format!("failed to map {label} at {base:#x}: {e}"))
        };

        map_rw(
            &mut memory,
            trap_base,
            trap_len,
            GuestPermissions::ReadWriteExecute,
            "traps",
            None,
        )?;
        map_rw(
            &mut memory,
            return_address,
            return_len,
            GuestPermissions::ReadWriteExecute,
            "return-sentinel",
            None,
        )?;
        map_rw(
            &mut memory,
            teb_base,
            teb_len,
            GuestPermissions::ReadWrite,
            "teb-tls",
            None,
        )?;
        map_rw(
            &mut memory,
            stack_base,
            stack_len,
            GuestPermissions::ReadWrite,
            "stack",
            None,
        )?;
        map_rw(
            &mut memory,
            scratch_base,
            scratch_len,
            GuestPermissions::ReadWrite,
            "scratch",
            None,
        )?;
        map_rw(
            &mut memory,
            heap_base,
            heap_len,
            GuestPermissions::ReadWrite,
            "heap",
            None,
        )?;

        let empty_string_addr = heap_base;
        X87Memory::write(&mut memory, empty_string_addr, &[0u8; 16]).map_err(|e| e.to_string())?;
        let import_state = Rc::new(RefCell::new(EmulatedQ2ImportState {
            module: module.to_string(),
            pointer_bytes,
            heap_cursor: heap_base + 0x1000,
            heap_limit: heap_base + heap_len as u64,
            tagged_allocs: Vec::new(),
            cvars: HashMap::new(),
            configstrings: HashMap::new(),
            models: Vec::new(),
            sounds: Vec::new(),
            images: Vec::new(),
            empty_string_addr,
            logs: Vec::new(),
            commands: Vec::new(),
            import_calls: Vec::new(),
            server_frame: 0,
        }));

        let mut table = GuestCallbackTable::new(pointer_bytes as i64, trap_base);
        let mut trap_addresses = HashSet::new();

        // 1. Bind Win32/CRT IAT imports.
        let mut image = mapped.image.clone();
        if image.len() < image_len {
            image.resize(image_len, 0);
        }
        {
            let mut trap_by_slot: HashMap<u32, u64> = HashMap::new();
            let mut stub_traps = Vec::new();
            for arity in 0..=4usize {
                let sig = if pointer_bytes == 8 {
                    win64_signature(
                        vec![GuestStorage::Pointer; arity],
                        Some(GuestStorage::Int32),
                    )
                } else {
                    stdcall_signature(
                        vec![GuestStorage::Pointer; arity],
                        Some(GuestStorage::Int32),
                    )
                };
                let st = Rc::clone(&import_state);
                let host = GuestHostCallback {
                    id: format!("win32:stub{arity}"),
                    signature: sig,
                    invoke: Rc::new(
                        move |_scope: &mut RunnerScope<'_>,
                              _ctx: &CallbackContext,
                              _args: &[GuestCallValue]| {
                            st.borrow_mut().import_calls.push("win32:stub".to_string());
                            Ok(GuestCallResult::Value(GuestCallValue::Int32(0)))
                        },
                    ),
                };
                let trap = table.bind(&mut memory, host)?;
                trap_addresses.insert(trap);
                stub_traps.push(trap);
            }

            for import in &mapped.imports {
                let symbol_name = match &import.symbol {
                    ImportSymbol::Name { name, .. } => name.clone(),
                    ImportSymbol::Ordinal(ord) => format!("ordinal{ord}"),
                };
                let pointer_result = matches!(
                    symbol_name.as_str(),
                    "GetModuleHandleA"
                        | "GetModuleHandleW"
                        | "GetModuleHandleExA"
                        | "GetModuleHandleExW"
                        | "GetProcAddress"
                        | "GetProcessHeap"
                        | "HeapCreate"
                        | "HeapAlloc"
                        | "HeapReAlloc"
                        | "VirtualAlloc"
                        | "LoadLibraryA"
                        | "LoadLibraryW"
                        | "LoadLibraryExA"
                        | "LoadLibraryExW"
                );
                let arity = win32_arity(&symbol_name);
                let res = Some(if pointer_result {
                    GuestStorage::Pointer
                } else {
                    GuestStorage::Int32
                });
                let signature = if pointer_bytes == 8 {
                    win64_signature(vec![GuestStorage::Pointer; arity], res)
                } else {
                    stdcall_signature(vec![GuestStorage::Pointer; arity], res)
                };
                let st = Rc::clone(&import_state);
                let stubs = stub_traps.clone();
                let mod_name = module.to_string();
                let lib_tag = format!("{}!{}", import.library, symbol_name);
                let sym_clone = symbol_name.clone();
                let host = GuestHostCallback {
                    id: format!("win32:{}:{}", lib_tag, trap_addresses.len()),
                    signature,
                    invoke: Rc::new(
                        move |scope: &mut RunnerScope<'_>,
                              _ctx: &CallbackContext,
                              args: &[GuestCallValue]| {
                            let mut borrow = st.borrow_mut();
                            borrow.import_calls.push(lib_tag.clone());
                            let val = if pointer_result {
                                let address = if sym_clone == "GetProcAddress" {
                                    let req = read_arg_cstring(scope, args, 1);
                                    let req_arity = match req.as_str() {
                                        "FlsAlloc" | "FlsFree" | "FlsGetValue" | "Sleep"
                                        | "GetModuleHandleA" | "GetModuleHandleW" => 1,
                                        "InitOnceExecuteOnce" | "InitOnceBeginInitialize" => 4,
                                        "InitOnceComplete" => 3,
                                        "TlsAlloc" => 0,
                                        _ => 2,
                                    };
                                    stubs[req_arity]
                                } else if matches!(
                                    sym_clone.as_str(),
                                    "HeapCreate" | "HeapAlloc" | "HeapReAlloc" | "VirtualAlloc"
                                ) {
                                    if sym_clone == "VirtualAlloc" {
                                        let requested = arg_as_u64(args, 0);
                                        if requested != 0 {
                                            requested
                                        } else {
                                            let sz = arg_as_u64(args, 1).max(0x10000);
                                            borrow.alloc_aligned(sz, 0x1000)?
                                        }
                                    } else {
                                        let sz = arg_as_u64(args, 2).max(0x1000);
                                        borrow.alloc_aligned(sz, 16)?
                                    }
                                } else {
                                    image_base
                                };
                                GuestCallValue::Pointer(Some(GuestAddress {
                                    address_space: mod_name.clone(),
                                    byte_offset: address as i64,
                                }))
                            } else if sym_clone == "GetVersion" {
                                GuestCallValue::Int32(0x0565_0004)
                            } else {
                                GuestCallValue::Int32(0)
                            };
                            Ok(GuestCallResult::Value(val))
                        },
                    ),
                };
                let trap = table.bind(&mut memory, host)?;
                trap_addresses.insert(trap);
                trap_by_slot.insert(import.slot_rva, trap);
            }

            let resolve = |import: &MappedImport| -> Result<u64, String> {
                trap_by_slot
                    .get(&import.slot_rva)
                    .copied()
                    .ok_or_else(|| format!("unbound import {}", import.library))
            };
            bind_imports_mapped(&mut image, &mapped.file, &mapped.imports, &resolve)?;
        }

        // Map the IAT-patched PE image at its real base in SparseGuestMemory.
        map_rw(
            &mut memory,
            image_base,
            image_len,
            GuestPermissions::ReadWriteExecute,
            "pe-image",
            Some(image),
        )?;

        // 2. Populate REAL `game_import_t` in guest memory (zero NULL function pointers!).
        let import_table_addr = {
            let mut st = import_state.borrow_mut();
            match edition {
                EmulatedQ2Edition::ClassicApi3 => {
                    st.alloc_aligned(CLASSIC_Q2_IMPORT_BYTES as u64, 16)?
                }
                EmulatedQ2Edition::RereleaseApi2023 => {
                    let imp = rerelease_game_imports();
                    let names: Vec<&str> = imp.iter().map(|e| e.name).collect();
                    let layout = rerelease_import_table_layout("game", &names);
                    st.alloc_aligned(layout.byte_length as u64, 16)?
                }
            }
        };

        let rerelease_export_layout = match edition {
            EmulatedQ2Edition::ClassicApi3 => {
                let mut table_bytes = vec![0u8; CLASSIC_Q2_IMPORT_BYTES];
                for (index, imp) in classic_q2_imports().into_iter().enumerate() {
                    let cb =
                        make_q2_import_callback(imp.name, imp.signature, Rc::clone(&import_state));
                    let trap = table.bind(&mut memory, cb)?;
                    trap_addresses.insert(trap);
                    let off = index * 4;
                    table_bytes[off..off + 4].copy_from_slice(&(trap as u32).to_le_bytes());
                }
                X87Memory::write(&mut memory, import_table_addr, &table_bytes)
                    .map_err(|e| e.to_string())?;
                None
            }
            EmulatedQ2Edition::RereleaseApi2023 => {
                let imp_entries = rerelease_game_imports();
                let imp_names: Vec<&str> = imp_entries.iter().map(|e| e.name).collect();
                let imp_layout = rerelease_import_table_layout("game", &imp_names);
                let mut table_bytes = vec![0u8; imp_layout.byte_length];
                // tick_rate = 40, frame_time_s = 0.025, frame_time_ms = 25
                table_bytes[0..4].copy_from_slice(&40u32.to_le_bytes());
                table_bytes[4..8].copy_from_slice(&0.025f32.to_le_bytes());
                table_bytes[8..12].copy_from_slice(&25u32.to_le_bytes());
                for entry in &imp_entries {
                    let sig = rerelease_sig_to_call_sig(&entry.signature);
                    let cb = make_q2_import_callback(entry.name, sig, Rc::clone(&import_state));
                    let trap = table.bind(&mut memory, cb)?;
                    trap_addresses.insert(trap);
                    let off = rerelease_field_offset(&imp_layout, entry.name)?;
                    table_bytes[off..off + 8].copy_from_slice(&trap.to_le_bytes());
                }
                X87Memory::write(&mut memory, import_table_addr, &table_bytes)
                    .map_err(|e| e.to_string())?;

                let exp_entries = rerelease_game_exports();
                let exp_names: Vec<&str> = exp_entries.iter().map(|e| e.name).collect();
                Some(rerelease_export_table_layout("game", &exp_names))
            }
        };

        let mut exports = Vec::new();
        for export in &mapped.exports {
            if let (ExportSymbol::Name { name, .. }, ExportTarget::Address(rva)) =
                (&export.symbol, &export.target)
            {
                exports.push((name.clone(), image_base + *rva));
            }
        }

        let runner = GuestCallRunner::new(
            module.to_string(),
            pointer_bytes as i64,
            return_address,
            table,
            None,
        )?;

        let mut state = create_guest_processor_state(ProcessorInitialState {
            architecture: if edition == EmulatedQ2Edition::ClassicApi3 {
                Architecture::I386
            } else {
                Architecture::X86_64
            },
            instruction_pointer: 0,
            stack_pointer: stack_top,
            flags: 2,
            x87_control_word: 0x037f,
            mxcsr: 0x1f80,
            mxcsr_mask: 0xffff,
        })
        .map_err(|e| format!("Guest processor state failed: {e:?}"))?;

        // Seed minimal TEB/TLS (FS on i386, GS on x86-64).
        let tls_array = teb_base + 0x1000;
        let mut teb_page = vec![0u8; 0x2000];
        if edition == EmulatedQ2Edition::ClassicApi3 {
            teb_page[0x04..0x08].copy_from_slice(&(stack_top as u32).to_le_bytes());
            teb_page[0x08..0x0c].copy_from_slice(&(stack_base as u32).to_le_bytes());
            teb_page[0x18..0x1c].copy_from_slice(&(teb_base as u32).to_le_bytes());
            teb_page[0x2c..0x30].copy_from_slice(&(tls_array as u32).to_le_bytes());
            state.segments.fs = Segment {
                selector: 0x3b,
                base: teb_base,
                limit: 0xfff,
            };
        } else {
            teb_page[0x08..0x10].copy_from_slice(&stack_top.to_le_bytes());
            teb_page[0x10..0x18].copy_from_slice(&stack_base.to_le_bytes());
            teb_page[0x30..0x38].copy_from_slice(&teb_base.to_le_bytes());
            teb_page[0x58..0x60].copy_from_slice(&tls_array.to_le_bytes());
            state.segments.gs = Segment {
                selector: 0x2b,
                base: teb_base,
                limit: 0xfff,
            };
        }
        X87Memory::write(&mut memory, teb_base, &teb_page).map_err(|e| e.to_string())?;

        let mut host = Self {
            edition,
            module: module.to_string(),
            image_base,
            memory,
            runner,
            state,
            i386_cpu: I386Cpu::new(false),
            x64_cache: Some(DecodeCache::new()),
            trap_addresses,
            exports,
            entry_point: mapped.entry_point,
            import_table_addr,
            export_table_addr: None,
            rerelease_export_layout,
            import_state,
            scratch_base,
            scratch_cursor: scratch_base,
            scratch_limit: scratch_base + scratch_len as u64,
            instruction_budget,
            frames: 0,
        };

        host.run_dll_main()?;
        let export_table = host.bind_game_api()?;
        host.export_table_addr = Some(export_table);
        Ok(host)
    }

    pub fn edition(&self) -> EmulatedQ2Edition {
        self.edition
    }

    pub fn image_base(&self) -> u64 {
        self.image_base
    }

    pub fn import_table_address(&self) -> u64 {
        self.import_table_addr
    }

    /// Read arbitrary guest bytes from sparse memory.
    pub fn read_bytes(&self, address: u64, len: usize) -> Result<Vec<u8>, String> {
        X87Memory::copy(&self.memory, address, len).map_err(|e| e.to_string())
    }

    pub fn export_table_address(&self) -> Option<u64> {
        self.export_table_addr
    }

    pub fn instructions_executed(&self) -> u64 {
        self.runner.instructions_executed()
    }

    pub fn frames_completed(&self) -> u64 {
        self.frames
    }

    pub fn import_calls(&self) -> Vec<String> {
        self.import_state.borrow().import_calls.clone()
    }

    pub fn logs(&self) -> Vec<String> {
        self.import_state.borrow().logs.clone()
    }

    /// Read a guest u32 from sparse memory.
    pub fn read_u32(&self, address: u64) -> Result<u32, String> {
        let b = X87Memory::copy(&self.memory, address, 4).map_err(|e| e.to_string())?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    /// Read a guest u64 from sparse memory.
    pub fn read_u64(&self, address: u64) -> Result<u64, String> {
        let b = X87Memory::copy(&self.memory, address, 8).map_err(|e| e.to_string())?;
        Ok(u64::from_le_bytes([
            b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7],
        ]))
    }

    /// Compute the authentic `ge->edicts + slot * ge->edict_size` address inside
    /// guest memory (NEVER a scratch buffer!).
    pub fn edict_address(&self, slot: i32) -> Result<u64, String> {
        let table = self
            .export_table_addr
            .ok_or_else(|| "GetGameAPI must succeed before resolving edicts".to_string())?;
        if slot < 0 {
            return Err(format!("negative edict slot {slot}"));
        }
        let (edicts_base, edict_size, max_edicts) = match self.edition {
            EmulatedQ2Edition::ClassicApi3 => {
                let base = self.read_u32(table + EDICT_EXPORT_BASE_OFFSET)? as u64;
                let size = self.read_u32(table + EDICT_EXPORT_STRIDE_OFFSET)? as u64;
                let max = self.read_u32(table + EDICT_EXPORT_CAPACITY_OFFSET)?;
                (base, size, max)
            }
            EmulatedQ2Edition::RereleaseApi2023 => {
                let layout = self
                    .rerelease_export_layout
                    .as_ref()
                    .ok_or_else(|| "missing rerelease export layout".to_string())?;
                let base =
                    self.read_u64(table + rerelease_field_offset(layout, "edicts")? as u64)?;
                let size =
                    self.read_u64(table + rerelease_field_offset(layout, "edict_size")? as u64)?;
                let max =
                    self.read_u32(table + rerelease_field_offset(layout, "max_edicts")? as u64)?;
                (base, size, max)
            }
        };
        if edicts_base == 0 || edict_size == 0 {
            return Err(format!(
                "game_export_t edicts table uninitialized (edicts={edicts_base:#x}, edict_size={edict_size})"
            ));
        }
        if (slot as u32) >= max_edicts {
            return Err(format!(
                "edict slot {slot} exceeds game_export_t.max_edicts ({max_edicts})"
            ));
        }
        edicts_base
            .checked_add((slot as u64).saturating_mul(edict_size))
            .ok_or_else(|| "edict address overflow".to_string())
    }

    /// Current `(num_edicts, max_edicts)` reported by `game_export_t`.
    pub fn edict_counts(&self) -> Result<(u32, u32), String> {
        let table = self
            .export_table_addr
            .ok_or_else(|| "GetGameAPI must succeed first".to_string())?;
        match self.edition {
            EmulatedQ2Edition::ClassicApi3 => Ok((
                self.read_u32(table + EDICT_EXPORT_COUNT_OFFSET)?,
                self.read_u32(table + EDICT_EXPORT_CAPACITY_OFFSET)?,
            )),
            EmulatedQ2Edition::RereleaseApi2023 => {
                let layout = self
                    .rerelease_export_layout
                    .as_ref()
                    .ok_or_else(|| "missing rerelease export layout".to_string())?;
                Ok((
                    self.read_u32(table + rerelease_field_offset(layout, "num_edicts")? as u64)?,
                    self.read_u32(table + rerelease_field_offset(layout, "max_edicts")? as u64)?,
                ))
            }
        }
    }

    fn alloc_scratch(&mut self, len: usize) -> Result<u64, String> {
        let aligned = (len as u64 + 15) & !15;
        if self.scratch_cursor + aligned > self.scratch_limit {
            self.scratch_cursor = self.scratch_base;
        }
        let addr = self.scratch_cursor;
        self.scratch_cursor += aligned;
        Ok(addr)
    }

    fn write_scratch_cstring(&mut self, value: &str) -> Result<GuestAddress, String> {
        let mut bytes = value.as_bytes().to_vec();
        bytes.push(0);
        let addr = self.alloc_scratch(bytes.len())?;
        X87Memory::write(&mut self.memory, addr, &bytes)
            .map_err(|e| format!("scratch string write failed: {e}"))?;
        Ok(GuestAddress {
            address_space: self.module.clone(),
            byte_offset: addr as i64,
        })
    }

    fn drive(
        &mut self,
        target: u64,
        signature: GuestCallSignature,
        arguments: Vec<GuestCallValue>,
    ) -> Result<GuestCallResult, String> {
        let request = GuestCallRequest {
            module: self.module.clone(),
            target,
            signature,
            arguments,
            instruction_budget: self.instruction_budget,
        };
        let traps = self.trap_addresses.clone();
        match self.edition {
            EmulatedQ2Edition::ClassicApi3 => {
                let numeric = X86NumericTransport;
                let cpu = &mut self.i386_cpu;
                let mut run = move |state: &mut ProcessorState,
                                    budget: u64,
                                    return_address: u64,
                                    memory: &mut dyn X87Memory|
                      -> GuestExecutionStop {
                    let exec = cpu.run(
                        state,
                        budget,
                        Some(return_address),
                        memory,
                        &numeric,
                        Some(&|addr: u64| traps.contains(&addr)),
                    );
                    execution_to_stop(exec)
                };
                self.runner
                    .invoke(&mut self.state, &mut self.memory, &mut run, request)
            }
            EmulatedQ2Edition::RereleaseApi2023 => {
                let cache_slot = Rc::new(RefCell::new(self.x64_cache.take().unwrap_or_default()));
                let cache_for_run = Rc::clone(&cache_slot);
                let predicate: Rc<dyn Fn(u64) -> bool> =
                    Rc::new(move |addr: u64| traps.contains(&addr));
                let mut run = move |state: &mut ProcessorState,
                                    budget: u64,
                                    return_address: u64,
                                    memory: &mut dyn X87Memory|
                      -> GuestExecutionStop {
                    let cache = std::mem::take(&mut *cache_for_run.borrow_mut());
                    let mut cpu =
                        X64Cpu::with_host_call_and_cache(state, Rc::clone(&predicate), cache);
                    let stop = cpu.run(budget, Some(return_address), memory);
                    *cache_for_run.borrow_mut() = cpu.into_cache();
                    stop
                };
                let res = self
                    .runner
                    .invoke(&mut self.state, &mut self.memory, &mut run, request);
                self.x64_cache = Some(std::mem::take(&mut *cache_slot.borrow_mut()));
                res
            }
        }
    }

    fn run_dll_main(&mut self) -> Result<(), String> {
        let Some(entry) = self.entry_point else {
            return Ok(());
        };
        let signature = match self.edition {
            EmulatedQ2Edition::ClassicApi3 => stdcall_signature(
                vec![
                    GuestStorage::Pointer,
                    GuestStorage::Int32,
                    GuestStorage::Pointer,
                ],
                Some(GuestStorage::Int32),
            ),
            EmulatedQ2Edition::RereleaseApi2023 => win64_signature(
                vec![
                    GuestStorage::Pointer,
                    GuestStorage::Uint32,
                    GuestStorage::Pointer,
                ],
                Some(GuestStorage::Int32),
            ),
        };
        let result = self.drive(
            entry,
            signature,
            vec![
                GuestCallValue::Pointer(Some(GuestAddress {
                    address_space: self.module.clone(),
                    byte_offset: self.image_base as i64,
                })),
                match self.edition {
                    EmulatedQ2Edition::ClassicApi3 => GuestCallValue::Int32(1),
                    EmulatedQ2Edition::RereleaseApi2023 => GuestCallValue::Uint32(1),
                },
                GuestCallValue::Pointer(None),
            ],
        )?;
        if matches!(result, GuestCallResult::Value(GuestCallValue::Int32(0))) {
            return Err("DllMain returned FALSE on DLL_PROCESS_ATTACH".to_string());
        }
        Ok(())
    }

    fn bind_game_api(&mut self) -> Result<u64, String> {
        let target = self
            .exports
            .iter()
            .find(|(name, _)| name == "GetGameAPI")
            .map(|(_, addr)| *addr)
            .ok_or_else(|| "Guest DLL does not export GetGameAPI".to_string())?;
        let signature = match self.edition {
            EmulatedQ2Edition::ClassicApi3 => {
                cdecl_signature(vec![GuestStorage::Pointer], Some(GuestStorage::Pointer))
            }
            EmulatedQ2Edition::RereleaseApi2023 => {
                win64_signature(vec![GuestStorage::Pointer], Some(GuestStorage::Pointer))
            }
        };
        let result = self.drive(
            target,
            signature,
            vec![GuestCallValue::Pointer(Some(GuestAddress {
                address_space: self.module.clone(),
                byte_offset: self.import_table_addr as i64,
            }))],
        )?;
        let GuestCallResult::Value(GuestCallValue::Pointer(Some(address))) = result else {
            return Err("GetGameAPI returned NULL".to_string());
        };
        let table = address.byte_offset as u64;
        let version = self.read_u32(table)? as i32;
        let expected = match self.edition {
            EmulatedQ2Edition::ClassicApi3 => CLASSIC_API_VERSION,
            EmulatedQ2Edition::RereleaseApi2023 => RERELEASE_API_VERSION,
        };
        if version != expected {
            return Err(format!(
                "GetGameAPI returned API version {version}, expected {expected}"
            ));
        }
        // Validate export table is readable.
        let check_len = match self.edition {
            EmulatedQ2Edition::ClassicApi3 => CLASSIC_Q2_EXPORT_BYTES,
            EmulatedQ2Edition::RereleaseApi2023 => self
                .rerelease_export_layout
                .as_ref()
                .map(|l| l.byte_length)
                .unwrap_or(256),
        };
        X87Memory::copy(&self.memory, table, check_len)
            .map_err(|e| format!("game_export_t unreadable: {e}"))?;
        Ok(table)
    }

    fn resolve_export_fn(&self, name: &str) -> Result<u64, String> {
        let table = self
            .export_table_addr
            .ok_or_else(|| "GetGameAPI must run before export calls".to_string())?;
        let ptr = match self.edition {
            EmulatedQ2Edition::ClassicApi3 => {
                let offset = classic_q2_exports()
                    .into_iter()
                    .find(|(n, _)| *n == name)
                    .map(|(_, e)| e.offset as u64)
                    .ok_or_else(|| format!("Unknown Classic Q2 export {name}"))?;
                self.read_u32(table + offset)? as u64
            }
            EmulatedQ2Edition::RereleaseApi2023 => {
                let layout = self
                    .rerelease_export_layout
                    .as_ref()
                    .ok_or_else(|| "missing rerelease export layout".to_string())?;
                let offset = rerelease_field_offset(layout, name)? as u64;
                self.read_u64(table + offset)?
            }
        };
        if ptr == 0 {
            return Err(format!("Null Q2 game export {name}"));
        }
        Ok(ptr)
    }

    /// Invoke `PreInit` (Rerelease only) + `Init`.
    pub fn init(&mut self) -> Result<(), String> {
        if self.edition == EmulatedQ2Edition::RereleaseApi2023 {
            if let Ok(pre_init) = self.resolve_export_fn("PreInit") {
                self.drive(pre_init, win64_signature(vec![], None), vec![])?;
            }
        }
        let target = self.resolve_export_fn("Init")?;
        let sig = match self.edition {
            EmulatedQ2Edition::ClassicApi3 => cdecl_signature(vec![], None),
            EmulatedQ2Edition::RereleaseApi2023 => win64_signature(vec![], None),
        };
        self.drive(target, sig, vec![])?;
        Ok(())
    }

    /// Invoke `SpawnEntities(mapname, entstring, spawnpoint)`.
    pub fn spawn_entities(
        &mut self,
        map: &str,
        entities: &str,
        spawnpoint: &str,
    ) -> Result<(), String> {
        let target = self.resolve_export_fn("SpawnEntities")?;
        let map_ptr = self.write_scratch_cstring(map)?;
        let ent_ptr = self.write_scratch_cstring(entities)?;
        let sp_ptr = self.write_scratch_cstring(spawnpoint)?;
        let params = vec![
            GuestStorage::Pointer,
            GuestStorage::Pointer,
            GuestStorage::Pointer,
        ];
        let sig = match self.edition {
            EmulatedQ2Edition::ClassicApi3 => cdecl_signature(params, None),
            EmulatedQ2Edition::RereleaseApi2023 => win64_signature(params, None),
        };
        self.drive(
            target,
            sig,
            vec![
                GuestCallValue::Pointer(Some(map_ptr)),
                GuestCallValue::Pointer(Some(ent_ptr)),
                GuestCallValue::Pointer(Some(sp_ptr)),
            ],
        )?;
        Ok(())
    }

    /// Invoke one game tick (`RunFrame()` on Classic; `RunFrame(true)` + `PrepFrame()` on Rerelease).
    pub fn run_frame(&mut self) -> Result<(), String> {
        self.import_state.borrow_mut().server_frame = self.frames as u32;
        let target = self.resolve_export_fn("RunFrame")?;
        match self.edition {
            EmulatedQ2Edition::ClassicApi3 => {
                self.drive(target, cdecl_signature(vec![], None), vec![])?;
            }
            EmulatedQ2Edition::RereleaseApi2023 => {
                self.drive(
                    target,
                    win64_signature(vec![GuestStorage::Uint8], None),
                    vec![GuestCallValue::Uint32(1)],
                )?;
                if let Ok(prep) = self.resolve_export_fn("PrepFrame") {
                    self.drive(prep, win64_signature(vec![], None), vec![])?;
                }
            }
        }
        self.frames += 1;
        Ok(())
    }

    /// Invoke `ClientConnect` passing the real `ge->edicts + slot * ge->edict_size`.
    pub fn client_connect(&mut self, slot: i32, userinfo: &str) -> Result<bool, String> {
        let target = self.resolve_export_fn("ClientConnect")?;
        let edict = self.edict_address(slot)?;
        let info_ptr = self.write_scratch_cstring(userinfo)?;
        let edict_val = GuestCallValue::Pointer(Some(GuestAddress {
            address_space: self.module.clone(),
            byte_offset: edict as i64,
        }));
        let res = match self.edition {
            EmulatedQ2Edition::ClassicApi3 => self.drive(
                target,
                cdecl_signature(
                    vec![GuestStorage::Pointer, GuestStorage::Pointer],
                    Some(GuestStorage::Int32),
                ),
                vec![edict_val, GuestCallValue::Pointer(Some(info_ptr))],
            )?,
            EmulatedQ2Edition::RereleaseApi2023 => {
                let social = self.write_scratch_cstring("")?;
                self.drive(
                    target,
                    win64_signature(
                        vec![
                            GuestStorage::Pointer,
                            GuestStorage::Pointer,
                            GuestStorage::Pointer,
                            GuestStorage::Uint8,
                        ],
                        Some(GuestStorage::Uint8),
                    ),
                    vec![
                        edict_val,
                        GuestCallValue::Pointer(Some(info_ptr)),
                        GuestCallValue::Pointer(Some(social)),
                        GuestCallValue::Uint32(0),
                    ],
                )?
            }
        };
        Ok(match res {
            GuestCallResult::Value(GuestCallValue::Int32(v)) => v != 0,
            GuestCallResult::Value(GuestCallValue::Uint32(v)) => (v & 0xff) != 0,
            _ => false,
        })
    }

    /// Invoke `ClientBegin` passing the real `ge->edicts + slot * ge->edict_size`.
    pub fn client_begin(&mut self, slot: i32) -> Result<(), String> {
        let target = self.resolve_export_fn("ClientBegin")?;
        let edict = self.edict_address(slot)?;
        let sig = match self.edition {
            EmulatedQ2Edition::ClassicApi3 => cdecl_signature(vec![GuestStorage::Pointer], None),
            EmulatedQ2Edition::RereleaseApi2023 => {
                win64_signature(vec![GuestStorage::Pointer], None)
            }
        };
        self.drive(
            target,
            sig,
            vec![GuestCallValue::Pointer(Some(GuestAddress {
                address_space: self.module.clone(),
                byte_offset: edict as i64,
            }))],
        )?;
        Ok(())
    }

    /// Invoke `ClientDisconnect` passing the real `ge->edicts + slot * ge->edict_size`.
    pub fn client_disconnect(&mut self, slot: i32) -> Result<(), String> {
        let target = self.resolve_export_fn("ClientDisconnect")?;
        let edict = self.edict_address(slot)?;
        let sig = match self.edition {
            EmulatedQ2Edition::ClassicApi3 => cdecl_signature(vec![GuestStorage::Pointer], None),
            EmulatedQ2Edition::RereleaseApi2023 => {
                win64_signature(vec![GuestStorage::Pointer], None)
            }
        };
        self.drive(
            target,
            sig,
            vec![GuestCallValue::Pointer(Some(GuestAddress {
                address_space: self.module.clone(),
                byte_offset: edict as i64,
            }))],
        )?;
        Ok(())
    }

    /// Invoke `Shutdown`.
    pub fn shutdown(&mut self) -> Result<(), String> {
        let target = self.resolve_export_fn("Shutdown")?;
        let sig = match self.edition {
            EmulatedQ2Edition::ClassicApi3 => cdecl_signature(vec![], None),
            EmulatedQ2Edition::RereleaseApi2023 => win64_signature(vec![], None),
        };
        self.drive(target, sig, vec![])?;
        Ok(())
    }
}
