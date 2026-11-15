// SPDX-License-Identifier: GPL-2.0-or-later
//! Native Q3 syscall host binding.
//! Port of `src/compat/q3/native/syscall.ts` (`NativeQ3Syscalls`,
//! `NativeQ3SyscallHandler`, `NATIVE_Q3_SYSCALL_WORDS`) and
//! `src/compat/q3/native/game-syscalls.ts` (`nativeQ3GameCall`):
//! the sixteen words id's `VM_DllSyscall` copies for every
//! trap. `NativeQ3SyscallHost` is the host leg behind the
//! variadic `syscall(int arg, ...)` entry; `bind_native_q3_syscall`
//! registers it as a guest callback with one word buffer per
//! nesting level, and `NativeQ3VariadicLayouts` answers the
//! fifteen int32 variadic layouts for that callback id. A trap
//! the table cannot handle fails before it returns success.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use quake_contracts::execution::{GuestCallResult, GuestCallValue, GuestStorage, GuestValueLayout};

use crate::abi_plan::CallAbiKind;
use crate::guest_runner::{GuestCallbackTable, GuestHostCallback, VariadicResolver};
use crate::q3_native_module::native_q3_signature;
use crate::qvm_import::{decode_engine_import, AbiProfile, QvmRole};
use crate::x87::X87Memory;

/// The trap number plus fifteen argument words.
pub const NATIVE_Q3_SYSCALL_WORDS: usize = 16;

/// A native Q3 syscall handler: 16 little-endian words in, one
/// signed word out.
pub trait NativeQ3SyscallHandler {
    fn handle(&self, words: &[i32; NATIVE_Q3_SYSCALL_WORDS]) -> i32;
}

/// The shared trap table host leg (`NativeQ3SyscallHandler` in
/// TS, `words: DataView` receiver): returns the guest-visible
/// word; a trap the table cannot handle errs before any success
/// is returned. The synchronous result is the Rust leg; the TS
/// promise continuation for async handlers is the named host
/// remainder.
pub trait NativeQ3SyscallHost {
    fn syscall(&self, words: &[i32; NATIVE_Q3_SYSCALL_WORDS]) -> Result<i32, String>;
}

/// `nativeQ3GameCall` classification: the engine import for a
/// raw trap, or `None` for an extension the table rejects.
pub fn native_q3_game_call(trap: i32) -> Option<i32> {
    decode_engine_import(QvmRole::Qagame, trap, AbiProfile::Q3Modern)
}

/// `integer` in `guest/runtime/common/memory.ts`, truncated to
/// the 32-bit word the guest sees: only integer scalars cross.
pub fn word_argument(arguments: &[GuestCallValue], index: usize) -> Result<i32, String> {
    let value = arguments
        .get(index)
        .ok_or_else(|| "Native Q3 syscall argument is missing".to_string())?;
    match value {
        GuestCallValue::Int32(value) => Ok(*value),
        GuestCallValue::Uint32(value) => Ok(*value as i32),
        GuestCallValue::Int64(value) => Ok(*value as i32),
        GuestCallValue::Uint64(value) => Ok(*value as i32),
        _ => Err("Guest integer required".to_string()),
    }
}

/// Native Q3 syscall session.
#[derive(Clone, Debug)]
pub struct NativeQ3Syscalls {
    pub pointer_bytes: usize,
}

impl NativeQ3Syscalls {
    /// `NativeQ3Syscalls`: the Q3 1.32 syscalls require the i386
    /// source ABI.
    pub fn new(pointer_bytes: usize) -> Result<Self, String> {
        if pointer_bytes != 4 {
            return Err("Q3 1.32 syscalls require the i386 source ABI".to_string());
        }
        Ok(Self { pointer_bytes })
    }

    /// Trap number is word 0; arguments follow.
    pub fn trap(words: &[i32; NATIVE_Q3_SYSCALL_WORDS]) -> i32 {
        words[0]
    }

    pub fn arguments(words: &[i32; NATIVE_Q3_SYSCALL_WORDS]) -> &[i32] {
        &words[1..]
    }

    /// Copy a 16-word stack view into a word buffer.
    pub fn copy_words(stack: &[u8]) -> Result<[i32; NATIVE_Q3_SYSCALL_WORDS], String> {
        if stack.len() < NATIVE_Q3_SYSCALL_WORDS * 4 {
            return Err("Native Q3 syscall requires sixteen words".to_string());
        }
        let mut words = [0i32; NATIVE_Q3_SYSCALL_WORDS];
        for (index, word) in words.iter_mut().enumerate() {
            *word =
                i32::from_le_bytes(stack[index * 4..index * 4 + 4].try_into().unwrap());
        }
        Ok(words)
    }

    /// Guest value layouts: fifteen int32 scalars.
    pub fn layouts() -> [u8; 15] {
        // 0 = scalar int32
        [0; 15]
    }
}

/// One word buffer per nesting level (`buffers` in TS): a trap
/// that waits on the host, or enters the module again, keeps its
/// words while the inner traps use their own.
#[derive(Debug, Default)]
pub struct NativeQ3SyscallSession {
    depth: Cell<usize>,
    buffers: RefCell<Vec<[i32; NATIVE_Q3_SYSCALL_WORDS]>>,
}

impl NativeQ3SyscallSession {
    pub fn new() -> Self {
        Self {
            depth: Cell::new(0),
            buffers: RefCell::new(Vec::new()),
        }
    }

    pub fn depth(&self) -> usize {
        self.depth.get()
    }

    pub fn word_buffer(&self, level: usize) -> Option<[i32; NATIVE_Q3_SYSCALL_WORDS]> {
        self.buffers.borrow().get(level).copied()
    }

    /// Stage the sixteen caller words at the current level.
    pub fn stage_words(&self, arguments: &[GuestCallValue]) -> Result<[i32; NATIVE_Q3_SYSCALL_WORDS], String> {
        let mut words = [0i32; NATIVE_Q3_SYSCALL_WORDS];
        for (index, word) in words.iter_mut().enumerate() {
            *word = word_argument(arguments, index)?;
        }
        let level = self.depth.get();
        let mut buffers = self.buffers.borrow_mut();
        if buffers.len() <= level {
            buffers.resize(level + 1, [0i32; NATIVE_Q3_SYSCALL_WORDS]);
        }
        buffers[level] = words;
        Ok(words)
    }

    fn enter(&self) {
        self.depth.set(self.depth.get() + 1);
    }

    fn leave(&self) {
        self.depth.set(self.depth.get() - 1);
    }
}

/// Callback id assigned at bind time (`q3-native-syscall:<module>`).
pub fn native_q3_syscall_id(module_id: &str) -> String {
    format!("q3-native-syscall:{module_id}")
}

/// Bind the variadic `syscall(int arg, ...)` entry into the
/// callback table. The signature is `nativeQ3Signature(abi,
/// [int32], int32, variadic)`; the invoke leg stages sixteen
/// words per nesting level and returns the host word. A trap
/// word missing from the caller stack, a non-integer argument,
/// or a host failure rejects the call.
pub fn bind_native_q3_syscall(
    callbacks: &mut GuestCallbackTable,
    memory: &mut dyn X87Memory,
    module_id: &str,
    abi: CallAbiKind,
    host: Rc<dyn NativeQ3SyscallHost>,
) -> Result<(u64, Rc<NativeQ3SyscallSession>), String> {
    if abi.pointer_bytes() != 4 {
        return Err("Q3 1.32 syscalls require the i386 source ABI".to_string());
    }
    let session = Rc::new(NativeQ3SyscallSession::new());
    let shared = Rc::clone(&session);
    let callback = GuestHostCallback {
        id: native_q3_syscall_id(module_id),
        signature: native_q3_signature(abi, &[GuestStorage::Int32], Some(GuestStorage::Int32), true),
        invoke: Rc::new(move |_scope: &mut crate::guest_runner::RunnerScope<'_>, _context: &crate::guest_runner::CallbackContext, arguments: &[GuestCallValue]| -> Result<GuestCallResult, String> {
            let words = shared.stage_words(arguments)?;
            shared.enter();
            let result = host.syscall(&words);
            shared.leave();
            result.map(|value| GuestCallResult::Value(GuestCallValue::Int32(value)))
        }),
    };
    let address = callbacks.bind(memory, callback)?;
    Ok((address, session))
}

/// Variadic layout seam (`variadicLayouts` in TS): fifteen int32
/// scalars for this callback id, nothing for foreign callbacks.
pub struct NativeQ3VariadicLayouts {
    pub callback_id: String,
}

impl NativeQ3VariadicLayouts {
    pub fn new(module_id: &str) -> Self {
        Self {
            callback_id: native_q3_syscall_id(module_id),
        }
    }
}

impl VariadicResolver for NativeQ3VariadicLayouts {
    fn layouts(
        &self,
        callback: &GuestHostCallback,
        _fixed: &[GuestCallValue],
        _context: &crate::guest_runner::CallbackContext,
    ) -> Vec<GuestValueLayout> {
        if callback.id != self.callback_id {
            return Vec::new();
        }
        std::iter::repeat_with(|| GuestValueLayout::Scalar {
            storage: GuestStorage::Int32,
        })
        .take(NATIVE_Q3_SYSCALL_WORDS - 1)
        .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::guest_runner::CallbackContext;

    struct Echo(i32);
    impl NativeQ3SyscallHandler for Echo {
        fn handle(&self, words: &[i32; NATIVE_Q3_SYSCALL_WORDS]) -> i32 {
            words[0] + self.0
        }
    }

    struct WordHost;
    impl NativeQ3SyscallHost for WordHost {
        fn syscall(&self, words: &[i32; NATIVE_Q3_SYSCALL_WORDS]) -> Result<i32, String> {
            Ok(words[0] + words[1])
        }
    }

    #[test]
    fn syscall_words() {
        assert_eq!(NATIVE_Q3_SYSCALL_WORDS, 16);
        assert!(NativeQ3Syscalls::new(8).is_err());
        assert!(NativeQ3Syscalls::new(4).is_ok());
        let handler = Echo(10);
        let words = [5i32; NATIVE_Q3_SYSCALL_WORDS];
        assert_eq!(handler.handle(&words), 15);
        assert_eq!(NativeQ3Syscalls::trap(&words), 5);
        assert_eq!(NativeQ3Syscalls::arguments(&words).len(), 15);
        let bytes: Vec<u8> = words
            .iter()
            .flat_map(|word| word.to_le_bytes().to_vec())
            .collect();
        assert_eq!(NativeQ3Syscalls::copy_words(&bytes).unwrap(), words);
        assert!(NativeQ3Syscalls::copy_words(&[0u8; 60]).is_err());
    }

    #[test]
    fn game_call_classification() {
        assert_eq!(native_q3_game_call(24), Some(24));
        assert_eq!(native_q3_game_call(45), Some(45));
        assert_eq!(native_q3_game_call(46), None);
        assert_eq!(native_q3_game_call(9999), None);
    }

    #[test]
    fn integer_arguments_truncate_to_words() {
        let args = vec![
            GuestCallValue::Int64(0x1_0000_0005),
            GuestCallValue::Uint32(0xffff_ffff),
            GuestCallValue::Int32(-3),
        ];
        assert_eq!(word_argument(&args, 0).unwrap(), 5);
        assert_eq!(word_argument(&args, 1).unwrap(), -1);
        assert_eq!(word_argument(&args, 2).unwrap(), -3);
        assert!(word_argument(&args, 3).is_err());
        let bad = vec![GuestCallValue::Float32(1.5)];
        assert_eq!(word_argument(&bad, 0).unwrap_err(), "Guest integer required");
    }

    #[test]
    fn session_keeps_one_buffer_per_level() {
        let session = NativeQ3SyscallSession::new();
        let args: Vec<GuestCallValue> = (0..16).map(|index| GuestCallValue::Int32(index)).collect();
        let words = session.stage_words(&args).unwrap();
        assert_eq!(words[15], 15);
        assert_eq!(session.word_buffer(0).unwrap()[3], 3);
        assert_eq!(session.word_buffer(1), None);
    }

    #[test]
    fn variadic_layouts_match_callback_id() {
        let layouts = NativeQ3VariadicLayouts::new("mod-test");
        let callback = GuestHostCallback {
            id: layouts.callback_id.clone(),
            signature: native_q3_signature(crate::q3_native_module::windows_i386_cdecl(), &[GuestStorage::Int32], Some(GuestStorage::Int32), true),
            invoke: Rc::new(|_scope: &mut crate::guest_runner::RunnerScope<'_>, _context: &crate::guest_runner::CallbackContext, _arguments: &[GuestCallValue]| -> Result<GuestCallResult, String> { Ok(GuestCallResult::Void) }),
        };
        let context = CallbackContext {
            module: "mod-test".to_string(),
            callback_address: None,
        };
        let found: Vec<GuestValueLayout> = layouts.layouts(&callback, &[], &context);
        assert_eq!(found.len(), 15);
        let foreign = GuestHostCallback {
            id: "other".to_string(),
            signature: callback.signature.clone(),
            invoke: callback.invoke.clone(),
        };
        assert!(layouts.layouts(&foreign, &[], &context).is_empty());
    }

    #[test]
    fn binding_registers_callback() {
        let mut memory = crate::memory::GuestMemory::new(0x100_000);
        let mut callbacks = GuestCallbackTable::new(4, 0x30_000);
        let (address, session) = bind_native_q3_syscall(
            &mut callbacks,
            &mut memory,
            "mod-test",
            crate::q3_native_module::windows_i386_cdecl(),
            Rc::new(WordHost),
        )
        .unwrap();
        assert_ne!(address, 0);
        assert_eq!(callbacks.address("q3-native-syscall:mod-test"), Some(address));
        assert_eq!(session.depth(), 0);
    }
}
