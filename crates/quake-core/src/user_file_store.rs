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
    file: Option<File>,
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
            file: Some(file),
            mode,
            path,
            position,
            closed: false,
            print,
        }
    }

    fn live(&self) -> Result<(), String> {
        if self.closed || self.file.is_none() {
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
            let write_result = {
                let file = self
                    .file
                    .as_mut()
                    .ok_or_else(|| "Writable file is closed".to_string())?;
                if self.mode == WritableFileMode::Write {
                    file.seek(SeekFrom::Start(self.position))
                        .and_then(|_| file.write(&bytes[offset..]))
                } else {
                    file.write(&bytes[offset..])
                }
            };
            let written = match write_result {
                Ok(written) => written,
                Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(error) => return Err(error.to_string()),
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
        if self.closed || self.file.is_none() {
            return -1;
        }
        let base = match origin {
            WritableSeekOrigin::Current => match i64::try_from(self.position) {
                Ok(value) => value,
                Err(_) => return -1,
            },
            WritableSeekOrigin::End => match i64::try_from(self.file_len()) {
                Ok(value) => value,
                Err(_) => return -1,
            },
            WritableSeekOrigin::Set => 0,
        };
        let Some(position) = base.checked_add(offset) else {
            return -1;
        };
        if position < 0 {
            return -1;
        }
        self.position = position as u64;
        0
    }

    /// Closes (idempotent; drops the underlying OS descriptor immediately).
    pub fn close(&mut self) {
        self.closed = true;
        self.file = None;
    }

    /// Whether the file was closed.
    pub fn is_closed(&self) -> bool {
        self.closed
    }

    fn file_len(&self) -> u64 {
        self.file
            .as_ref()
            .and_then(|file| file.metadata().ok())
            .map(|m| m.len())
            .unwrap_or(0)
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
        let file = match options.open(&target) {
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
