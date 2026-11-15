// SPDX-License-Identifier: GPL-2.0-or-later
//! Windows kernel services.
//! Port of `installKernel` subset from
//! `src/guest/runtime/windows/kernel.ts`.

/// `WindowsServiceHost` kernel subset.
#[derive(Clone, Debug)]
pub struct WindowsKernel {
    pub last_error: u32,
    pub process_id: u32,
    pub thread_id: u32,
    pointer_secret: u64,
}

impl WindowsKernel {
    pub fn new(secret: u64, process_id: u32, thread_id: u32) -> Self {
        Self {
            last_error: 0,
            process_id,
            thread_id,
            pointer_secret: secret | 1,
        }
    }

    /// `EncodePointer`/`DecodePointer`: XOR with the process secret.
    pub fn encode_pointer(&self, pointer: u64) -> u64 {
        pointer ^ self.pointer_secret
    }

    pub fn decode_pointer(&self, encoded: u64) -> u64 {
        encoded ^ self.pointer_secret
    }

    pub fn get_process_heap(&self) -> u64 {
        0x1000
    }

    pub fn set_last_error(&mut self, error: u32) {
        self.last_error = error;
    }

    pub fn get_last_error(&self) -> u32 {
        self.last_error
    }

    pub fn current_process_id(&self) -> u32 {
        self.process_id
    }

    pub fn current_thread_id(&self) -> u32 {
        self.thread_id
    }

    /// Current process handle is the invalid pseudo-handle.
    pub fn current_process(&self) -> u64 {
        u64::MAX
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pointer_and_error() {
        let mut kernel = WindowsKernel::new(0x42, 123, 456);
        assert_eq!(kernel.encode_pointer(0x100), 0x143);
        assert_eq!(kernel.decode_pointer(0x143), 0x100);
        assert_eq!(kernel.get_process_heap(), 0x1000);
        kernel.set_last_error(5);
        assert_eq!(kernel.get_last_error(), 5);
        assert_eq!(kernel.current_process_id(), 123);
        assert_eq!(kernel.current_process(), u64::MAX);
    }
}
