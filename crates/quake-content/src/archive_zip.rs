// SPDX-License-Identifier: GPL-2.0-or-later
//! ZIP central-directory and entry kernels.
//! Port of `src/content/archive/zip.ts`. Multi-disk ZIP and ZIP64
//! are rejected exactly like the source. DEFLATE uses `flate2`
//! raw-stream decoding; CRC32 is image-based.

use crate::archive_pak::{check_range, try_normalize_entry_path, ArchiveError};

pub const ZIP_TAIL_LENGTH: usize = 22 + 0xffff;

/// `ZipDirectory` in `content/archive/zip.ts`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ZipDirectory {
    pub offset: i64,
    pub byte_length: i64,
    pub entry_count: u16,
    pub prefix_length: i64,
}

/// `ZipEntry` in `content/archive/types.ts`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ZipEntry {
    pub ordinal: usize,
    pub raw_path: String,
    pub path: String,
    pub byte_length: u32,
    pub compressed_size: u32,
    pub compression_method: u16,
    pub flags: u16,
    pub crc32: u32,
    pub local_header_offset: i64,
    pub is_directory: bool,
}

fn u16le(bytes: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([bytes[at], bytes[at + 1]])
}

fn u32le(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]])
}

/// `readZipTail` in `content/archive/zip.ts`: scan backwards for the
/// end-of-central-directory record.
pub fn read_zip_tail(
    tail: &[u8],
    source: &str,
    file_size: i64,
) -> Result<ZipDirectory, ArchiveError> {
    if tail.len() < 22 {
        return Err(ArchiveError::new(
            source,
            file_size - tail.len() as i64,
            "ZIP end-of-central-directory record not found",
        ));
    }
    for offset in (0..=tail.len() - 22).rev() {
        if u32le(tail, offset) != 0x06054b50 {
            continue;
        }
        if offset + 22 + u16le(tail, offset + 20) as usize != tail.len() {
            continue;
        }
        let disk = u16le(tail, offset + 4);
        let central_disk = u16le(tail, offset + 6);
        let disk_entries = u16le(tail, offset + 8);
        let entry_count = u16le(tail, offset + 10);
        let byte_length = u32le(tail, offset + 12);
        let relative_offset = u32le(tail, offset + 16);
        let end_offset = file_size - tail.len() as i64 + offset as i64;
        if disk != 0 || central_disk != 0 || disk_entries != entry_count {
            return Err(ArchiveError::new(
                source,
                end_offset,
                "multi-disk ZIP is unsupported",
            ));
        }
        if entry_count == 0xffff || byte_length == 0xffffffff || relative_offset == 0xffffffff {
            return Err(ArchiveError::new(
                source,
                end_offset,
                "ZIP64 is unsupported",
            ));
        }
        check_range(
            source,
            end_offset,
            relative_offset as i64,
            byte_length as i64,
        )?;
        let prefix_length = end_offset - relative_offset as i64 - byte_length as i64;
        return Ok(ZipDirectory {
            offset: relative_offset as i64 + prefix_length,
            byte_length: byte_length as i64,
            entry_count,
            prefix_length,
        });
    }
    Err(ArchiveError::new(
        source,
        file_size - tail.len() as i64,
        "ZIP end-of-central-directory record not found",
    ))
}

/// `readZipDirectory` in `content/archive/zip.ts`.
pub fn read_zip_directory(
    bytes: &[u8],
    source: &str,
    directory: &ZipDirectory,
) -> Result<Vec<ZipEntry>, ArchiveError> {
    let mut cursor = directory.offset as usize;
    let mut entries = Vec::new();
    for _ in 0..directory.entry_count {
        if cursor + 46 > bytes.len() || u32le(bytes, cursor) != 0x02014b50 {
            return Err(ArchiveError::new(
                source,
                cursor as i64,
                "invalid central directory signature",
            ));
        }
        let flags = u16le(bytes, cursor + 8);
        let compression_method = u16le(bytes, cursor + 10);
        let crc32 = u32le(bytes, cursor + 16);
        let compressed_size = u32le(bytes, cursor + 20);
        let byte_length = u32le(bytes, cursor + 24);
        let name_length = u16le(bytes, cursor + 28) as usize;
        let extra_length = u16le(bytes, cursor + 30) as usize;
        let comment_length = u16le(bytes, cursor + 32) as usize;
        let disk = u16le(bytes, cursor + 34);
        let local_offset = u32le(bytes, cursor + 42);
        if compressed_size == 0xffffffff || byte_length == 0xffffffff || local_offset == 0xffffffff
        {
            return Err(ArchiveError::new(
                source,
                directory.offset + cursor as i64 - directory.offset,
                "ZIP64 entry is unsupported",
            ));
        }
        if disk != 0 {
            return Err(ArchiveError::new(
                source,
                cursor as i64,
                "entry starts on another disk",
            ));
        }
        if flags & 1 != 0 {
            return Err(ArchiveError::new(
                source,
                cursor as i64,
                "encrypted entry is unsupported",
            ));
        }
        if compression_method != 0 && compression_method != 8 {
            return Err(ArchiveError::new(
                source,
                cursor as i64,
                &format!("unsupported compression method {compression_method}"),
            ));
        }
        if compression_method == 0 && compressed_size != byte_length {
            return Err(ArchiveError::new(
                source,
                cursor as i64,
                "stored entry sizes disagree",
            ));
        }
        let local_header_offset = local_offset as i64 + directory.prefix_length;
        check_range(source, directory.offset, local_header_offset, 30)?;
        cursor += 46;
        if cursor + name_length > bytes.len() {
            return Err(ArchiveError::new(
                source,
                cursor as i64,
                "central directory name exceeds archive",
            ));
        }
        let raw_path = String::from_utf8_lossy(&bytes[cursor..cursor + name_length]).into_owned();
        cursor += name_length + extra_length + comment_length;
        let Some(path) = try_normalize_entry_path(&raw_path) else {
            continue;
        };
        entries.push(ZipEntry {
            ordinal: entries.len(),
            is_directory: path.ends_with('/'),
            path,
            raw_path,
            byte_length,
            compressed_size,
            compression_method,
            flags,
            crc32,
            local_header_offset,
        });
    }
    if cursor as i64 != directory.offset + directory.byte_length {
        return Err(ArchiveError::new(
            source,
            cursor as i64,
            "central directory size disagrees with entry count",
        ));
    }
    Ok(entries)
}

/// `readZipLocalHeader` in `content/archive/zip.ts`. Returns the
/// variable-length byte count (name + extra).
pub fn read_zip_local_header(
    bytes: &[u8],
    source: &str,
    entry: &ZipEntry,
) -> Result<usize, ArchiveError> {
    let at = entry.local_header_offset as usize;
    if at + 30 > bytes.len() {
        return Err(ArchiveError::new(
            source,
            entry.local_header_offset,
            "invalid local file header signature",
        ));
    }
    read_zip_local_header_bytes(&bytes[at..at + 30], source, entry)
}

/// Header-byte variant of `readZipLocalHeader`: the caller supplies exactly
/// the 30 local-header bytes (on-demand sources never buffer more).
pub fn read_zip_local_header_bytes(
    local: &[u8],
    source: &str,
    entry: &ZipEntry,
) -> Result<usize, ArchiveError> {
    if local.len() < 30 || u32le(local, 0) != 0x04034b50 {
        return Err(ArchiveError::new(
            source,
            entry.local_header_offset,
            "invalid local file header signature",
        ));
    }
    let flags = u16le(local, 6);
    let method = u16le(local, 8);
    let crc32 = u32le(local, 14);
    let compressed_size = u32le(local, 18);
    let byte_length = u32le(local, 22);
    if ((flags ^ entry.flags) & 0x7fff) != 0 || method != entry.compression_method {
        return Err(ArchiveError::new(
            source,
            entry.local_header_offset,
            "local header disagrees with central directory",
        ));
    }
    let uses_descriptor = flags & 8 != 0;
    if ((!uses_descriptor || crc32 != 0) && crc32 != entry.crc32)
        || ((!uses_descriptor || compressed_size != 0) && compressed_size != entry.compressed_size)
        || ((!uses_descriptor || byte_length != 0) && byte_length != entry.byte_length)
    {
        return Err(ArchiveError::new(
            source,
            entry.local_header_offset,
            "local sizes or CRC disagree with central directory",
        ));
    }
    let name_length = u16le(local, 26) as usize;
    let extra_length = u16le(local, 28) as usize;
    Ok(name_length + extra_length)
}

/// `zipDataOffset` in `content/archive/zip.ts`.
pub fn zip_data_offset(
    variable: &[u8],
    name_length: usize,
    source: &str,
    central_offset: i64,
    entry: &ZipEntry,
) -> Result<i64, ArchiveError> {
    if String::from_utf8_lossy(&variable[..name_length.min(variable.len())]) != entry.raw_path {
        return Err(ArchiveError::new(
            source,
            entry.local_header_offset,
            "local entry name disagrees with central directory",
        ));
    }
    let data_offset = entry.local_header_offset + 30 + variable.len() as i64;
    check_range(
        source,
        central_offset,
        data_offset,
        entry.compressed_size as i64,
    )?;
    Ok(data_offset)
}

/// Standard CRC32 (IEEE) over decoded bytes (`Bun.hash.crc32`).
pub fn crc32_ieee(bytes: &[u8]) -> u32 {
    static TABLE: std::sync::OnceLock<[u32; 256]> = std::sync::OnceLock::new();
    let table = TABLE.get_or_init(|| {
        let mut table = [0u32; 256];
        for (i, value) in table.iter_mut().enumerate() {
            let mut bits = i as u32;
            for _ in 0..8 {
                bits = if bits & 1 != 0 {
                    0xedb88320 ^ (bits >> 1)
                } else {
                    bits >> 1
                };
            }
            *value = bits;
        }
        table
    });
    let mut crc = 0xffff_ffffu32;
    for &byte in bytes {
        crc = table[((crc ^ byte as u32) & 0xff) as usize] ^ (crc >> 8);
    }
    crc ^ 0xffff_ffff
}

/// `decodeZipEntry` in `content/archive/zip.ts`.
pub fn decode_zip_entry(
    compressed: &[u8],
    source: &str,
    data_offset: i64,
    entry: &ZipEntry,
) -> Result<Vec<u8>, ArchiveError> {
    let output = if entry.compression_method == 0 {
        compressed.to_vec()
    } else {
        use flate2::read::DeflateDecoder;
        use std::io::Read;
        // Cap allocation and decompressed stream length to `entry.byte_length + 1`
        // so a crafted zip bomb cannot exhaust memory before the size check runs.
        let expected = entry.byte_length as usize;
        let max_read = (entry.byte_length as u64).saturating_add(1);
        let mut decoder = DeflateDecoder::new(compressed).take(max_read);
        let mut decoded = Vec::with_capacity(expected.min(1024 * 1024));
        decoder.read_to_end(&mut decoded).map_err(|error| {
            ArchiveError::new(source, data_offset, &format!("DEFLATE failed: {error}"))
        })?;
        decoded
    };
    if output.len() as u32 != entry.byte_length {
        return Err(ArchiveError::new(
            source,
            data_offset,
            &format!(
                "decoded size {} disagrees with {}",
                output.len(),
                entry.byte_length
            ),
        ));
    }
    if crc32_ieee(&output) != entry.crc32 {
        return Err(ArchiveError::new(
            source,
            data_offset,
            "entry CRC32 mismatch",
        ));
    }
    Ok(output)
}

/// Directory-byte variant of `readZipDirectory`: the caller supplies
/// exactly the central-directory bytes (whose offset inside the archive is
/// `directory.offset`), so on-demand sources never buffer entry payloads.
pub fn read_zip_directory_bytes(
    directory_bytes: &[u8],
    source: &str,
    directory: &ZipDirectory,
) -> Result<Vec<ZipEntry>, ArchiveError> {
    let mut cursor = 0usize;
    let mut entries = Vec::new();
    for _ in 0..directory.entry_count {
        if cursor + 46 > directory_bytes.len() || u32le(directory_bytes, cursor) != 0x02014b50 {
            return Err(ArchiveError::new(
                source,
                directory.offset + cursor as i64,
                "invalid central directory signature",
            ));
        }
        let flags = u16le(directory_bytes, cursor + 8);
        let compression_method = u16le(directory_bytes, cursor + 10);
        let crc32 = u32le(directory_bytes, cursor + 16);
        let compressed_size = u32le(directory_bytes, cursor + 20);
        let byte_length = u32le(directory_bytes, cursor + 24);
        let name_length = u16le(directory_bytes, cursor + 28) as usize;
        let extra_length = u16le(directory_bytes, cursor + 30) as usize;
        let comment_length = u16le(directory_bytes, cursor + 32) as usize;
        let disk = u16le(directory_bytes, cursor + 34);
        let local_offset = u32le(directory_bytes, cursor + 42);
        if compressed_size == 0xffffffff || byte_length == 0xffffffff || local_offset == 0xffffffff
        {
            return Err(ArchiveError::new(
                source,
                directory.offset + cursor as i64,
                "ZIP64 entry is unsupported",
            ));
        }
        if disk != 0 {
            return Err(ArchiveError::new(
                source,
                directory.offset + cursor as i64,
                "entry starts on another disk",
            ));
        }
        if flags & 1 != 0 {
            return Err(ArchiveError::new(
                source,
                directory.offset + cursor as i64,
                "encrypted entry is unsupported",
            ));
        }
        if compression_method != 0 && compression_method != 8 {
            return Err(ArchiveError::new(
                source,
                directory.offset + cursor as i64,
                &format!("unsupported compression method {compression_method}"),
            ));
        }
        if compression_method == 0 && compressed_size != byte_length {
            return Err(ArchiveError::new(
                source,
                directory.offset + cursor as i64,
                "stored entry sizes disagree",
            ));
        }
        let local_header_offset = local_offset as i64 + directory.prefix_length;
        check_range(source, directory.offset, local_header_offset, 30)?;
        cursor += 46;
        if cursor + name_length > directory_bytes.len() {
            return Err(ArchiveError::new(
                source,
                directory.offset + cursor as i64,
                "central directory name exceeds archive",
            ));
        }
        let raw_path =
            String::from_utf8_lossy(&directory_bytes[cursor..cursor + name_length]).into_owned();
        cursor += name_length + extra_length + comment_length;
        let Some(path) = try_normalize_entry_path(&raw_path) else {
            continue;
        };
        entries.push(ZipEntry {
            ordinal: entries.len(),
            is_directory: path.ends_with('/'),
            path,
            raw_path,
            byte_length,
            compressed_size,
            compression_method,
            flags,
            crc32,
            local_header_offset,
        });
    }
    if cursor as i64 != directory.byte_length {
        return Err(ArchiveError::new(
            source,
            directory.offset + cursor as i64,
            "central directory size disagrees with entry count",
        ));
    }
    Ok(entries)
}
