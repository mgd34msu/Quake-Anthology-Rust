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
    let mut bytes = [0u8; 16];
    if let Ok(mut file) = std::fs::File::open("/dev/urandom") {
        let _ = file.read_exact(&mut bytes);
    } else {
        // Fall back to a time/counter mix when no entropy device is openable.
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| (d.as_nanos() as u64) ^ ((std::process::id() as u64) << 32))
            .unwrap_or(0x9e37_79b9);
        bytes[..8].copy_from_slice(&now.to_le_bytes());
        bytes[8..].copy_from_slice(&(now ^ 0x51f1_5abc_dead_beef).to_le_bytes());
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
        let mut file = OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&temporary)
            .map_err(|error| error.to_string())?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&temporary, std::fs::Permissions::from_mode(0o600));
        }
        file.write_all(contents).map_err(|error| error.to_string())?;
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

#[cfg(unix)]
const O_DIRECTORY: i32 = 0o0200_0000;
#[cfg(unix)]
const O_NOFOLLOW: i32 = 0o0400_0000;

/// `openContainedParent`: walk `root` → `name`'s parent with `O_NOWIN`-free
/// `O_NOFOLLOW` directory descriptors, returning the open parent's file
/// descriptor (as an owned `File`) and the leaf name.
pub fn open_contained_parent(root: &Path, name: &str, create: bool) -> Result<(std::fs::File, String), String> {
    #[cfg(not(unix))]
    {
        let _ = (root, name, create);
        return Err("Contained file storage currently requires Linux directory descriptors".to_string());
    }
    #[cfg(unix)]
    {
        open_contained_parent_unix(root, name, create)
    }
}

#[cfg(unix)]
fn open_dir_nofollow(path: &std::path::Path) -> Result<std::fs::File, String> {
    use std::os::unix::fs::OpenOptionsExt;
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(O_DIRECTORY | O_NOFOLLOW)
        .open(path)
        .map_err(|error| error.to_string())?;
    // try_clone dups the fd; the original closes on drop, the dup is returned.
    file.try_clone().map_err(|error| error.to_string())
}

#[cfg(unix)]
fn open_contained_parent_unix(root: &Path, name: &str, create: bool) -> Result<(std::fs::File, String), String> {
    use std::os::unix::io::AsRawFd;
    let parts = contained_file_parts(name)?;
    let leaf = parts.last().cloned().ok_or_else(|| "File path has no filename".to_string())?;
    let mut descriptor = open_dir_nofollow(root)?;
    for part in &parts[..parts.len() - 1] {
        let joined = format!("/proc/self/fd/{}/{}", descriptor.as_raw_fd(), part);
        let path = Path::new(&joined);
        if create {
            match std::fs::create_dir(path) {
                Ok(()) => {}
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(error) => return Err(format!("{error}")),
            }
        }
        let next = open_dir_nofollow(path)?;
        drop(descriptor);
        descriptor = next;
    }
    Ok((descriptor, leaf))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_atomically() {
        let root = std::env::temp_dir().join(format!("quake-atomic-{}", random_uuid()));
        let path = root.join("sub").join("cfg.json");
        write_atomic(&path, b"{\"a\":1}").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"{\"a\":1}");
        // A second write replaces the contents.
        write_atomic(&path, b"{}").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"{}");
        // No temp leftovers in the directory.
        let entries: Vec<_> = std::fs::read_dir(path.parent().unwrap())
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_str().unwrap().to_string())
            .collect();
        assert_eq!(entries, vec!["cfg.json".to_string()]);
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn walks_contained_parents() {
        let root = std::env::temp_dir().join(format!("quake-contained-{}", random_uuid()));
        std::fs::create_dir_all(root.join("a").join("b")).unwrap();
        std::fs::File::create(root.join("a").join("b").join("leaf.txt")).unwrap();
        let (parent, leaf) = open_contained_parent(&root, "a/b/leaf.txt", false).unwrap();
        assert_eq!(leaf, "leaf.txt");
        assert!(parent.metadata().unwrap().is_dir());
        let (parent, leaf) = open_contained_parent(&root, "new/deep/leaf.txt", true).unwrap();
        assert_eq!(leaf, "leaf.txt");
        assert!(root.join("new").join("deep").is_dir());
        let _ = parent;
        assert!(open_contained_parent(&root, "../escape", false).is_err());
        assert!(open_contained_parent(&root, "", false).is_err());
        std::fs::remove_dir_all(&root).ok();
    }
}
