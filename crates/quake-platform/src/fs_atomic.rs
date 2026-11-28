// SPDX-License-Identifier: GPL-2.0-or-later
//! Atomic file writes + contained-parent traversal.
//! Ports of `writeAtomic` (`src/core/files/atomic.ts`) and
//! `openContainedParent` (`src/core/files/contained.ts`).

use quake_foundation::contained_file_parts;
use std::fs::OpenOptions;
use std::io::Write;
use std::path::Path;

/// A random UUID v4 string (`crypto.randomUUID()` shape).
fn random_uuid() -> String {
    use std::io::Read;
    use std::sync::atomic::{AtomicU64, Ordering};
    static FALLBACK_COUNTER: AtomicU64 = AtomicU64::new(1);
    let mut bytes = [0u8; 16];
    let got_urandom = std::fs::File::open("/dev/urandom")
        .and_then(|mut file| file.read_exact(&mut bytes))
        .is_ok();
    if !got_urandom {
        // Fall back to a time + PID + monotonic counter mix when no entropy device is readable.
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| (d.as_nanos() as u64) ^ ((std::process::id() as u64) << 32))
            .unwrap_or(0x9e37_79b9);
        let seq = FALLBACK_COUNTER.fetch_add(1, Ordering::Relaxed);
        bytes[..8].copy_from_slice(&(now ^ seq.wrapping_mul(0x9e37_79b9_7f4a_7c15)).to_le_bytes());
        bytes[8..].copy_from_slice(&(now ^ seq ^ 0x51f1_5abc_dead_beef).to_le_bytes());
    }
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    format!(
        "{:02x}{:02x}{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        bytes[0], bytes[1], bytes[2], bytes[3], bytes[4], bytes[5], bytes[6], bytes[7], bytes[8], bytes[9],
        bytes[10], bytes[11], bytes[12], bytes[13], bytes[14], bytes[15]
    )
}

/// `writeAtomic`: write `contents` to `path` through a synced temp file.
pub fn write_atomic(path: &Path, contents: &[u8]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    let temporary = parent.join(format!(".{}.tmp", random_uuid()));
    let result = (|| -> Result<(), String> {
        let mut opts = OpenOptions::new();
        opts.create_new(true).write(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        let mut file = opts.open(&temporary).map_err(|error| error.to_string())?;
        file.write_all(contents)
            .map_err(|error| error.to_string())?;
        file.sync_all().map_err(|error| error.to_string())?;
        drop(file);
        std::fs::rename(&temporary, path).map_err(|error| error.to_string())?;
        if let Some(parent) = path.parent() {
            let directory = std::fs::File::open(parent).map_err(|error| error.to_string())?;
            directory.sync_all().map_err(|error| error.to_string())?;
        }
        Ok(())
    })();
    if temporary.exists() {
        let _ = std::fs::remove_file(&temporary);
    }
    result
}

/// `openContainedParent`: walk `root` → `name`'s parent with `O_NOWIN`-free
/// `O_NOFOLLOW` directory descriptors, returning the open parent's file
/// descriptor (as an owned `File`) and the leaf name.
pub fn open_contained_parent(
    root: &Path,
    name: &str,
    create: bool,
) -> Result<(std::fs::File, String), String> {
    #[cfg(not(unix))]
    {
        let _ = (root, name, create);
        return Err(
            "Contained file storage currently requires Unix directory descriptors".to_string(),
        );
    }
    #[cfg(unix)]
    {
        open_contained_parent_unix(root, name, create)
    }
}

#[cfg(unix)]
fn open_dir_nofollow(path: &std::path::Path) -> Result<std::fs::File, String> {
    use std::os::unix::fs::OpenOptionsExt;
    OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW)
        .open(path)
        .map_err(|error| error.to_string())
}

#[cfg(unix)]
fn open_contained_parent_unix(
    root: &Path,
    name: &str,
    create: bool,
) -> Result<(std::fs::File, String), String> {
    use std::ffi::CString;
    use std::os::unix::io::{AsRawFd, FromRawFd};
    let parts = contained_file_parts(name)?;
    let leaf = parts
        .last()
        .cloned()
        .ok_or_else(|| "File path has no filename".to_string())?;
    let mut descriptor = open_dir_nofollow(root)?;
    for part in &parts[..parts.len() - 1] {
        let c_part = CString::new(part.as_str())
            .map_err(|_| "Directory segment contains interior NUL byte".to_string())?;
        if create {
            let rc = unsafe { libc::mkdirat(descriptor.as_raw_fd(), c_part.as_ptr(), 0o700) };
            if rc != 0 {
                let err = std::io::Error::last_os_error();
                if err.kind() != std::io::ErrorKind::AlreadyExists {
                    return Err(format!("{err}"));
                }
            }
        }
        let next_fd = unsafe {
            libc::openat(
                descriptor.as_raw_fd(),
                c_part.as_ptr(),
                libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC,
            )
        };
        if next_fd < 0 {
            return Err(format!("{}", std::io::Error::last_os_error()));
        }
        let next = unsafe { std::fs::File::from_raw_fd(next_fd) };
        drop(descriptor);
        descriptor = next;
    }
    Ok((descriptor, leaf))
}
