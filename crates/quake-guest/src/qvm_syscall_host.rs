// SPDX-License-Identifier: GPL-2.0-or-later
//! QVM syscall host dispatch.
//! Port of `src/compat/qvm/syscalls.ts` (`classify`,
//! `qvmIntrinsicSyscall`, `createQvmSystemCall`,
//! `QvmUnboundSyscallError`, `rejectQvmSyscall`) and the
//! common traps of `src/compat/qvm/common-syscalls.ts`
//! (`qvmCommonSyscall`). Intrinsics execute here; every
//! engine-owned operation reaches the explicit host trait.

use crate::qvm_common::{check_args, QvmCalendar};
use crate::qvm_cvar_syscalls::{qvm_cvar_syscall, QvmCvarServices};
use crate::qvm_import::{decode_engine_import, AbiProfile, QvmRole};
use crate::qvm_math_syscalls::{qvm_math_syscall, QvmRole as MathRole};
use crate::qvm_memory::QvmMemory;
use crate::qvm_memory_syscalls::qvm_memory_syscall;
use crate::qvm_snap_vector::qvm_snap_vector_syscall;
use crate::qvm_vector_syscalls::qvm_vector_syscall;

/// Syscall host result: `None` means unhandled (another service owns
/// the trap); `Some(v)` is the guest-visible result word.
pub type HostResult = Result<Option<i32>, String>;

/// Unbound syscall fault (`QvmUnboundSyscallError`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QvmUnboundSyscallError {
    pub role: &'static str,
    pub code: i32,
}

impl std::fmt::Display for QvmUnboundSyscallError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Unbound {} QVM syscall {}", self.role, self.code)
    }
}

impl std::error::Error for QvmUnboundSyscallError {}

impl QvmUnboundSyscallError {
    pub fn message(&self) -> String {
        format!("Unbound {} QVM syscall {}", self.role, self.code)
    }
}

/// Rejecting host: every trap is unbound.
pub fn reject_syscall(role: QvmRole, code: i32) -> Result<i32, String> {
    Err(QvmUnboundSyscallError {
        role: role_name(role),
        code,
    }
    .message())
}

pub fn role_name(role: QvmRole) -> &'static str {
    match role {
        QvmRole::Qagame => "qagame",
        QvmRole::Cgame => "cgame",
        QvmRole::Ui => "ui",
    }
}

pub fn word_at(words: &[u8], index: usize) -> i32 {
    let offset = index * 4;
    i32::from_le_bytes(words[offset..offset + 4].try_into().unwrap())
}

pub fn float_at(words: &[u8], index: usize) -> f32 {
    f32::from_le_bytes(words[index * 4..index * 4 + 4].try_into().unwrap())
}

/// Legacy Q3 1.16n/1.17 game import decoder
/// (`src/compat/qvm/legacy-bot-abi.ts`): traps 0..40 admit the
/// modern table; bot traps use the legacy `botImports` map.
pub fn decode_legacy_game_import(word: i32) -> Option<i32> {
    if (0..=40).contains(&word) {
        return decode_engine_import(QvmRole::Qagame, word, AbiProfile::Q3Modern);
    }
    let admitted = matches!(
        word,
        200..=211
            | 303..=318
            | 400
            | 401
            | 406..=426
            | 500..=572
    );
    admitted.then_some(word)
}

/// Classify a raw trap word into an engine import, if admitted.
pub fn classify(role: QvmRole, abi_profile: AbiProfile, raw_word: i32) -> Option<i32> {
    if role == QvmRole::Qagame && abi_profile == AbiProfile::Legacy {
        return decode_legacy_game_import(raw_word);
    }
    decode_engine_import(role, raw_word, abi_profile)
}

/// Legacy ABI service gate from `createQvmSystemCall`.
pub fn legacy_supported(role: QvmRole, trap: i32) -> bool {
    matched_supported(role, trap)
}

fn matched_supported(role: QvmRole, trap: i32) -> bool {
    match role {
        QvmRole::Qagame => {
            (0..=40).contains(&trap)
                || (100..=106).contains(&trap)
                || trap == 110
                || trap == 111
                || decode_legacy_game_import(trap).is_some()
                || (402..=405).contains(&trap)
        }
        QvmRole::Cgame | QvmRole::Ui => {
            (0..=58).contains(&trap)
                || (100..=106).contains(&trap)
                || (role == QvmRole::Cgame && (trap == 107 || trap == 108))
                || (role == QvmRole::Ui && (trap == 110 || trap == 111))
        }
    }
}

fn math_role(role: QvmRole) -> MathRole {
    match role {
        QvmRole::Qagame => MathRole::Game,
        QvmRole::Cgame => MathRole::Cgame,
        QvmRole::Ui => MathRole::Ui,
    }
}

/// Libc and math traps executed by the engine itself
/// (`qvmIntrinsicSyscall`); `None` means another service owns it.
pub fn qvm_intrinsic_syscall(
    role: QvmRole,
    abi_profile: AbiProfile,
    words: &[u8],
    memory: &mut QvmMemory,
) -> Result<Option<i32>, String> {
    let source_role = if role == QvmRole::Qagame {
        MathRole::Game
    } else {
        math_role(role)
    };
    if let Some(result) = qvm_memory_syscall(memory, words)? {
        return Ok(Some(result));
    }
    let math_source = if abi_profile != AbiProfile::Q3Modern && role == QvmRole::Ui {
        MathRole::Game
    } else {
        source_role
    };
    if let Some(result) = qvm_math_syscall(math_source, words) {
        return Ok(Some(result));
    }
    if let Some(result) = qvm_vector_syscall(source_role, memory, words)? {
        return Ok(Some(result));
    }
    qvm_snap_vector_syscall(source_role, memory, words)
}

/// Engine-owned traps dispatched to the explicit host trait.
/// `words` is the live little-endian window: trap number first.
/// `None` returned by the host means the trap stays unbound and
/// the caller reports `QvmUnboundSyscallError`.
pub trait QvmSyscallHost {
    fn handle_syscall(
        &mut self,
        role: QvmRole,
        abi_profile: AbiProfile,
        classified: Option<i32>,
        raw_trap: i32,
        words: &[u8],
        memory: &mut QvmMemory,
        command_arguments: &[String],
    ) -> Result<Option<i32>, String>;
}

/// Full system call: legacy gate, intrinsics, then the host.
pub fn run_system_call(
    role: QvmRole,
    abi_profile: AbiProfile,
    host: &mut dyn QvmSyscallHost,
    words: &[u8],
    memory: &mut QvmMemory,
    command_arguments: &[String],
) -> Result<i32, String> {
    let trap = word_at(words, 0);
    if abi_profile != AbiProfile::Q3Modern && !legacy_supported(role, trap) {
        return Err(format!(
            "Legacy QVM ABI service {}/{} is not implemented",
            role_name(role),
            trap
        ));
    }
    if let Some(result) = qvm_intrinsic_syscall(role, abi_profile, words, memory)? {
        return Ok(result);
    }
    let classified = classify(role, abi_profile, trap);
    if let Some(result) = host.handle_syscall(
        role,
        abi_profile,
        classified,
        trap,
        words,
        memory,
        command_arguments,
    )? {
        return Ok(result);
    }
    reject_syscall(role, trap)
}

/// Common traps services need (`QvmCommonServices` in
/// `common-syscalls.ts`): cvar traps, print/error/milliseconds,
/// argc/argv/args, console-command timing and cgame commands.
pub trait QvmCommonServices {
    fn cvars(&mut self) -> &mut dyn QvmCvarServices {
        // Overridden by hosts that expose cvars; default has none.
        panic!("QvmCommonServices without cvars");
    }
    fn print(&mut self, text: &str);
    fn milliseconds(&self) -> i32;
    fn arguments(&self) -> Vec<String>;
    fn execute_now(&mut self, text: Option<&str>) -> Result<(), String>;
    fn insert_command(&mut self, text: &str);
    fn append_command(&mut self, text: &str);
    fn cgame_append(&mut self, text: &str);
    fn cgame_register(&mut self, name: &str);
    fn cgame_remove(&mut self, name: &str);
    fn cgame_reliable(&mut self, text: &str);
    fn real_time(
        &mut self,
        write_calendar: Option<&mut dyn FnMut(QvmCalendar)>,
    ) -> Result<i32, String> {
        let _ = write_calendar;
        Ok(0)
    }
}

/// `qvmCommonSyscall`: `None` means unhandled.
pub fn qvm_common_syscall(
    role: QvmRole,
    classified: Option<i32>,
    words: &[u8],
    memory: &mut QvmMemory,
    command_arguments: Option<&[String]>,
    services: &mut dyn QvmCommonServices,
) -> Result<Option<i32>, String> {
    let Some(code) = classified else {
        return Ok(None);
    };
    if role != QvmRole::Qagame && role != QvmRole::Cgame && role != QvmRole::Ui {
        return Ok(None);
    }
    let role_str = role_name(role);
    if let Some(result) = qvm_cvar_syscall(role_str, words, memory, services.cvars())? {
        return Ok(Some(result));
    }
    let trap = code;
    let game = role == QvmRole::Qagame;
    let ui = role == QvmRole::Ui;
    let print_trap = if ui { 1 } else if game { 0 } else { 0 };
    let error_trap = if ui { 0 } else if game { 1 } else { 1 };
    let millis_trap = if ui { 2 } else if game { 2 } else { 2 };
    let argc_trap = if ui { 10 } else if game { 8 } else { 7 };
    let argv_trap = if ui { 11 } else if game { 9 } else { 8 };
    if trap == print_trap {
        let text = memory.read_string(word_at(words, 1))?;
        services.print(&text);
        return Ok(Some(0));
    }
    if trap == error_trap {
        let text = memory.read_string(word_at(words, 1))?;
        return Err(text.chars().take(4095).collect());
    }
    if trap == millis_trap {
        return Ok(Some(services.milliseconds()));
    }
    let argv: Vec<String> = match command_arguments {
        Some(args) => args.to_vec(),
        None => services.arguments(),
    };
    if trap == argc_trap {
        return Ok(Some(argv.len() as i32));
    }
    if trap == argv_trap {
        let index = word_at(words, 1) as usize;
        let capacity = word_at(words, 3) as usize;
        let text = argv.get(index).cloned().unwrap_or_default();
        let offset = memory
            .pointer(word_at(words, 2))?
            .ok_or_else(|| "QVM string requires a nonnull pointer".to_string())?;
        let mut buffer = vec![0u8; capacity];
        crate::qvm_memory::q_strncpyz(&mut buffer, &text, capacity)?;
        memory.write_bytes(offset, &buffer)?;
        return Ok(Some(0));
    }
    if role == QvmRole::Cgame {
        match trap {
            9 => {
                let value = argv.iter().skip(1).cloned().collect::<Vec<_>>().join(" ");
                check_args(&value)?;
                let offset = memory
                    .pointer(word_at(words, 1))?
                    .ok_or_else(|| "QVM string requires a nonnull pointer".to_string())?;
                let capacity = word_at(words, 2) as usize;
                let mut buffer = vec![0u8; capacity];
                crate::qvm_memory::q_strncpyz(&mut buffer, &value, capacity)?;
                memory.write_bytes(offset, &buffer)?;
                return Ok(Some(0));
            }
            14 => {
                let text = memory.read_string(word_at(words, 1))?;
                services.cgame_append(&text);
                return Ok(Some(0));
            }
            15 => {
                let text = memory.read_string(word_at(words, 1))?;
                services.cgame_register(&text);
                return Ok(Some(0));
            }
            16 => {
                let text = memory.read_string(word_at(words, 1))?;
                services.cgame_reliable(&text);
                return Ok(Some(0));
            }
            72 => {
                let text = memory.read_string(word_at(words, 1))?;
                services.cgame_remove(&text);
                return Ok(Some(0));
            }
            _ => return Ok(None),
        }
    }
    if role == QvmRole::Qagame && trap == 41 {
        let pointer = word_at(words, 1);
        if pointer == 0 {
            return services.real_time(None).map(Some);
        }
        let (offset, _) = memory.span(pointer, 36, 0)?;
        return services
            .real_time(Some(&mut |calendar: QvmCalendar| {
                let words9 = calendar.words();
                for (index, value) in words9.iter().enumerate() {
                    let _ = memory.write_i32_le(offset + index * 4, *value);
                }
            }))
            .map(Some);
    }
    let exec_trap = if role == QvmRole::Qagame {
        14
    } else {
        12
    };
    if trap != exec_trap {
        return Ok(None);
    }
    let when = word_at(words, 1);
    let pointer = word_at(words, 2);
    match when {
        0 => {
            let text = if pointer == 0 {
                None
            } else {
                Some(memory.read_string(pointer)?)
            };
            services.execute_now(text.as_deref())?;
            Ok(Some(0))
        }
        1 => {
            let text = memory.read_string(pointer)?;
            services.insert_command(&text);
            Ok(Some(0))
        }
        2 => {
            let text = memory.read_string(pointer)?;
            services.append_command(&text);
            Ok(Some(0))
        }
        _ => Err("Cbuf_ExecuteText: bad exec_when".to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    struct NullHost;

    impl QvmSyscallHost for NullHost {
        fn handle_syscall(
            &mut self,
            _role: QvmRole,
            _abi_profile: AbiProfile,
            _classified: Option<i32>,
            _raw_trap: i32,
            _words: &[u8],
            _memory: &mut QvmMemory,
            _command_arguments: &[String],
        ) -> Result<Option<i32>, String> {
            Ok(None)
        }
    }

    fn words(values: &[i32]) -> Vec<u8> {
        values.iter().flat_map(|value| value.to_le_bytes()).collect()
    }

    #[test]
    fn classifies_modern_and_legacy() {
        assert_eq!(classify(QvmRole::Qagame, AbiProfile::Q3Modern, 200), Some(200));
        assert_eq!(classify(QvmRole::Qagame, AbiProfile::Q3Modern, 582), None);
        assert_eq!(classify(QvmRole::Cgame, AbiProfile::Q3Modern, 89), Some(89));
        assert_eq!(classify(QvmRole::Cgame, AbiProfile::Q3Modern, 90), None);
        // Legacy game remap: 400/401/406 admit, 402 is an extension.
        assert_eq!(classify(QvmRole::Qagame, AbiProfile::Legacy, 400), Some(400));
        assert_eq!(classify(QvmRole::Qagame, AbiProfile::Legacy, 402), None);
        // UI legacy remap: 50 shifts to 46, 46 drops.
        assert_eq!(classify(QvmRole::Ui, AbiProfile::Legacy, 50), Some(46));
        assert_eq!(classify(QvmRole::Ui, AbiProfile::Legacy, 46), None);
    }

    #[test]
    fn legacy_gate_rejects_gap_traps() {
        assert!(!legacy_supported(QvmRole::Qagame, 60));
        assert!(legacy_supported(QvmRole::Qagame, 10));
        assert!(!legacy_supported(QvmRole::Cgame, 500));
    }

    #[test]
    fn intrinsic_math_runs_before_host() {
        let mut memory = QvmMemory::new(vec![0u8; 64]).unwrap();
        let mut host = NullHost;
        // Trap 103 is sin (game math intrinsic).
        let result = run_system_call(
            QvmRole::Qagame,
            AbiProfile::Q3Modern,
            &mut host,
            &words(&[103, 0]),
            &mut memory,
            &[],
        )
        .unwrap();
        assert_eq!(result, 0);
    }

    #[test]
    fn unbound_trap_faults() {
        let mut memory = QvmMemory::new(vec![0u8; 64]).unwrap();
        let mut host = NullHost;
        let error = run_system_call(
            QvmRole::Qagame,
            AbiProfile::Q3Modern,
            &mut host,
            &words(&[9999]),
            &mut memory,
            &[],
        )
        .unwrap_err();
        assert_eq!(error, "Unbound qagame QVM syscall 9999");
    }

    struct CommonMock {
        values: HashMap<String, crate::qvm_cvar_syscalls::QvmCvarValue>,
        printed: Vec<String>,
    }

    impl QvmCvarServices for CommonMock {
        fn bind_vm(&mut self, _name: &str, _default: &str, _flags: i32) -> i32 { 0 }
        fn read_vm(&self, _h: i32) -> Option<crate::qvm_cvar_syscalls::QvmCvarValue> { None }
        fn get(&self, _n: &str) -> Option<crate::qvm_cvar_syscalls::QvmCvarValue> { None }
        fn set(&mut self, _n: &str, _v: &str) {}
        fn set_value(&mut self, _n: &str, _v: f32) {}
        fn reset(&mut self, _n: &str) {}
        fn register(&mut self, _n: &str, _d: &str, _f: i32) {}
        fn info_string(&self, _f: i32) -> String { String::new() }
    }

    impl QvmCommonServices for CommonMock {
        fn cvars(&mut self) -> &mut dyn QvmCvarServices { self }
        fn print(&mut self, text: &str) { self.printed.push(text.to_string()); }
        fn milliseconds(&self) -> i32 { 42 }
        fn arguments(&self) -> Vec<String> { vec!["say".to_string(), "hi".to_string()] }
        fn execute_now(&mut self, _t: Option<&str>) -> Result<(), String> { Ok(()) }
        fn insert_command(&mut self, _t: &str) {}
        fn append_command(&mut self, _t: &str) {}
        fn cgame_append(&mut self, _t: &str) {}
        fn cgame_register(&mut self, _n: &str) {}
        fn cgame_remove(&mut self, _n: &str) {}
        fn cgame_reliable(&mut self, _t: &str) {}
    }

    #[test]
    fn common_print_and_argc_dispatch() {
        let mut memory = QvmMemory::new(vec![0u8; 256]).unwrap();
        memory.write_bytes(16, b"hello\0").unwrap();
        let mut services = CommonMock { values: HashMap::new(), printed: vec![] };
        // G_PRINT = 0 with pointer at word 1.
        let trap = words(&[0, 16]);
        let out = qvm_common_syscall(QvmRole::Qagame, Some(0), &trap, &mut memory, None, &mut services).unwrap();
        assert_eq!(out, Some(0));
        assert_eq!(services.printed, vec!["hello".to_string()]);
        // G_ARGC = 8.
        let trap = words(&[8]);
        let out = qvm_common_syscall(QvmRole::Qagame, Some(8), &trap, &mut memory, None, &mut services).unwrap();
        assert_eq!(out, Some(2));
    }
}

