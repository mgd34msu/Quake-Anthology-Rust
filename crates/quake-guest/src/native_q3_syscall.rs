// SPDX-License-Identifier: GPL-2.0-or-later
//! Native Q3 syscall words.
//! Port of the buffer/lextype contract in
//! `src/compat/q3/native/syscall.ts` (`NativeQ3Syscalls`):
//! the words id's `VM_DllSyscall` copies for every trap — the trap
//! number and fifteen arguments.

/// The trap number plus fifteen argument words.
pub const NATIVE_Q3_SYSCALL_WORDS: usize = 16;

/// A native Q3 syscall handler: 16 little-endian words in, one
/// signed word out.
pub trait NativeQ3SyscallHandler {
    fn handle(&self, words: &[i32; NATIVE_Q3_SYSCALL_WORDS]) -> i32;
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

#[cfg(test)]
mod tests {
    use super::*;

    struct Echo(i32);
    impl NativeQ3SyscallHandler for Echo {
        fn handle(&self, words: &[i32; NATIVE_Q3_SYSCALL_WORDS]) -> i32 {
            words[0] + self.0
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
}
