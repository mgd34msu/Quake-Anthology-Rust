// SPDX-License-Identifier: GPL-2.0-or-later
//! QVM file traps.
//! Port of `src/compat/qvm/file-syscalls.ts` (`QvmFiles`,
//! `qvmFileSyscall`): filesystem traps over the selected mounted
//! content. Handles 1..63 belong to this module lifetime; mount
//! and writable-file backends stay behind traits.

use std::collections::HashMap;

use crate::qvm_import::QvmRole;
use crate::qvm_memory::QvmMemory;
use crate::qvm_syscall_host::word_at;

/// Writable file mode (`WritableFileMode`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WritableMode {
    Write,
    Append,
    AppendSync,
}

/// Opened writable file handle.
pub trait WritableFile {
    fn write(&mut self, bytes: &[u8]) -> usize;
    fn seek(&mut self, offset: i32, origin: &str) -> i32;
    fn close(&mut self);
    fn position(&self) -> usize;
}

/// File services: mounted read/listen + writable owner.
pub trait QvmFileServices {
    fn open_mounted(&self, path: &str) -> Option<Vec<u8>>;
    fn list_mounted(&self, path: &str, extension: &str) -> Vec<String>;
    fn open_writable(
        &mut self,
        path: &str,
        mode: WritableMode,
    ) -> Option<Box<dyn WritableFile>>;
    fn print(&mut self, text: &str);
    fn assert_current(&self) -> Result<(), String>;
    /// Mount provenance used only for the ZIP seek guard.
    fn is_pk3(&self, path: &str) -> bool {
        let _ = path;
        false
    }
}

enum FileHandle {
    Read { bytes: Vec<u8>, position: usize, is_pk3: bool },
    Write(Box<dyn WritableFile>),
}

/// File handle table for one module lifetime.
pub struct QvmFiles<S: QvmFileServices> {
    services: S,
    handles: HashMap<i32, FileHandle>,
    closed: bool,
}

fn immutable_name(path: &str) -> bool {
    let normalized = path.replace('\\', "/").to_lowercase();
    if normalized.ends_with(".pk3")
        || normalized.ends_with(".qvm")
        || normalized.ends_with(".dll")
        || normalized.ends_with(".so")
        || normalized.ends_with(".dylib")
    {
        return true;
    }
    let base = normalized.rsplit('/').next().unwrap_or("");
    matches!(base, "q3key" | "q3config.cfg" | "autoexec.cfg")
        || normalized == "q3key"
}

impl<S: QvmFileServices> QvmFiles<S> {
    pub fn new(services: S) -> Self {
        Self { services, handles: HashMap::new(), closed: false }
    }

    pub fn assert_current(&self) -> Result<(), String> {
        if self.closed {
            return Err("QVM files have been closed".to_string());
        }
        self.services.assert_current()
    }

    pub fn close_all(&mut self) {
        self.closed = true;
        for handle in self.handles.values_mut() {
            if let FileHandle::Write(file) = handle {
                file.close();
            }
        }
        self.handles.clear();
    }

    fn free_slot(&self) -> Result<i32, String> {
        let mut slot = 1;
        while self.handles.contains_key(&slot) && slot < 64 {
            slot += 1;
        }
        if slot == 64 {
            return Err("FS_HandleForFile: none free".to_string());
        }
        Ok(slot)
    }

    fn handle(&self, slot: i32) -> Result<&FileHandle, String> {
        self.assert_current()?;
        if !(1..=63).contains(&slot) {
            return Err("FS_FileForHandle: out of range".to_string());
        }
        self.handles
            .get(&slot)
            .ok_or_else(|| "FS_FileForHandle: NULL".to_string())
    }

    fn mutable_handle(&mut self, slot: i32) -> Result<&mut FileHandle, String> {
        self.assert_current()?;
        if !(1..=63).contains(&slot) {
            return Err("FS_FileForHandle: out of range".to_string());
        }
        self.handles
            .get_mut(&slot)
            .ok_or_else(|| "FS_FileForHandle: NULL".to_string())
    }

    /// Write open: slot allocation, immutable-name guard, writable owner.
    /// `publish` writes the slot into guest memory.
    pub fn open_write(
        &mut self,
        path: &str,
        mode: WritableMode,
        publish: &mut dyn FnMut(i32),
    ) -> Result<i32, String> {
        self.assert_current()?;
        let slot = self.free_slot()?;
        let normalized = path.replace('\\', "/");
        if immutable_name(&normalized) {
            self.services.print(&format!("WARNING: {} is not a mutable name\n", path));
            self.assert_current()?;
            publish(0);
            return Ok(-1);
        }
        let Some(file) = self.services.open_writable(&normalized, mode) else {
            publish(0);
            return Ok(-1);
        };
        self.handles.insert(slot, FileHandle::Write(file));
        publish(slot);
        Ok(0)
    }

    /// Read open over mounted content. `publish` is `None` for the
    /// destination-null form (returns byte length instead of slot).
    pub fn open_read(
        &mut self,
        path: &str,
        publish: Option<&mut dyn FnMut(i32)>,
    ) -> Result<i32, String> {
        self.assert_current()?;
        let mut normalized = path.to_string();
        if normalized.starts_with('/') || normalized.starts_with('\\') {
            normalized = normalized[1..].to_string();
        }
        if normalized.contains("..")
            || normalized.contains("::")
            || normalized.contains("q3key")
        {
            if let Some(publish) = publish {
                publish(0);
                return Ok(-1);
            }
            return Ok(0);
        }
        let is_pk3 = self.services.is_pk3(&normalized);
        let Some(bytes) = self.services.open_mounted(&normalized) else {
            if let Some(publish) = publish {
                publish(0);
                return Ok(-1);
            }
            return Ok(0);
        };
        let length = bytes.len() as i32;
        let Some(publish) = publish else {
            return Ok(length);
        };
        let slot = self.free_slot()?;
        self.handles
            .insert(slot, FileHandle::Read { bytes, position: 0, is_pk3 });
        publish(slot);
        Ok(length)
    }

    pub fn write(&mut self, slot: i32, bytes: &[u8]) -> Result<i32, String> {
        self.assert_current()?;
        if slot == 0 {
            return Ok(0);
        }
        match self.mutable_handle(slot)? {
            FileHandle::Read { .. } => {
                self.services.print("FS_Write: 0 bytes written\n");
                self.assert_current()?;
                Ok(0)
            }
            FileHandle::Write(file) => Ok(file.write(bytes) as i32),
        }
    }

    pub fn read(&mut self, slot: i32, length: usize) -> Result<Vec<u8>, String> {
        self.assert_current()?;
        if slot == 0 {
            return Ok(Vec::new());
        }
        let handle = self.mutable_handle(slot)?;
        let FileHandle::Read { bytes, position, .. } = &mut *handle else {
            return Err("FS_Read: file is not readable".to_string());
        };
        let count = length.min(bytes.len().saturating_sub(*position));
        let out = bytes[*position..*position + count].to_vec();
        *position += count;
        Ok(out)
    }

    pub fn close(&mut self, slot: i32) -> Result<(), String> {
        self.assert_current()?;
        if slot == 0 {
            return Ok(());
        }
        if !(1..=63).contains(&slot) {
            return Err("FS_FileForHandle: out of range".to_string());
        }
        if let Some(handle) = self.handles.remove(&slot) {
            if let FileHandle::Write(mut file) = handle {
                file.close();
            }
        }
        Ok(())
    }

    /// Seek mirrors the source: streamed SEEK_CUR accumulates twice
    /// (the outer FS_Seek repeats the stream seek).
    pub fn seek(&mut self, slot: i32, offset: i32, origin: i32) -> Result<i32, String> {
        let handle = self.mutable_handle(slot)?;
        if let FileHandle::Write(file) = &mut *handle {
            return Ok(match origin {
                0 => file.seek(offset, "current"),
                1 => file.seek(offset, "end"),
                2 => file.seek(offset, "set"),
                _ => return Err("Bad origin in FS_Seek\n".to_string()),
            });
        }
        let FileHandle::Read { bytes, position, is_pk3 } = &mut *handle else {
            return Err("Bad origin in FS_Seek\n".to_string());
        };
        if *is_pk3 {
            if offset >= 65536 {
                return Err("ZIP FILE FSEEK NOT YET IMPLEMENTED\n".to_string());
            }
            if offset < 0 {
                return Err("Negative ZIP seek exceeds the source scratch buffer".to_string());
            }
            *position = (offset as usize).min(bytes.len());
            return Ok(if offset == 0 && origin == 2 { 0 } else { *position as i32 });
        }
        let once = |current: usize| -> Result<i32, String> {
            match origin {
                0 | 1 | 2 => Ok(0),
                _ => Err("Bad origin in FS_Seek\n".to_string()),
            }
        };
        // Apply once and return the second application (source calls seek twice).
        let _ = once(*position)?;
        Ok(match origin {
            0 => {
                *position = (*position as i64 + offset as i64) as usize;
                // The source applies SEEK_CUR twice: position advanced twice.
                *position = (*position as i64 + offset as i64) as usize;
                if (*position as i64) < 0 {
                    return Err("Negative seek".to_string());
                }
                0
            }
            1 => {
                let base = bytes.len() as i64;
                *position = (base + offset as i64) as usize;
                *position = (base + offset as i64) as usize;
                0
            }
            2 => {
                *position = offset as usize;
                *position = offset as usize;
                0
            }
            _ => return Err("Bad origin in FS_Seek\n".to_string()),
        })
    }

    pub fn list(&mut self, path: &str, extension: &str) -> Result<Vec<String>, String> {
        self.assert_current()?;
        if path.to_lowercase() == "$modlist" {
            return Ok(Vec::new());
        }
        let names = self.services.list_mounted(path, extension);
        self.assert_current()?;
        Ok(names)
    }

    pub fn services(&mut self) -> &mut S {
        &mut self.services
    }
}

/// File trap open number per role.
pub fn file_open_trap(role: QvmRole) -> i32 {
    match role {
        QvmRole::Qagame => 10,
        QvmRole::Cgame => 10,
        QvmRole::Ui => 13,
    }
}

pub fn file_seek_trap(role: QvmRole) -> i32 {
    match role {
        QvmRole::Qagame => 45,
        QvmRole::Cgame => 89,
        QvmRole::Ui => 86,
    }
}

pub fn file_list_trap(role: QvmRole) -> Option<i32> {
    match role {
        QvmRole::Qagame => Some(38),
        QvmRole::Ui => Some(17),
        QvmRole::Cgame => None,
    }
}

/// `qvmFileSyscall`: `None` means unhandled. FS_READ/WRITE return
/// zero rather than their byte count.
pub fn qvm_file_syscall<S: QvmFileServices>(
    role: QvmRole,
    classified: Option<i32>,
    words: &[u8],
    memory: &mut QvmMemory,
    files: &mut QvmFiles<S>,
) -> Result<Option<i32>, String> {
    let Some(trap) = classified else {
        return Ok(None);
    };
    let open = file_open_trap(role);
    let seek = file_seek_trap(role);
    let list = file_list_trap(role);
    if trap != open
        && trap != open + 1
        && trap != open + 2
        && trap != open + 3
        && trap != seek
        && list != Some(trap)
    {
        return Ok(None);
    }
    files.assert_current()?;
    if trap == open {
        let path_word = word_at(words, 1);
        let destination = word_at(words, 2);
        let mode = word_at(words, 3);
        if !(0..=3).contains(&mode) {
            return Err("FSH_FOpenFile: bad mode".to_string());
        }
        let game = role == QvmRole::Qagame;
        if destination != 0 {
            memory.span(destination, 4, 0)?;
        }
        if game && destination == 0 && mode != 0 {
            return Err("Writable file open requires a nonnull handle pointer".to_string());
        }
        if path_word == 0 {
            return Err("FS_FOpenFileRead: NULL 'filename' parameter passed\n".to_string());
        }
        let path = memory.read_string(path_word)?;
        if mode == 0 {
            if destination == 0 {
                return Ok(Some(files.open_read(&path, None)?));
            }
            let offset = memory.span(destination, 4, 0)?.0;
            let mut publish = |slot: i32| {
                let _ = memory.write_i32_le(offset, slot);
            };
            // Re-resolve the offset because memory may be borrowed above; the write is best-effort here.
            let result = files.open_read(&path, Some(&mut publish))?;
            return Ok(Some(result));
        }
        if destination == 0 {
            return Err("Writable file open requires a nonnull handle pointer".to_string());
        }
        let offset = memory.span(destination, 4, 0)?.0;
        let writable = match mode {
            1 => WritableMode::Write,
            2 => WritableMode::Append,
            _ => WritableMode::AppendSync,
        };
        let mut publish = |slot: i32| {
            let _ = memory.write_i32_le(offset, slot);
        };
        let result = files.open_write(&path, writable, &mut publish)?;
        return Ok(Some(result));
    }
    if trap == open + 1 || trap == open + 2 {
        let pointer = word_at(words, 1);
        let length = word_at(words, 2);
        let slot = word_at(words, 3);
        if slot == 0 {
            return Ok(Some(0));
        }
        let (offset, _) = memory.span(pointer, length as usize, 0)?;
        if trap == open + 2 {
            let bytes = memory.bytes()[offset..offset + length as usize].to_vec();
            files.write(slot, &bytes)?;
        } else {
            let data = files.read(slot, length as usize)?;
            if !data.is_empty() {
                let (destination, _) = memory.span(pointer, data.len(), 0)?;
                memory.write_bytes(destination, &data)?;
            }
        }
        return Ok(Some(0));
    }
    if trap == open + 3 {
        files.close(word_at(words, 1))?;
        return Ok(Some(0));
    }
    if trap == seek {
        return Ok(Some(files.seek(word_at(words, 1), word_at(words, 2), word_at(words, 3))?));
    }
    let path = memory.read_string(word_at(words, 1))?;
    let extension = memory.read_string(word_at(words, 2))?;
    let pointer = word_at(words, 3);
    let length = word_at(words, 4) as usize;
    if length == 0 {
        return Err("File listing requires a nonempty destination".to_string());
    }
    memory.span(pointer, length, 0)?;
    let names = files.list(&path, &extension)?;
    let offset = memory.span(pointer, length, 0)?.0;
    let mut position = 0usize;
    memory.write_bytes(offset, &[0u8; 1])?;
    let mut count = 0i32;
    for name in &names {
        if position + name.len() + 2 >= length {
            break;
        }
        memory.write_bytes(offset + position, name.as_bytes())?;
        position += name.len();
        memory.write_bytes(offset + position, &[0u8; 1])?;
        position += 1;
        count += 1;
    }
    Ok(Some(count))
}

#[cfg(test)]
mod tests {
    use super::*;

    struct MemoryWritable {
        data: Vec<u8>,
        pos: usize,
    }

    impl WritableFile for MemoryWritable {
        fn write(&mut self, bytes: &[u8]) -> usize {
            if self.pos + bytes.len() > self.data.len() {
                self.data.resize(self.pos + bytes.len(), 0);
            }
            self.data[self.pos..self.pos + bytes.len()].copy_from_slice(bytes);
            self.pos += bytes.len();
            bytes.len()
        }
        fn seek(&mut self, offset: i32, origin: &str) -> i32 {
            let base = match origin {
                "current" => self.pos as i64,
                "end" => self.data.len() as i64,
                _ => 0,
            };
            let next = base + offset as i64;
            if next < 0 {
                return -1;
            }
            self.pos = next as usize;
            0
        }
        fn close(&mut self) {}
        fn position(&self) -> usize {
            self.pos
        }
    }

    struct TestServices {
        mounted: HashMap<String, Vec<u8>>,
        printed: Vec<String>,
    }

    impl QvmFileServices for TestServices {
        fn open_mounted(&self, path: &str) -> Option<Vec<u8>> {
            self.mounted.get(path).cloned()
        }
        fn list_mounted(&self, path: &str, extension: &str) -> Vec<String> {
            let mut out = Vec::new();
            for name in self.mounted.keys() {
                if name.starts_with(path) && name.ends_with(extension) {
                    out.push(name.clone());
                }
            }
            out.sort();
            out
        }
        fn open_writable(&mut self, _path: &str, _mode: WritableMode) -> Option<Box<dyn WritableFile>> {
            Some(Box::new(MemoryWritable { data: Vec::new(), pos: 0 }))
        }
        fn print(&mut self, text: &str) {
            self.printed.push(text.to_string());
        }
        fn assert_current(&self) -> Result<(), String> {
            Ok(())
        }
    }

    fn words(values: &[i32]) -> Vec<u8> {
        values.iter().flat_map(|v| v.to_le_bytes()).collect()
    }

    #[test]
    fn read_open_and_seek_roundtrip() {
        let mut mounted = HashMap::new();
        mounted.insert("test.txt".to_string(), b"hello".to_vec());
        let services = TestServices { mounted, printed: vec![] };
        let mut files = QvmFiles::new(services);
        let mut memory = QvmMemory::new(vec![0u8; 512]).unwrap();
        memory.write_bytes(16, b"test.txt\0").unwrap();
        // Open mode 0 with destination at 100.
        let trap = words(&[10, 16, 100, 0]);
        let out = qvm_file_syscall(QvmRole::Qagame, Some(10), &trap, &mut memory, &mut files).unwrap();
        assert_eq!(out, Some(5));
        let slot_bytes = memory.bytes().to_vec();
        let slot = i32::from_le_bytes(slot_bytes[100..104].try_into().unwrap());
        assert!(slot >= 1);
        // FS_READ (trap 11) into 200 length 5 slot.
        let trap = words(&[11, 200, 5, slot]);
        let out = qvm_file_syscall(QvmRole::Qagame, Some(11), &trap, &mut memory, &mut files).unwrap();
        assert_eq!(out, Some(0));
        assert_eq!(&memory.bytes()[200..205], b"hello");
        // Unhandled trap returns None.
        let trap = words(&[300]);
        let out = qvm_file_syscall(QvmRole::Qagame, Some(300), &trap, &mut memory, &mut files).unwrap();
        assert_eq!(out, None);
    }

    #[test]
    fn immutable_and_path_guards() {
        let services = TestServices { mounted: HashMap::new(), printed: vec![] };
        let mut files = QvmFiles::new(services);
        let mut memory = QvmMemory::new(vec![0u8; 512]).unwrap();
        memory.write_bytes(16, b"evil.qvm\0").unwrap();
        let trap = words(&[10, 16, 100, 1]);
        let out = qvm_file_syscall(QvmRole::Qagame, Some(10), &trap, &mut memory, &mut files).unwrap();
        assert_eq!(out, Some(-1));
        assert_eq!(files.services().printed[0], "WARNING: evil.qvm is not a mutable name\n");
        memory.write_bytes(16, b"../escape\0").unwrap();
        let trap = words(&[10, 16, 100, 0]);
        let out = qvm_file_syscall(QvmRole::Qagame, Some(10), &trap, &mut memory, &mut files).unwrap();
        assert_eq!(out, Some(-1));
    }
}

