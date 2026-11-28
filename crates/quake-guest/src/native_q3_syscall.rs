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
            *word = i32::from_le_bytes(stack[index * 4..index * 4 + 4].try_into().unwrap());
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
    pub fn stage_words(
        &self,
        arguments: &[GuestCallValue],
    ) -> Result<[i32; NATIVE_Q3_SYSCALL_WORDS], String> {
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
        signature: native_q3_signature(
            abi,
            &[GuestStorage::Int32],
            Some(GuestStorage::Int32),
            true,
        ),
        invoke: Rc::new(
            move |_scope: &mut crate::guest_runner::RunnerScope<'_>,
                  _context: &crate::guest_runner::CallbackContext,
                  arguments: &[GuestCallValue]|
                  -> Result<GuestCallResult, String> {
                let words = shared.stage_words(arguments)?;
                shared.enter();
                let result = host.syscall(&words);
                shared.leave();
                result.map(|value| GuestCallResult::Value(GuestCallValue::Int32(value)))
            },
        ),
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
