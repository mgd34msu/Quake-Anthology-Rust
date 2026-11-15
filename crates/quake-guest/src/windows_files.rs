// SPDX-License-Identifier: GPL-2.0-or-later
//! Windows file host.
//! Port of `WindowsFile` from
//! `src/guest/runtime/windows/contracts.ts`.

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

    pub fn read(&self, handle: u32, offset: usize, length: usize) -> Result<Vec<u8>, String> {
        let data = self.files.get(&handle).ok_or("Windows file is not open")?;
        if offset + length > data.len() {
            return Err("Windows file read is out of range".to_string());
        }
        Ok(data[offset..offset + length].to_vec())
    }

    pub fn write(&mut self, handle: u32, offset: usize, bytes: &[u8]) -> Result<usize, String> {
        let data = self.files.get_mut(&handle).ok_or("Windows file is not open")?;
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
        let data = self.files.get_mut(&handle).ok_or("Windows file is not open")?;
        data.resize(length, 0);
        Ok(())
    }

    pub fn close(&mut self, handle: u32) -> Result<(), String> {
        self.files
            .remove(&handle)
            .map(|_| ())
            .ok_or_else(|| "Windows file is not open".to_string())
    }
}



#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_lifecycle() {
        let mut files = WindowsFiles::new();
        let handle = files.open();
        files.write(handle, 0, b"hello").unwrap();
        assert_eq!(files.read(handle, 1, 3).unwrap(), b"ell");
        assert_eq!(files.size(handle).unwrap(), 5);
        files.truncate(handle, 3).unwrap();
        assert_eq!(files.size(handle).unwrap(), 3);
        files.close(handle).unwrap();
        assert!(files.close(handle).is_err());
    }
}
