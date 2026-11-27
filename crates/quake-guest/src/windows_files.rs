// SPDX-License-Identifier: GPL-2.0-or-later
//! Windows file host.
//! Port of `WindowsFile` / `handleAt` / `FlushFileBuffers` from
//! `src/guest/runtime/windows/contracts.ts` and
//! `src/guest/runtime/windows/kernel.ts` (`installFiles`).

use std::collections::HashMap;

/// Windows file handle table (subset).
#[derive(Clone, Debug, Default)]
pub struct WindowsFiles {
    files: HashMap<u32, Vec<u8>>,
    next: u32,
}

impl WindowsFiles {
    pub fn new() -> Self {
        Self::default()
    }

    /// `openFile`: allocate a handle with empty contents.
    pub fn open(&mut self) -> u32 {
        let handle = self.next + 1;
        self.next = handle;
        self.files.insert(handle, Vec::new());
        handle
    }

    /// `WindowsFile.read(offset, length)`: short read at EOF (the TS
    /// `Uint8Array.slice` semantics), `Err` only for unknown handles.
    pub fn read(&self, handle: u32, offset: usize, length: usize) -> Result<Vec<u8>, String> {
        let data = self.files.get(&handle).ok_or("Windows file is not open")?;
        if offset >= data.len() {
            return Ok(Vec::new());
        }
        let end = (offset + length).min(data.len());
        Ok(data[offset..end].to_vec())
    }

    pub fn write(&mut self, handle: u32, offset: usize, bytes: &[u8]) -> Result<usize, String> {
        let data = self
            .files
            .get_mut(&handle)
            .ok_or("Windows file is not open")?;
        let end = offset + bytes.len();
        if data.len() < end {
            data.resize(end, 0);
        }
        data[offset..end].copy_from_slice(bytes);
        Ok(bytes.len())
    }

    pub fn size(&self, handle: u32) -> Result<usize, String> {
        self.files
            .get(&handle)
            .map(Vec::len)
            .ok_or_else(|| "Windows file is not open".to_string())
    }

    pub fn truncate(&mut self, handle: u32, length: usize) -> Result<(), String> {
        let data = self
            .files
            .get_mut(&handle)
            .ok_or("Windows file is not open")?;
        data.resize(length, 0);
        Ok(())
    }

    pub fn close(&mut self, handle: u32) -> Result<(), String> {
        self.files
            .remove(&handle)
            .map(|_| ())
            .ok_or_else(|| "Windows file is not open".to_string())
    }

    /// Whether the handle is open (`handleAt` lookup).
    pub fn is_open(&self, handle: u32) -> bool {
        self.files.contains_key(&handle)
    }

    /// `FlushFileBuffers`: success while the handle is open.
    pub fn flush(&self, handle: u32) -> Result<(), String> {
        if self.files.contains_key(&handle) {
            Ok(())
        } else {
            Err("Windows file is not open".to_string())
        }
    }
}
