// SPDX-License-Identifier: GPL-2.0-or-later
//! Native Q3 module entry + version gates.
//! Port of `src/compat/q3/native/module.ts` (`QuakeLiveGameModule`,
//! `Quake3VmModule`): Quake Live `dllEntry` table interface (eleven
//! pointers, API 10) and official Q3 1.32 `dllEntry`/`vmMain`
//! interface (i386, command plus twelve 32-bit arguments,
//! int32 result) with `nativeQ3Signature` / `nativeQ3Export`
//! helpers and `invoke` / `call` dispatch over a runner seam.
//! `GetGameAPI` / `GetCGameAPI` / `GetUIAPI` version gates mirror
//! `RereleaseGuestModule::bindGame` / `bindCgame`
//! (`src/compat/q2/rerelease/module.ts`) and `qvmApi`
//! (`src/compat/qvm/module.ts`): an invoke error propagates first,
//! then the null-return check, then the version check. The Quake
//! Live `dllEntry` path checks version before the null table in
//! TS order. The manager validates in TS constructor order:
//! process mismatch, interface mismatch, missing export, then the
//! post-entry checks.
//!
//! NEEDS-LIB-REGISTRATION: add `pub mod q3_native_module;` to `lib.rs`.

use quake_contracts::execution::{
    GuestAddress, GuestCallResult, GuestCallValue, GuestStorage, GuestValueLayout,
};

use crate::abi_plan::{CallAbiKind, GuestCallSignature, I386Call};
use crate::exports::{ExportSymbol, ExportTarget, PeExport};

/// Runner seam (`GuestCallRunner.invoke`).
pub trait NativeQ3Invoke {
    fn invoke(
        &mut self,
        target: u64,
        signature: &GuestCallSignature,
        arguments: &[GuestCallValue],
    ) -> Result<GuestCallResult, String>;
}

/// Export names the QL interface rejects and requires.
pub const QL_ENTRY_POINTS: &[&str] = &["dllEntry"];
pub const QL_REJECTED_EXPORTS: &[&str] = &["vmMain", "GetGameAPI"];
pub const Q3_VM_ENTRY_POINTS: &[&str] = &["dllEntry", "vmMain"];

/// Quake Live export table slots (`g_public.h` order).
pub const QL_SLOT_SHUTDOWN: usize = 0;
pub const QL_SLOT_RUN_FRAME: usize = 1;
pub const QL_SLOT_REGISTER_CVARS: usize = 2;
pub const QL_SLOT_INIT_GAME: usize = 3;
pub const QL_SLOT_CONSOLE_COMMAND: usize = 4;
pub const QL_SLOT_CLIENT_BEGIN: usize = 5;
pub const QL_SLOT_CLIENT_COMMAND: usize = 6;
pub const QL_SLOT_CLIENT_THINK: usize = 7;
pub const QL_SLOT_CLIENT_CONNECT: usize = 8;
pub const QL_SLOT_USERINFO_CHANGED: usize = 9;
pub const QL_SLOT_CLIENT_DISCONNECT: usize = 10;
pub const QL_EXPORT_COUNT: usize = 11;

/// API generations (`dllEntry` version slot / `Get*API` return).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ApiGate {
    /// Quake Live game API (`QuakeLiveGameModule`).
    QuakeLiveGame,
    /// Official Q3 1.32 game API (modern).
    Q3GameModern,
    /// Official Q3 1.32 game API (legacy profile).
    Q3GameLegacy,
    /// Official Q3 cgame API (modern / legacy).
    Q3CgameModern,
    Q3CgameLegacy,
    /// Official Q3 UI API (modern / legacy).
    Q3UiModern,
    Q3UiLegacy,
    /// Q2 rerelease game API.
    Q2RereleaseGame,
    /// Q2 rerelease cgame API.
    Q2RereleaseCgame,
}

impl ApiGate {
    pub fn expected(self) -> i32 {
        match self {
            ApiGate::QuakeLiveGame => 10,
            ApiGate::Q3GameModern => 8,
            ApiGate::Q3GameLegacy => 7,
            ApiGate::Q3CgameModern => 4,
            ApiGate::Q3CgameLegacy => 3,
            ApiGate::Q3UiModern => 6,
            ApiGate::Q3UiLegacy => 4,
            ApiGate::Q2RereleaseGame => 2023,
            ApiGate::Q2RereleaseCgame => 2022,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            ApiGate::QuakeLiveGame => "Quake Live game API",
            ApiGate::Q3GameModern | ApiGate::Q3GameLegacy => "Q3 game API",
            ApiGate::Q3CgameModern | ApiGate::Q3CgameLegacy => "Q3 cgame API",
            ApiGate::Q3UiModern | ApiGate::Q3UiLegacy => "User Interface",
            ApiGate::Q2RereleaseGame => "Q2 rerelease game API",
            ApiGate::Q2RereleaseCgame => "Q2 rerelease cgame API",
        }
    }

    /// Version check after a `Get*API` pointer return.
    pub fn check(self, version: i32) -> Result<(), String> {
        if version != self.expected() {
            return match self {
                ApiGate::Q2RereleaseGame => Err("Q2 rerelease game API must be 2023".to_string()),
                ApiGate::Q2RereleaseCgame => Err("Q2 rerelease cgame API must be 2022".to_string()),
                _ => Err(format!("{} {} is unsupported; expected {}", self.name(), version, self.expected())),
            };
        }
        Ok(())
    }

    /// Null-return check before the version check.
    pub fn check_pointer(self, table: Option<u64>) -> Result<u64, String> {
        match (self, table) {
            (ApiGate::Q2RereleaseGame, None) => Err("GetGameAPI returned null".to_string()),
            (ApiGate::Q2RereleaseCgame, None) => Err("GetCGameAPI returned null".to_string()),
            (ApiGate::QuakeLiveGame, None) => Err("Quake Live dllEntry returned a null export table".to_string()),
            (_, None) => Err(format!("{} returned null", self.name())),
            (_, Some(address)) => Ok(address),
        }
    }
}

/// `nativeQ3Signature`: scalar parameters/result on a native ABI.
pub fn native_q3_signature(
    abi: CallAbiKind,
    parameters: &[GuestStorage],
    result: Option<GuestStorage>,
    variadic: bool,
) -> GuestCallSignature {
    GuestCallSignature {
        abi,
        parameters: parameters
            .iter()
            .map(|storage| GuestValueLayout::Scalar { storage: *storage })
            .collect(),
        result: result.map(|storage| GuestValueLayout::Scalar { storage }),
        variadic,
    }
}

/// Windows-i386 host ABI for native Q3 modules.
pub fn windows_i386_cdecl() -> CallAbiKind {
    CallAbiKind::WindowsI386 {
        call: I386Call::Cdecl,
    }
}

/// `nativeQ3Export`: named export with an address target.
pub fn native_q3_export(exports: &[PeExport], name: &str) -> Option<u64> {
    exports.iter().find_map(|entry| {
        if let ExportSymbol::Name { name: export_name, .. } = &entry.symbol {
            if export_name == name {
                if let ExportTarget::Address(address) = entry.target {
                    return Some(address);
                }
            }
        }
        None
    })
}

/// Quake Live constructor gate: the image must not use `vmMain` or
/// `GetGameAPI`.
pub fn check_ql_interface(has_vm_main: bool, has_get_game_api: bool) -> Result<(), String> {
    if has_vm_main || has_get_game_api {
        return Err("Module does not use the Quake Live table interface".to_string());
    }
    Ok(())
}

/// `dllEntry` presence gate.
pub fn require_dll_entry(entry: Option<u64>) -> Result<u64, String> {
    entry.ok_or_else(|| "Native module has no dllEntry export".to_string())
}

/// Official Q3 1.32 constructor gate: i386 plus both exports.
pub fn require_q3_vm_entries(
    pointer_bytes: i64,
    dll_entry: Option<u64>,
    vm_main: Option<u64>,
) -> Result<(u64, u64), String> {
    if pointer_bytes != 4 {
        return Err(
            "The Q3 1.32 native profile requires i386; later intptr_t profiles need their own declared ABI"
                .to_string(),
        );
    }
    match (dll_entry, vm_main) {
        (Some(entry), Some(main)) => Ok((entry, main)),
        _ => Err("Q3 1.32 native module requires dllEntry and vmMain exports".to_string()),
    }
}

/// Quake Live `ClientConnect` result cast.
pub fn client_connect_result(result: &GuestCallResult) -> Result<Option<u64>, String> {
    match result {
        GuestCallResult::Value(GuestCallValue::Pointer(value)) => Ok(value.as_ref().map(|address| address.byte_offset as u64)),
        _ => Err("Quake Live ClientConnect returned the wrong ABI type".to_string()),
    }
}

/// Quake Live `ConsoleCommand` result cast.
pub fn console_command_result(result: &GuestCallResult) -> Result<bool, String> {
    match result {
        GuestCallResult::Value(GuestCallValue::Int32(value)) => Ok(*value != 0),
        _ => Err("Quake Live ConsoleCommand returned the wrong ABI type".to_string()),
    }
}

/// Q3 `vmMain` result cast.
pub fn vm_main_result(result: &GuestCallResult) -> Result<i32, String> {
    match result {
        GuestCallResult::Value(GuestCallValue::Int32(value)) => Ok(*value),
        _ => Err("Q3 vmMain returned the wrong ABI type".to_string()),
    }
}

/// `vmMain` request: command plus twelve padded int32 arguments.
pub fn vm_main_request(command: i32, arguments: &[i32]) -> Result<Vec<GuestCallValue>, String> {
    if arguments.len() > 12 {
        return Err("Q3 vmMain accepts at most twelve arguments".to_string());
    }
    let mut values = vec![GuestCallValue::Int32(command)];
    values.extend(arguments.iter().map(|argument| GuestCallValue::Int32(*argument)));
    while values.len() < 13 {
        values.push(GuestCallValue::Int32(0));
    }
    Ok(values)
}

/// `vmMain` call signature: thirteen int32 parameters, int32 result.
pub fn vm_main_signature(abi: CallAbiKind) -> GuestCallSignature {
    native_q3_signature(abi, &vec![GuestStorage::Int32; 13], Some(GuestStorage::Int32), false)
}

/// `vmMain` synchronous call through the runner seam.
pub fn vm_main_call(
    invoke: &mut dyn NativeQ3Invoke,
    abi: CallAbiKind,
    vm_main: u64,
    command: i32,
    arguments: &[i32],
) -> Result<i32, String> {
    let signature = vm_main_signature(abi);
    let values = vm_main_request(command, arguments)?;
    let result = invoke.invoke(vm_main, &signature, &values)?;
    vm_main_result(&result)
}

/// Export slot address check: the slot must be in range and nonzero.
pub fn check_slot(slot: usize, slot_address: Option<u64>) -> Result<u64, String> {
    if slot >= QL_EXPORT_COUNT {
        return Err(format!("Missing Quake Live export slot {slot}"));
    }
    slot_address.ok_or_else(|| format!("Missing Quake Live export slot {slot}"))
}

/// QL export table extent (`memory.check(table, 11 * pointerBytes)`).
pub fn ql_table_bytes(pointer_bytes: i64) -> usize {
    QL_EXPORT_COUNT * pointer_bytes as usize
}

// -----------------------------------------------------------------
// LIVE CLASSES: `QuakeLiveGameModule` / `Quake3VmModule`
// (`module.ts`) over the existing `NativeQ3Invoke` runner seam
// (implemented over `GuestCallRunner::invoke`) and a mapped
// memory seam. The constructor invokes `dllEntry`, gates the
// API version, and retains the export table; methods dispatch
// through the table / `vmMain` exactly as in TS.
// -----------------------------------------------------------------

/// Mapped guest memory seam for the live classes
/// (`MappedGuestMemory` in `module.ts`): `allocate` / `offset` /
/// `readInt32` / `readPointer` / `check` / `unmap`.
pub trait QlGuestMemory {
    fn address_space(&self) -> &str;
    fn pointer_bytes(&self) -> i64;
    fn allocate(&mut self, byte_length: usize, alignment: u64, label: &str) -> u64;
    fn offset(&self, base: u64, delta: u64) -> u64;
    fn read_int32(&self, address: u64) -> i32;
    fn read_pointer(&self, address: u64) -> Option<u64>;
    fn check(&self, address: u64, byte_length: usize, access: &str) -> Result<(), String>;
    fn unmap(&mut self, address: u64, byte_length: usize);
}

fn guest_pointer(space: &str, offset: u64) -> GuestCallValue {
    GuestCallValue::Pointer(Some(GuestAddress {
        address_space: space.to_string(),
        byte_offset: offset as i64,
    }))
}

fn int32_value(value: i32) -> GuestCallValue {
    GuestCallValue::Int32(value)
}

/// Quake Live game module: eleven-pointer `dllEntry` table,
/// API 10 (`QuakeLiveGameModule` in `module.ts`).
pub struct QuakeLiveGameModule<I: NativeQ3Invoke, M: QlGuestMemory> {
    invoker: I,
    memory: M,
    abi: CallAbiKind,
    exports: u64,
    pub api_version: i32,
    pointer_bytes: i64,
    space: String,
}

impl<I: NativeQ3Invoke, M: QlGuestMemory> QuakeLiveGameModule<I, M> {
    /// Constructor: process/interface gates, `dllEntry` entry
    /// with `(output, imports, version)`, version gate before the
    /// null-table gate, table extent check, then unmap output.
    pub fn new(
        mut invoker: I,
        mut memory: M,
        exports: &[PeExport],
        imports: u64,
        imports_space: &str,
        abi: CallAbiKind,
    ) -> Result<Self, String> {
        if memory.address_space() != imports_space {
            return Err("Native game imports belong to another guest process".to_string());
        }
        check_ql_interface(
            native_q3_export(exports, "vmMain").is_some(),
            native_q3_export(exports, "GetGameAPI").is_some(),
        )?;
        let entry = require_dll_entry(native_q3_export(exports, "dllEntry"))?;
        let pointer_bytes = memory.pointer_bytes();
        let space = memory.address_space().to_string();
        let output = memory.allocate((pointer_bytes + 4) as usize, 8, "QL dllEntry output");
        let version = memory.offset(output, pointer_bytes as u64);
        let signature = native_q3_signature(
            abi,
            &[GuestStorage::Pointer, GuestStorage::Pointer, GuestStorage::Pointer],
            None,
            false,
        );
        invoker.invoke(
            entry,
            &signature,
            &[
                guest_pointer(&space, output),
                guest_pointer(&space, imports),
                guest_pointer(&space, version),
            ],
        )?;
        let api_version = memory.read_int32(version);
        ApiGate::QuakeLiveGame.check(api_version)?;
        let table = memory.read_pointer(output);
        let exports_table = ApiGate::QuakeLiveGame.check_pointer(table)?;
        memory.check(exports_table, ql_table_bytes(pointer_bytes), "read")?;
        memory.unmap(output, (pointer_bytes + 4) as usize);
        Ok(Self {
            invoker,
            memory,
            abi,
            exports: exports_table,
            api_version,
            pointer_bytes,
            space,
        })
    }

    /// Guest address space this module's pointers use.
    pub fn address_space(&self) -> &str {
        &self.space
    }

    fn invoke(
        &mut self,
        target: u64,
        parameters: &[GuestStorage],
        result: Option<GuestStorage>,
        arguments: &[GuestCallValue],
    ) -> Result<GuestCallResult, String> {
        let signature = native_q3_signature(self.abi, parameters, result, false);
        self.invoker.invoke(target, &signature, arguments)
    }

    /// Export-table slot dispatch (`call(slot, ...)` in TS).
    fn call_slot(
        &mut self,
        slot: usize,
        parameters: &[GuestStorage],
        result: Option<GuestStorage>,
        arguments: &[GuestCallValue],
    ) -> Result<GuestCallResult, String> {
        let slot_address = self.memory.offset(
            self.exports,
            (slot as i64 * self.pointer_bytes) as u64,
        );
        let target = check_slot(slot, self.memory.read_pointer(slot_address))?;
        self.memory.check(target, 1, "execute")?;
        self.invoke(target, parameters, result, arguments)
    }

    pub fn register_cvars(&mut self) -> Result<(), String> {
        self.call_slot(QL_SLOT_REGISTER_CVARS, &[], None, &[])?;
        Ok(())
    }

    pub fn initialize(&mut self, level_time: i32, random_seed: i32, restart: bool) -> Result<(), String> {
        self.call_slot(
            QL_SLOT_INIT_GAME,
            &[GuestStorage::Int32, GuestStorage::Int32, GuestStorage::Int32],
            None,
            &[int32_value(level_time), int32_value(random_seed), int32_value(i32::from(restart))],
        )?;
        Ok(())
    }

    pub fn shutdown(&mut self, restart: bool) -> Result<(), String> {
        self.call_slot(
            QL_SLOT_SHUTDOWN,
            &[GuestStorage::Int32],
            None,
            &[int32_value(i32::from(restart))],
        )?;
        Ok(())
    }

    pub fn run_frame(&mut self, time: i32) -> Result<(), String> {
        self.call_slot(QL_SLOT_RUN_FRAME, &[GuestStorage::Int32], None, &[int32_value(time)])?;
        Ok(())
    }

    pub fn console_command(&mut self) -> Result<bool, String> {
        let result = self.call_slot(QL_SLOT_CONSOLE_COMMAND, &[], Some(GuestStorage::Int32), &[])?;
        console_command_result(&result)
    }

    pub fn client_begin(&mut self, client: i32) -> Result<(), String> {
        self.call_slot(QL_SLOT_CLIENT_BEGIN, &[GuestStorage::Int32], None, &[int32_value(client)])?;
        Ok(())
    }

    pub fn client_command(&mut self, client: i32) -> Result<(), String> {
        self.call_slot(
            QL_SLOT_CLIENT_COMMAND,
            &[GuestStorage::Int32],
            None,
            &[int32_value(client)],
        )?;
        Ok(())
    }

    pub fn client_think(&mut self, client: i32) -> Result<(), String> {
        self.call_slot(QL_SLOT_CLIENT_THINK, &[GuestStorage::Int32], None, &[int32_value(client)])?;
        Ok(())
    }

    pub fn client_userinfo_changed(&mut self, client: i32) -> Result<(), String> {
        self.call_slot(
            QL_SLOT_USERINFO_CHANGED,
            &[GuestStorage::Int32],
            None,
            &[int32_value(client)],
        )?;
        Ok(())
    }

    pub fn client_disconnect(&mut self, client: i32) -> Result<(), String> {
        self.call_slot(
            QL_SLOT_CLIENT_DISCONNECT,
            &[GuestStorage::Int32],
            None,
            &[int32_value(client)],
        )?;
        Ok(())
    }

    pub fn client_connect(
        &mut self,
        client: i32,
        first_time: bool,
        is_bot: bool,
    ) -> Result<Option<u64>, String> {
        let result = self.call_slot(
            QL_SLOT_CLIENT_CONNECT,
            &[GuestStorage::Int32, GuestStorage::Int32, GuestStorage::Int32],
            Some(GuestStorage::Pointer),
            &[
                int32_value(client),
                int32_value(i32::from(first_time)),
                int32_value(i32::from(is_bot)),
            ],
        )?;
        client_connect_result(&result)
    }
}

/// Official Q3 1.32 native module: `dllEntry(syscall)` /
/// `vmMain(command, ...)` (`Quake3VmModule` in `module.ts`).
pub struct Quake3VmModule<I: NativeQ3Invoke> {
    invoker: I,
    abi: CallAbiKind,
    pub vm_main: u64,
    space: String,
}

impl<I: NativeQ3Invoke> Quake3VmModule<I> {
    /// Constructor: i386 plus `dllEntry` / `vmMain` gates, then
    /// the `dllEntry(syscall)` entry call. The syscall address
    /// uses the source variadic C ABI (`space`).
    pub fn new(
        mut invoker: I,
        exports: &[PeExport],
        syscall: u64,
        abi: CallAbiKind,
        pointer_bytes: i64,
        space: &str,
    ) -> Result<Self, String> {
        let (entry, main) = require_q3_vm_entries(
            pointer_bytes,
            native_q3_export(exports, "dllEntry"),
            native_q3_export(exports, "vmMain"),
        )?;
        let signature = native_q3_signature(abi, &[GuestStorage::Pointer], None, false);
        invoker.invoke(
            entry,
            &signature,
            &[GuestCallValue::Pointer(Some(GuestAddress {
                address_space: space.to_string(),
                byte_offset: syscall as i64,
            }))],
        )?;
        Ok(Self {
            invoker,
            abi,
            vm_main: main,
            space: space.to_string(),
        })
    }

    /// `vmMain` synchronous call: command plus up to twelve
    /// int32 arguments padded to thirteen, int32 result.
    pub fn call(&mut self, command: i32, arguments: &[i32]) -> Result<i32, String> {
        vm_main_call(&mut self.invoker, self.abi, self.vm_main, command, arguments)
    }

    /// Async entry point. The sync runner seam completes
    /// host traps inline, so this shares `call`; a future-
    /// callback executor remains the named remainder.
    pub fn call_async(&mut self, command: i32, arguments: &[i32]) -> Result<i32, String> {
        self.call(command, arguments)
    }

    /// Guest address space this module's pointers use.
    pub fn address_space(&self) -> &str {
        &self.space
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn export(name: &str, address: u64) -> PeExport {
        PeExport {
            symbol: ExportSymbol::Name { name: name.to_string(), version: None },
            target: ExportTarget::Address(address),
        }
    }

    struct Echo(i32);
    impl NativeQ3Invoke for Echo {
        fn invoke(
            &mut self,
            _target: u64,
            _signature: &GuestCallSignature,
            arguments: &[GuestCallValue],
        ) -> Result<GuestCallResult, String> {
            let sum: i32 = arguments
                .iter()
                .map(|value| match value {
                    GuestCallValue::Int32(value) => *value,
                    _ => 0,
                })
                .sum();
            Ok(GuestCallResult::Value(GuestCallValue::Int32(sum + self.0)))
        }
    }

    #[test]
    fn ql_interface_gate() {
        assert!(check_ql_interface(false, false).is_ok());
        assert_eq!(check_ql_interface(true, false).unwrap_err(), "Module does not use the Quake Live table interface");
        assert!(check_ql_interface(false, true).is_err());
        assert_eq!(require_dll_entry(None).unwrap_err(), "Native module has no dllEntry export");
        assert_eq!(require_dll_entry(Some(0x1000)).unwrap(), 0x1000);
        let exports = vec![export("dllEntry", 0x2000), export("GetGameAPI", 0x3000)];
        assert_eq!(native_q3_export(&exports, "dllEntry"), Some(0x2000));
        assert_eq!(native_q3_export(&exports, "vmMain"), None);
    }

    #[test]
    fn version_gates_reject() {
        assert!(ApiGate::QuakeLiveGame.check(10).is_ok());
        assert!(ApiGate::QuakeLiveGame.check(9).is_err());
        assert_eq!(
            ApiGate::Q2RereleaseGame.check(2022).unwrap_err(),
            "Q2 rerelease game API must be 2023"
        );
        assert!(ApiGate::Q2RereleaseGame.check(2023).is_ok());
        assert_eq!(ApiGate::Q2RereleaseCgame.check_pointer(None).unwrap_err(), "GetCGameAPI returned null");
        assert_eq!(ApiGate::Q2RereleaseGame.check_pointer(None).unwrap_err(), "GetGameAPI returned null");
        assert!(ApiGate::Q3GameModern.check(8).is_ok());
        assert!(ApiGate::Q3GameModern.check(7).is_err());
        assert!(ApiGate::Q3UiModern.check(6).is_ok());
        assert!(ApiGate::Q3UiModern.check(4).is_err());
        assert!(ApiGate::Q3UiLegacy.check(4).is_ok());
    }

    #[test]
    fn vm_main_shape_and_dispatch() {
        assert_eq!(require_q3_vm_entries(4, Some(1), Some(2)).unwrap(), (1, 2));
        assert!(require_q3_vm_entries(8, Some(1), Some(2)).is_err());
        assert!(require_q3_vm_entries(4, None, Some(2)).is_err());
        let values = vm_main_request(5, &[1, 2, 3]).unwrap();
        assert_eq!(values.len(), 13);
        assert_eq!(values[0], GuestCallValue::Int32(5));
        assert_eq!(values[4], GuestCallValue::Int32(0));
        assert!(vm_main_request(5, &[0; 13]).is_err());
        let signature = vm_main_signature(windows_i386_cdecl());
        assert_eq!(signature.parameters.len(), 13);
        let mut echo = Echo(100);
        let result = vm_main_call(&mut echo, windows_i386_cdecl(), 0x2000, 5, &[1, 2, 3]).unwrap();
        assert_eq!(result, 111);
        let bad = vec![GuestCallValue::Pointer(None)];
        assert!(vm_main_result(&GuestCallResult::Value(GuestCallValue::Pointer(None))).is_err());
        let _ = bad;
    }

    #[test]
    fn slot_and_result_casts() {
        assert_eq!(ql_table_bytes(4), 44);
        assert_eq!(check_slot(8, Some(0x4000)).unwrap(), 0x4000);
        assert_eq!(check_slot(8, None).unwrap_err(), "Missing Quake Live export slot 8");
        assert!(check_slot(11, Some(0x4000)).is_err());
        assert!(console_command_result(&GuestCallResult::Value(GuestCallValue::Int32(1))).unwrap());
        // TS `QuakeLiveGameModule.consoleCommand`: `return result.value !== 0`.
        assert!(!console_command_result(&GuestCallResult::Value(GuestCallValue::Int32(0))).unwrap());
        assert!(console_command_result(&GuestCallResult::Void).is_err());
        assert!(client_connect_result(&GuestCallResult::Value(GuestCallValue::Pointer(None))).unwrap().is_none());
        assert!(client_connect_result(&GuestCallResult::Value(GuestCallValue::Int32(1))).is_err());
    }
}
