// SPDX-License-Identifier: GPL-2.0-or-later
//! PAK archive header and directory kernels.
//! Port of `src/content/archive/pak.ts` + the range/path helpers in
//! `src/content/archive/types.ts`. `decodeArchive`/`readEntry` route
//! through the host archive handle and are not ported.

/// `ArchiveError` in `content/archive/types.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct ArchiveError {
    pub source: String,
    pub offset: i64,
    pub message: String,
}

impl ArchiveError {
    pub fn new(source: &str, offset: i64, message: &str) -> Self {
        Self {
            source: source.to_owned(),
            offset,
            message: message.to_owned(),
        }
    }
}

/// `checkRange` in `content/archive/types.ts`.
pub fn check_range(source: &str, size: i64, offset: i64, length: i64) -> Result<(), ArchiveError> {
    if offset < 0 || length < 0 || offset > size - length {
        return Err(ArchiveError::new(
            source,
            offset,
            &format!("range of {length} bytes exceeds {size}-byte source"),
        ));
    }
    Ok(())
}

/// `tryNormalizeEntryPath` in `content/archive/types.ts`.
pub fn try_normalize_entry_path(path: &str) -> Option<String> {
    let separated = path.replace('\\', "/");
    if separated.contains('\0') || separated.contains(':') {
        return None;
    }
    let mut parts: Vec<&str> = Vec::new();
    for part in separated.split('/') {
        if part.is_empty() || part == "." {
            continue;
        }
        if part == ".." {
            if parts.is_empty() {
                return None;
            }
            parts.pop();
        } else {
            parts.push(part);
        }
    }
    if parts.is_empty() {
        return None;
    }
    let mut normalized = parts.join("/");
    if separated.ends_with('/') {
        normalized.push('/');
    }
    Some(normalized)
}

/// `normalizeEntryPath` in `content/archive/types.ts`.
pub fn normalize_entry_path(path: &str) -> Result<String, String> {
    try_normalize_entry_path(path).ok_or_else(|| format!("Unsafe archive member path: {path:?}"))
}

/// `normalizeEntryPath` vs `compareEntryPath` fold. `comparison` is
/// `"case-insensitive"`, `"exact"`, or the default ASCII fold.
pub fn compare_entry_path(path: &str, comparison: &str) -> Result<String, String> {
    let normalized = normalize_entry_path(path)?;
    if comparison == "case-insensitive" {
        Ok(normalized.to_lowercase())
    } else if comparison == "exact" {
        Ok(normalized)
    } else {
        Ok(normalized
            .chars()
            .map(|c| if c.is_ascii_uppercase() { c.to_ascii_lowercase() } else { c })
            .collect())
    }
}

/// PAK directory entry (`PakEntry` in `content/archive/types.ts`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PakEntry {
    pub ordinal: usize,
    pub path: String,
    pub raw_path: String,
    pub byte_length: i32,
    pub data_offset: i32,
    pub is_directory: bool,
}

/// `readPakHeader` in `content/archive/pak.ts`.
pub fn read_pak_header(bytes: &[u8], source: &str, file_size: i64) -> Result<(i64, i64), ArchiveError> {
    if bytes.len() < 12 || &bytes[..4] != b"PACK" {
        return Err(ArchiveError::new(
            source,
            0,
            "PAK header must start with PACK",
        ));
    }
    let offset = i32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]) as i64;
    let byte_length = i32::from_le_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]) as i64;
    check_range(source, file_size, offset, byte_length)?;
    if offset < 12 || byte_length % 64 != 0 {
        return Err(ArchiveError::new(
            source,
            offset,
            "invalid PACK directory range",
        ));
    }
    Ok((offset, byte_length))
}

/// `readPakDirectory` in `content/archive/pak.ts`: 64-byte entries,
/// NUL-terminated 56-byte paths; unaddressable members are skipped.
pub fn read_pak_directory(
    bytes: &[u8],
    source: &str,
    file_size: i64,
) -> Result<Vec<PakEntry>, ArchiveError> {
    let (offset, byte_length) = read_pak_header(bytes, source, file_size)?;
    let offset = offset as usize;
    let byte_length = byte_length as usize;
    if offset + byte_length > bytes.len() {
        return Err(ArchiveError::new(
            source,
            offset as i64,
            "PACK directory exceeds archive",
        ));
    }
    let directory = &bytes[offset..offset + byte_length];
    let mut entries = Vec::new();
    for chunk in directory.chunks_exact(64) {
        let raw_end = chunk.iter().position(|&b| b == 0).unwrap_or(56);
        let raw_path = String::from_utf8_lossy(&chunk[..raw_end.min(56)]).into_owned();
        let data_offset = i32::from_le_bytes([chunk[56], chunk[57], chunk[58], chunk[59]]);
        let byte_len = i32::from_le_bytes([chunk[60], chunk[61], chunk[62], chunk[63]]);
        check_range(source, file_size, data_offset as i64, byte_len as i64)?;
        let Some(path) = try_normalize_entry_path(&raw_path) else {
            continue;
        };
        entries.push(PakEntry {
            ordinal: entries.len(),
            is_directory: path.ends_with('/'),
            path,
            raw_path,
            byte_length: byte_len,
            data_offset,
        });
    }
    Ok(entries)
}

/// Directory-byte variant of `readPakDirectory`: the caller supplies
/// exactly the directory bytes plus the absolute directory offset above
/// them (and the whole-archive size for data-range checks), so on-demand
/// sources never buffer entry payloads.
pub fn read_pak_directory_bytes(
    directory: &[u8],
    source: &str,
    file_size: i64,
    offset: i64,
) -> Result<Vec<PakEntry>, ArchiveError> {
    if directory.len() % 64 != 0 {
        return Err(ArchiveError::new(source, offset, "invalid PACK directory range"));
    }
    check_range(source, file_size, offset, directory.len() as i64)?;
    let mut entries = Vec::new();
    for chunk in directory.chunks_exact(64) {
        let raw_end = chunk.iter().position(|&b| b == 0).unwrap_or(56);
        let raw_path = String::from_utf8_lossy(&chunk[..raw_end.min(56)]).into_owned();
        let data_offset = i32::from_le_bytes([chunk[56], chunk[57], chunk[58], chunk[59]]);
        let byte_len = i32::from_le_bytes([chunk[60], chunk[61], chunk[62], chunk[63]]);
        check_range(source, file_size, data_offset as i64, byte_len as i64)?;
        let Some(path) = try_normalize_entry_path(&raw_path) else {
            continue;
        };
        entries.push(PakEntry {
            ordinal: entries.len(),
            is_directory: path.ends_with('/'),
            path,
            raw_path,
            byte_length: byte_len,
            data_offset,
        });
    }
    Ok(entries)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn build_pak(entries: &[(&str, i32, i32)]) -> (Vec<u8>, i64) {
        let mut bytes = b"PACK".to_vec();
        let offset = 12u32;
        let length = (entries.len() * 64) as u32;
        bytes.extend(offset.to_le_bytes());
        bytes.extend(length.to_le_bytes());
        let mut directory = Vec::new();
        for (path, off, len) in entries {
            let mut entry = vec![0u8; 64];
            entry[..path.len()].copy_from_slice(path.as_bytes());
            entry[56..60].copy_from_slice(&off.to_le_bytes());
            entry[60..64].copy_from_slice(&len.to_le_bytes());
            directory.extend(entry);
        }
        bytes.extend(directory);
        let file = bytes.len() as i64;
        let data_len = entries.iter().map(|e| e.2 as usize).sum::<usize>();
        bytes.resize(bytes.len() + data_len, 0);
        (bytes, file)
    }

    #[test]
    fn pak_header() {
        let (bytes, file) = build_pak(&[("a.txt", 12, 4)]);
        let (offset, len) = read_pak_header(&bytes, "test.pak", file).unwrap();
        assert_eq!(offset, 12);
        assert_eq!(len, 64);
        assert!(read_pak_header(b"NOPE", "test.pak", 4).is_err());
    }

    #[test]
    fn pak_directory_roundtrip() {
        let (bytes, file) = build_pak(&[("a.txt", 76, 4), ("b/../c.txt", 80, 2)]);
        let entries = read_pak_directory(&bytes, "test.pak", file).unwrap();
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].path, "a.txt");
        assert_eq!(entries[0].ordinal, 0);
        assert_eq!(entries[1].path, "c.txt");
        assert_eq!(entries[1].ordinal, 1);
    }

    #[test]
    fn path_norm() {
        assert_eq!(try_normalize_entry_path("a/../b"), Some("b".to_owned()));
        assert_eq!(try_normalize_entry_path("../b"), None);
        assert_eq!(try_normalize_entry_path("a/b/"), Some("a/b/".to_owned()));
        assert_eq!(try_normalize_entry_path("a:b"), None);
        assert_eq!(compare_entry_path("A/B", "exact").unwrap(), "A/B");
        assert_eq!(compare_entry_path("A/B", "case-insensitive").unwrap(), "a/b");
    }

    #[test]
    fn range_bounds() {
        assert!(check_range("s", 100, 0, 100).is_ok());
        assert!(check_range("s", 100, 90, 20).is_err());
        assert!(check_range("s", 100, -1, 10).is_err());
    }
}
