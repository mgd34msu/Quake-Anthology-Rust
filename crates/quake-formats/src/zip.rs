// SPDX-License-Identifier: GPL-2.0-or-later
//! ZIP archive metadata. Port of the pure parsing core of
//! `src/content/archive/zip.ts`, `types.ts` (end-of-central-directory
//! record scan, central header fields, path normalization).
//! DEFLATE decompression stays host-bound (no `flate2` dependency).

/// ZIP tail scan length: 22 + 0xffff.
pub const ZIP_TAIL_LENGTH: usize = 22 + 0xffff;
/// ZIP end-of-central-directory signature.
pub const EOCD_SIGNATURE: u32 = 0x06054b50;
/// ZIP central-directory signature.
pub const CENTRAL_SIGNATURE: u32 = 0x02014b50;
/// PAK header length.
pub const PAK_HEADER: usize = 12;
/// PAK directory entry length.
pub const PAK_ENTRY: usize = 64;

/// ZIP directory: offsets/sizes only (data stays compressed).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ZipDirectory {
    pub offset: u32,
    pub byte_length: u32,
    pub entry_count: u16,
    pub prefix_length: u32,
}
/// Central entry metadata.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ZipEntry {
    pub path: String,
    pub raw_path: String,
    pub is_directory: bool,
    pub flags: u16,
    pub compression_method: u16,
    pub crc32: u32,
    pub compressed_size: u32,
    pub byte_length: u32,
    pub local_header_offset: u32,
}

/// Find the end-of-central-directory record in a tail window.
/// Returns None when absent.
pub fn find_eocd(tail: &[u8]) -> Option<usize> {
    if tail.len() < 22 {
        return None;
    }
    for offset in (0..=tail.len() - 22).rev() {
        let signature = u32::from_le_bytes([
            tail[offset],
            tail[offset + 1],
            tail[offset + 2],
            tail[offset + 3],
        ]);
        if signature != EOCD_SIGNATURE {
            continue;
        }
        let comment_length = u16::from_le_bytes([tail[offset + 20], tail[offset + 21]]) as usize;
        if offset + 22 + comment_length == tail.len() {
            return Some(offset);
        }
    }
    None
}

/// Parse an end-of-central-directory record at `offset`.
/// Returns None for multi-disk / ZIP64 forms (unsupported).
pub fn read_eocd(tail: &[u8], offset: usize, file_size: usize) -> Option<ZipDirectory> {
    if offset + 22 > tail.len() {
        return None;
    }
    let u16_at =
        |index: usize| u16::from_le_bytes([tail[offset + index], tail[offset + index + 1]]) as u32;
    let u32_at = |index: usize| {
        u32::from_le_bytes([
            tail[offset + index],
            tail[offset + index + 1],
            tail[offset + index + 2],
            tail[offset + index + 3],
        ])
    };
    let disk = u16_at(4);
    let central_disk = u16_at(6);
    let disk_entries = u16_at(8);
    let entry_count = u16_at(10);
    let byte_length = u32_at(12);
    let relative_offset = u32_at(16);
    if disk != 0 || central_disk != 0 || disk_entries != entry_count {
        return None;
    }
    if entry_count == 0xffff || byte_length == 0xffffffff || relative_offset == 0xffffffff {
        return None;
    }
    let end_offset = (file_size - tail.len() + offset) as u64;
    if relative_offset as u64 + byte_length as u64 > end_offset {
        return None;
    }
    let prefix_length = end_offset as u32 - relative_offset - byte_length;
    Some(ZipDirectory {
        offset: relative_offset + prefix_length,
        byte_length,
        entry_count: entry_count as u16,
        prefix_length,
    })
}

/// Range valid: offset+length within size.
pub fn check_range(size: usize, offset: u32, length: u32) -> bool {
    (offset as usize)
        .checked_add(length as usize)
        .map(|end| end <= size)
        .unwrap_or(false)
}

/// Normalize an entry path: backslash -> slash, collapse `.`/empty, pop `..`.
/// None when unsafe (NUL/colon/escaping root/empty).
pub fn normalize_entry_path(path: &str) -> Option<String> {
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
    let mut out = parts.join("/");
    if separated.ends_with('/') {
        out.push('/');
    }
    Some(out)
}

/// PAK directory valid: offset >= 12 and length % 64 == 0.
pub fn pak_directory_valid(offset: u32, byte_length: u32) -> bool {
    offset >= PAK_HEADER as u32 && byte_length.is_multiple_of(PAK_ENTRY as u32)
}

/// Stored-entry consistency: sizes agree when method 0.
pub fn stored_sizes_ok(compression_method: u16, compressed_size: u32, byte_length: u32) -> bool {
    compression_method != 0 || compressed_size == byte_length
}

fn at_u16(bytes: &[u8], offset: usize) -> u16 {
    u16::from_le_bytes([bytes[offset], bytes[offset + 1]])
}

fn at_u32(bytes: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes([bytes[offset], bytes[offset + 1], bytes[offset + 2], bytes[offset + 3]])
}

/// `readZipDirectory`: parse and validate the central directory.
/// Entries with unaddressable paths are skipped, matching the TS behavior.
pub fn read_zip_directory(bytes: &[u8], directory: &ZipDirectory) -> Result<Vec<ZipEntry>, String> {
    let start = directory.offset as usize;
    if start > bytes.len() {
        return Err("central directory offset out of range".to_string());
    }
    let mut reader = start;
    let mut entries = Vec::new();
    for _ in 0..directory.entry_count {
        if reader + 46 > bytes.len() {
            return Err("truncated central header".to_string());
        }
        let header = &bytes[reader..reader + 46];
        if at_u32(header, 0) != CENTRAL_SIGNATURE {
            return Err("invalid central directory signature".to_string());
        }
        let flags = at_u16(header, 8);
        let compression_method = at_u16(header, 10);
        let crc32 = at_u32(header, 16);
        let compressed_size = at_u32(header, 20);
        let byte_length = at_u32(header, 24);
        let name_length = at_u16(header, 28) as usize;
        let extra_length = at_u16(header, 30) as u32;
        let comment_length = at_u16(header, 32) as u32;
        let disk = at_u16(header, 34);
        let local_offset = at_u32(header, 42);
        if compressed_size == u32::MAX || byte_length == u32::MAX || local_offset == u32::MAX {
            return Err("ZIP64 entry is unsupported".to_string());
        }
        if disk != 0 {
            return Err("entry starts on another disk".to_string());
        }
        if flags & 1 != 0 {
            return Err("encrypted entry is unsupported".to_string());
        }
        if compression_method != 0 && compression_method != 8 {
            return Err(format!("unsupported compression method {compression_method}"));
        }
        if compression_method == 0 && compressed_size != byte_length {
            return Err("stored entry sizes disagree".to_string());
        }
        let local_header_offset = local_offset + directory.prefix_length;
        if !check_range(bytes.len(), local_header_offset, 30) {
            return Err("local header out of range".to_string());
        }
        reader += 46;
        if reader + name_length > bytes.len() {
            return Err("truncated entry name".to_string());
        }
        let raw_path = String::from_utf8_lossy(&bytes[reader..reader + name_length]).into_owned();
        reader += name_length + (extra_length as usize) + (comment_length as usize);
        let Some(path) = normalize_entry_path(&raw_path) else {
            continue;
        };
        entries.push(ZipEntry {
            path: path.clone(),
            is_directory: path.ends_with('/'),
            raw_path,
            flags,
            compression_method,
            crc32,
            compressed_size,
            byte_length,
            local_header_offset,
        });
    }
    if reader != start + directory.byte_length as usize {
        return Err("central directory size disagrees with entry count".to_string());
    }
    Ok(entries)
}

/// Local header variable part returned by `readZipLocalHeader`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ZipLocalVariable {
    pub name_length: u16,
    pub byte_length: u32,
}

/// `readZipLocalHeader`: validate the 30-byte local header against the
/// central entry, tolerating the descriptor form (flag bit 3).
pub fn read_zip_local_header(bytes: &[u8], entry: &ZipEntry) -> Result<ZipLocalVariable, String> {
    if bytes.len() < 30 {
        return Err("truncated local header".to_string());
    }
    if at_u32(bytes, 0) != 0x04034b50 {
        return Err("invalid local file header signature".to_string());
    }
    let flags = at_u16(bytes, 6);
    let method = at_u16(bytes, 8);
    let crc32 = at_u32(bytes, 14);
    let compressed_size = at_u32(bytes, 18);
    let byte_length = at_u32(bytes, 22);
    if ((flags ^ entry.flags) & 0x7fff) != 0 || method != entry.compression_method {
        return Err("local header disagrees with central directory".to_string());
    }
    let uses_descriptor = flags & 8 != 0;
    if ((!uses_descriptor || crc32 != 0) && crc32 != entry.crc32)
        || ((!uses_descriptor || compressed_size != 0) && compressed_size != entry.compressed_size)
        || ((!uses_descriptor || byte_length != 0) && byte_length != entry.byte_length)
    {
        return Err("local sizes or CRC disagree with central directory".to_string());
    }
    let name_length = at_u16(bytes, 26);
    let extra_length = at_u16(bytes, 28) as u32;
    Ok(ZipLocalVariable { name_length, byte_length: name_length as u32 + extra_length })
}

/// `zipDataOffset`: verify the variable part carries the central name and
/// return the data offset (caller bounds data by the compressed size).
pub fn zip_data_offset(variable: &[u8], entry: &ZipEntry) -> Result<usize, String> {
    if variable.len() < entry.raw_path.len()
        || &variable[..entry.raw_path.len()] != entry.raw_path.as_bytes()
    {
        return Err("local entry name disagrees with central directory".to_string());
    }
    Ok(entry.local_header_offset as usize + 30 + variable.len())
}

#[cfg(test)]
mod zip_tests {
    use super::*;

    #[test]
    fn correct() {
        assert_eq!(PAK_HEADER, 12);
        assert_eq!(PAK_ENTRY, 64);
        assert!(pak_directory_valid(12, 64));
        assert!(!pak_directory_valid(0, 64));
        assert!(!pak_directory_valid(12, 63));
        assert!(stored_sizes_ok(0, 10, 10));
        assert!(!stored_sizes_ok(0, 9, 10));
        assert!(stored_sizes_ok(8, 9, 10));
        assert_eq!(ZIP_TAIL_LENGTH, 22 + 0xffff);
        assert_eq!(EOCD_SIGNATURE, 0x06054b50);
        assert_eq!(CENTRAL_SIGNATURE, 0x02014b50);
    }

    #[test]
    fn normalize() {
        assert_eq!(normalize_entry_path("a/b"), Some("a/b".to_string()));
        assert_eq!(normalize_entry_path("a\\b"), Some("a/b".to_string()));
        assert_eq!(normalize_entry_path("a/./b/"), Some("a/b/".to_string()));
        assert_eq!(normalize_entry_path("a/../b"), Some("b".to_string()));
        assert_eq!(normalize_entry_path("../escape"), None);
        assert_eq!(normalize_entry_path(""), None);
        assert_eq!(normalize_entry_path("a:b"), None);
        assert_eq!(normalize_entry_path("a\0b"), None);
    }

    fn make_tail(with_comment: bool) -> Vec<u8> {
        let mut tail = vec![0u8; 100];
        let at = tail.len() - if with_comment { 22 + 4 } else { 22 };
        tail[at..at + 4].copy_from_slice(&EOCD_SIGNATURE.to_le_bytes());
        tail[at + 4..at + 6].copy_from_slice(&0u16.to_le_bytes());
        tail[at + 6..at + 8].copy_from_slice(&0u16.to_le_bytes());
        tail[at + 8..at + 10].copy_from_slice(&2u16.to_le_bytes());
        tail[at + 10..at + 12].copy_from_slice(&2u16.to_le_bytes());
        tail[at + 12..at + 16].copy_from_slice(&64u32.to_le_bytes());
        tail[at + 16..at + 20].copy_from_slice(&0u32.to_le_bytes());
        if with_comment {
            tail[at + 20..at + 22].copy_from_slice(&4u16.to_le_bytes());
            tail[at + 22..at + 26].copy_from_slice(b"comm");
        }
        tail
    }

    fn entry(flags: u16, method: u16, crc: u32, csize: u32, size: u32, offset: u32, path: &str) -> ZipEntry {
        ZipEntry {
            path: normalize_entry_path(path).unwrap(),
            raw_path: path.to_string(),
            is_directory: path.ends_with('/'),
            flags,
            compression_method: method,
            crc32: crc,
            compressed_size: csize,
            byte_length: size,
            local_header_offset: offset,
        }
    }

    fn central_record(
        name: &str,
        flags: u16,
        method: u16,
        crc: u32,
        csize: u32,
        size: u32,
        offset: u32,
    ) -> Vec<u8> {
        let mut record = vec![0u8; 46];
        record[0..4].copy_from_slice(&CENTRAL_SIGNATURE.to_le_bytes());
        record[8..10].copy_from_slice(&flags.to_le_bytes());
        record[10..12].copy_from_slice(&method.to_le_bytes());
        record[16..20].copy_from_slice(&crc.to_le_bytes());
        record[20..24].copy_from_slice(&csize.to_le_bytes());
        record[24..28].copy_from_slice(&size.to_le_bytes());
        record[28..30].copy_from_slice(&(name.len() as u16).to_le_bytes());
        record[42..46].copy_from_slice(&offset.to_le_bytes());
        record.extend_from_slice(name.as_bytes());
        record
    }

    #[test]
    fn central_directory_parses_and_filters() {
        let mut blob = central_record("progs.dat", 0, 0, 7, 10, 10, 0);
        blob.extend(central_record("../evil", 0, 0, 7, 10, 10, 0));
        blob.extend(central_record("dir/", 0, 0, 0, 0, 0, 0));
        let dir = ZipDirectory { offset: 0, byte_length: blob.len() as u32, entry_count: 3, prefix_length: 0 };
        let entries = read_zip_directory(&blob, &dir).expect("entries");
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].path, "progs.dat");
        assert_eq!(entries[0].raw_path, "progs.dat");
        assert!(entries[1].is_directory);
    }

    #[test]
    fn central_directory_rejects_bad_entries() {
        let mut encrypted = central_record("a.txt", 1, 0, 7, 10, 10, 0);
        let dir = ZipDirectory { offset: 0, byte_length: encrypted.len() as u32, entry_count: 1, prefix_length: 0 };
        assert!(read_zip_directory(&encrypted, &dir).is_err());
        let mut other_disk = central_record("a.txt", 0, 0, 7, 10, 10, 0);
        other_disk[34] = 1;
        assert!(read_zip_directory(&other_disk, &dir).is_err());
        let zip64 = central_record("a.txt", 0, 0, 7, u32::MAX, 10, 0);
        assert!(read_zip_directory(&zip64, &dir).is_err());
        let mismatched = central_record("a.txt", 0, 0, 7, 9, 10, 0);
        assert!(read_zip_directory(&mismatched, &dir).is_err());
        let mut bad_sig = central_record("a.txt", 0, 0, 7, 10, 10, 0);
        bad_sig[0] = 0;
        assert!(read_zip_directory(&bad_sig, &dir).is_err());
        // Size disagreement after valid entries.
        let mut trailing = central_record("a.txt", 0, 0, 7, 10, 10, 0);
        trailing.extend(central_record("b.txt", 0, 0, 7, 10, 10, 0));
        let dir2 = ZipDirectory { offset: 0, byte_length: trailing.len() as u32, entry_count: 1, prefix_length: 0 };
        assert!(read_zip_directory(&trailing, &dir2).is_err());
    }

    #[test]
    fn local_header_and_data_offset() {
        let e = entry(0, 0, 7, 10, 10, 0, "progs.dat");
        let mut local = vec![0u8; 30];
        local[0..4].copy_from_slice(&0x04034b50u32.to_le_bytes());
        local[14..18].copy_from_slice(&7u32.to_le_bytes());
        local[18..22].copy_from_slice(&10u32.to_le_bytes());
        local[22..26].copy_from_slice(&10u32.to_le_bytes());
        local[26..28].copy_from_slice(&9u16.to_le_bytes());
        let variable = read_zip_local_header(&local, &e).expect("local");
        assert_eq!(variable.name_length, 9);
        assert_eq!(variable.byte_length, 9);
        let variable_bytes = b"progs.dat";
        let data_offset = zip_data_offset(variable_bytes, &e).expect("offset");
        assert_eq!(data_offset, 30 + 9);
        assert!(zip_data_offset(b"progs.daX", &e).is_err());
    }

    #[test]
    fn eocd() {
        let tail = make_tail(false);
        let found = find_eocd(&tail).expect("eocd");
        let dir = read_eocd(&tail, found, tail.len()).expect("dir");
        assert_eq!(dir.entry_count, 2);
        assert_eq!(dir.byte_length, 64);
        let tail2 = make_tail(true);
        assert!(find_eocd(&tail2).is_some());
        let tail3 = vec![0u8; 100];
        assert!(find_eocd(&tail3).is_none());
        let mut multi = make_tail(false);
        let found = find_eocd(&multi).unwrap();
        multi[found + 4] = 1;
        assert!(read_eocd(&multi, found, multi.len()).is_none());
    }
}
