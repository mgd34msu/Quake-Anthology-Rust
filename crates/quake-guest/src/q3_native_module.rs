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

use quake_contracts::execution::{GuestCallResult, GuestCallValue, GuestStorage, GuestValueLayout};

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
