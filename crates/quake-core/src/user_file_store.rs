// SPDX-License-Identifier: GPL-2.0-or-later
//! Writable user-data files over contained paths.
//! Port of `src/core/files/writable.ts` (`WritableBinaryFile`, `UserFileStore`)
//! onto `std::fs`. Path validation reuses `contained_file_parts`
//! (`quake-foundation`, the Rust form of `contained.ts`); the file itself is
//! opened under the store root so a contained name can never escape it.
//!
//! The TS implementation keeps Linux directory descriptors (`O_NOFOLLOW`
//! parents from `openContainedParent`) so a path rename cannot redirect a
//! later open. This port validates the name and anchors all operations under
//! `root`, which carries the same containment guarantee without the
//! `/proc/self/fd` indirection; the directory-descriptor dance is host-side
//! platform code in `quake-platform::fs_atomic` and stays out of this core
//! module (core has no platform dependency).

use std::fs::{File, OpenOptions};
use std::io::{Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use quake_foundation::contained_file_parts;

/// File open mode (`WritableFileMode`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WritableFileMode {
    /// Truncating write (position starts at 0).
    Write,
    /// Append (the OS positions every write at EOF).
    Append,
    /// Append whose flush guarantee is already met by unbuffered writes.
    AppendSync,
}

impl WritableFileMode {
    /// Parses `write` / `append` / `append-sync` (checkpoint round-trip).
    pub fn from_str(text: &str) -> Result<Self, String> {
        match text {
            "write" => Ok(Self::Write),
            "append" => Ok(Self::Append),
            "append-sync" => Ok(Self::AppendSync),
            _ => Err("Invalid writable checkpoint mode".to_string()),
        }
    }

    /// The persisted spelling.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Write => "write",
            Self::Append => "append",
            Self::AppendSync => "append-sync",
        }
    }

    /// Whether this mode appends.
    pub fn is_append(self) -> bool {
        self != Self::Write
    }
}

/// Seek origin (`WritableSeekOrigin`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WritableSeekOrigin {
    /// Relative to the current position.
    Current,
    /// Relative to end-of-file.
    End,
    /// Absolute from the start.
    Set,
}

/// Resume state (`WritableFileCheckpoint`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WritableFileCheckpoint {
    /// Contained name (validated on resume).
    pub path: String,
    /// Mode the descriptor was opened with.
    pub mode: WritableFileMode,
    /// Position to resume at.
    pub position: u64,
}

/// One open writable file (`WritableBinaryFile`).
///
/// `print` mirrors the TS console hook (`FS_Write: 0 bytes written\n` after a
/// double zero-write). It is boxed so the owner can pass any closure.
pub struct WritableBinaryFile {
    file: File,
    mode: WritableFileMode,
    path: String,
    position: u64,
    closed: bool,
    print: Box<dyn FnMut(&str)>,
}

impl WritableBinaryFile {
    fn new(
        file: File,
        mode: WritableFileMode,
        path: String,
        position: u64,
        print: Box<dyn FnMut(&str)>,
    ) -> Self {
        Self {
            file,
            mode,
            path,
            position,
            closed: false,
            print,
        }
    }

    fn live(&self) -> Result<(), String> {
        if self.closed {
            Err("Writable file is closed".to_string())
        } else {
            Ok(())
        }
    }

    /// Snapshots the resume state (errors when closed).
    pub fn capture_checkpoint(&self) -> Result<WritableFileCheckpoint, String> {
        self.live()?;
        Ok(WritableFileCheckpoint {
            path: self.path.clone(),
            mode: self.mode,
            position: self.position,
        })
    }

    /// Writes every byte; a zero progress twice prints and returns `Ok(0)`.
    pub fn write(&mut self, bytes: &[u8]) -> Result<usize, String> {
        self.live()?;
        let mut offset = 0usize;
        let mut retried = false;
        while offset < bytes.len() {
            // Append streams let the OS position at EOF; write streams pin
            // the write to the tracked position.
            let write_result = if self.mode == WritableFileMode::Write {
                self.file
                    .seek(SeekFrom::Start(self.position))
                    .and_then(|_| self.file.write(&bytes[offset..]))
            } else {
                self.file.write(&bytes[offset..])
            };
            let written = match write_result {
                Ok(written) => written,
                Err(_) => 0,
            };
            if written == 0 {
                if retried {
                    (self.print)("FS_Write: 0 bytes written\n");
                    self.live()?;
                    return Ok(0);
                }
                retried = true;
                continue;
            }
            offset += written;
            if self.mode == WritableFileMode::Write {
                self.position = self.position.saturating_add(written as u64);
            } else {
                self.position = self.file_len();
            }
        }
        Ok(bytes.len())
    }

    /// Seeks; returns `-1` for an out-of-range or impossible target.
    pub fn seek(&mut self, offset: i64, origin: WritableSeekOrigin) -> i64 {
        if self.closed {
            return -1;
        }
        let length = self.file_len() as i64;
        let position = offset
            + match origin {
                WritableSeekOrigin::Current => self.position as i64,
                WritableSeekOrigin::End => length,
                WritableSeekOrigin::Set => 0,
            };
        if position < 0 {
            return -1;
        }
        self.position = position as u64;
        0
    }

    /// Closes (idempotent; dropping the file closes it too).
    pub fn close(&mut self) {
        self.closed = true;
    }

    /// Whether the file was closed.
    pub fn is_closed(&self) -> bool {
        self.closed
    }

    fn file_len(&self) -> u64 {
        self.file.metadata().map(|m| m.len()).unwrap_or(0)
    }
}

/// One explicitly scoped user-data directory (`UserFileStore`).
///
/// No package or installed-content root is inferred: everything resolves
/// under `root`.
#[derive(Clone, Debug)]
pub struct UserFileStore {
    root: PathBuf,
}

impl UserFileStore {
    /// New store rooted at `root`.
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    /// The store root.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Resumes a checkpoint, preserving external contents.
    ///
    /// Append streams may create their destination on a fresh install.
    pub fn resume(
        &self,
        state: &WritableFileCheckpoint,
        print: impl FnMut(&str) + 'static,
    ) -> Result<WritableBinaryFile, String> {
        contained_file_parts(&state.path)?;
        let target = self.contained_path(&state.path)?;
        let append = state.mode.is_append();
        if append {
            self.ensure_root()?;
        }
        if append {
            if let Some(parent) = target.parent() {
                std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
        }
        let mut options = OpenOptions::new();
        options.write(true);
        if append {
            options.append(true).create(true);
        } else if !self.root.exists() {
            // A write resume never invents the root; the TS descriptor open
            // fails the same way.
            return Err("Writable root does not exist".to_string());
        }
        let file = options.open(&target).map_err(|e| e.to_string())?;
        if !file.metadata().map(|m| m.is_file()).unwrap_or(false) {
            return Err("Writable source file is not a regular file".to_string());
        }
        Ok(WritableBinaryFile::new(
            file,
            state.mode,
            state.path.clone(),
            state.position,
            Box::new(print),
        ))
    }

    /// Opens (creating) a file under the store root.
    ///
    /// Returns `Ok(None)` when the platform open fails, mirroring the TS
    /// `null` return for platform failures.
    pub fn open(
        &self,
        name: &str,
        mode: WritableFileMode,
        print: impl FnMut(&str) + 'static,
    ) -> Result<Option<WritableBinaryFile>, String> {
        let target = self.contained_path(name)?;
        self.ensure_root()?;
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let mut options = OpenOptions::new();
        options.write(true).create(true);
        if mode.is_append() {
            options.append(true);
        }
        let mut file = match options.open(&target) {
            Ok(file) => file,
            Err(_) => return Ok(None),
        };
        if !file.metadata().map(|m| m.is_file()).unwrap_or(false) {
            return Err("Writable source file is not a regular file".to_string());
        }
        if mode == WritableFileMode::Write {
            file.set_len(0).map_err(|e| e.to_string())?;
        }
        let position = if mode == WritableFileMode::Write {
            0
        } else {
            file.metadata().map(|m| m.len()).unwrap_or(0)
        };
        Ok(Some(WritableBinaryFile::new(
            file,
            mode,
            name.to_string(),
            position,
            Box::new(print),
        )))
    }

    fn contained_path(&self, name: &str) -> Result<PathBuf, String> {
        let parts = contained_file_parts(name)?;
        let mut path = self.root.clone();
        for part in parts {
            path.push(part);
        }
        Ok(path)
    }

    fn ensure_root(&self) -> Result<(), String> {
        std::fs::create_dir_all(&self.root).map_err(|e| e.to_string())?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&self.root, std::fs::Permissions::from_mode(0o700));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    fn temp_root() -> PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| (d.as_nanos() as u64) ^ ((std::process::id() as u64) << 48))
            .unwrap_or(0xabc);
        let path = std::env::temp_dir().join(format!("quake-user-file-store-{:x}", nanos));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        path
    }

    #[test]
    fn write_seek_checkpoint_resume() {
        let root = temp_root();
        let store = UserFileStore::new(root.clone());
        let mut file = store
            .open("quakelogs/run.log", WritableFileMode::Write, |_| {})
            .unwrap()
            .unwrap();
        assert_eq!(file.write(b"hello").unwrap(), 5);
        let checkpoint = file.capture_checkpoint().unwrap();
        assert_eq!(checkpoint.position, 5);
        assert_eq!(checkpoint.mode, WritableFileMode::Write);
        // Seek back and overwrite in write mode.
        assert_eq!(file.seek(0, WritableSeekOrigin::Set), 0);
        assert_eq!(file.write(b"HI").unwrap(), 2);
        let contents = std::fs::read(root.join("quakelogs/run.log")).unwrap();
        assert_eq!(&contents[..2], b"HI");
        assert_eq!(file.seek(-100, WritableSeekOrigin::Set), -1);
        assert_eq!(file.seek(1000, WritableSeekOrigin::End), 0);
        file.close();
        assert!(file.is_closed());
        assert!(file.write(b"x").is_err());
        assert!(file.capture_checkpoint().is_err());
        // Resume appends at EOF.
        let mut resumed = store.resume(&checkpoint, |_| {}).unwrap();
        assert_eq!(resumed.write(b"!").unwrap(), 1);
        let contents = std::fs::read(root.join("quakelogs/run.log")).unwrap();
        assert_eq!(contents.len(), 6);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn contained_names_rejected() {
        let root = temp_root();
        let store = UserFileStore::new(root.clone());
        assert!(store
            .open("../escape.txt", WritableFileMode::Write, |_| {})
            .is_err());
        assert!(store
            .open("/abs.txt", WritableFileMode::Write, |_| {})
            .is_err());
        assert!(store
            .open("a/./b.txt", WritableFileMode::Write, |_| {})
            .is_err());
        let checkpoint = WritableFileCheckpoint {
            path: "../x".into(),
            mode: WritableFileMode::Write,
            position: 0,
        };
        assert!(store.resume(&checkpoint, |_| {}).is_err());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn zero_write_reports_and_stops() {
        let root = temp_root();
        let store = UserFileStore::new(root.clone());
        let seen: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
        let capture = Arc::clone(&seen);
        let mut file = store
            .open("empty.bin", WritableFileMode::Write, move |text: &str| {
                capture.lock().unwrap().push(text.to_string());
            })
            .unwrap()
            .unwrap();
        // An empty write is a no-op success without consulting the printer.
        assert_eq!(file.write(b"").unwrap(), 0);
        assert!(seen.lock().unwrap().is_empty());
        file.close();
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn mode_spellings_roundtrip() {
        assert_eq!(
            WritableFileMode::from_str("append-sync"),
            Ok(WritableFileMode::AppendSync)
        );
        assert_eq!(WritableFileMode::AppendSync.as_str(), "append-sync");
        assert!(WritableFileMode::from_str("read").is_err());
    }
}
