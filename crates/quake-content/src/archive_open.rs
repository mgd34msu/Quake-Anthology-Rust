// SPDX-License-Identifier: GPL-2.0-or-later
//! Archive open/decode layer.
//! Port of `content/archive/index.ts` (`OpenArchive`/`decodeArchive`/
//! `readEntry`) and `content/archive/source.ts` (`MemorySource`/
//! `FileSource`): in-memory decoding, file-backed opens, and on-demand
//! entry reads over [`crate::archive_pak`] and [`crate::archive_zip`].

use std::fs::OpenOptions;
use std::io::{Read, Seek, SeekFrom};
use std::time::SystemTime;

use crate::archive_pak::{
    check_range, compare_entry_path, read_pak_directory, read_pak_directory_bytes, read_pak_header,
    ArchiveError,
};
use crate::archive_zip::{
    decode_zip_entry, read_zip_directory, read_zip_directory_bytes, read_zip_local_header_bytes,
    read_zip_tail, zip_data_offset, ZIP_TAIL_LENGTH,
};

// ---------------------------------------------------------------------------
// Sources (`content/archive/source.ts`)
// ---------------------------------------------------------------------------

/// A byte source backing an open archive: the `ArchiveSource` union in TS.
pub trait ArchiveStorage {
    fn source(&self) -> &str;
    fn byte_length(&self) -> i64;
    fn read(&self, offset: i64, length: i64) -> Result<Vec<u8>, ArchiveError>;
    fn close(&mut self);
}

/// `MemorySource`: copies the input so later caller mutations cannot
/// replace retained entry bytes.
pub struct MemorySource {
    source: String,
    bytes: Vec<u8>,
    closed: bool,
}

impl MemorySource {
    pub fn new(bytes: &[u8], source: &str) -> Self {
        Self {
            source: source.to_string(),
            bytes: bytes.to_vec(),
            closed: false,
        }
    }
}

impl ArchiveStorage for MemorySource {
    fn source(&self) -> &str {
        &self.source
    }

    fn byte_length(&self) -> i64 {
        self.bytes.len() as i64
    }

    fn read(&self, offset: i64, length: i64) -> Result<Vec<u8>, ArchiveError> {
        if self.closed {
            return Err(ArchiveError::new(&self.source, offset, "archive is closed"));
        }
        check_range(&self.source, self.byte_length(), offset, length)?;
        Ok(self.bytes[offset as usize..(offset + length) as usize].to_vec())
    }

    fn close(&mut self) {
        self.closed = true;
    }
}

/// `FileSource`: a retained handle keeps path replacements from changing an
/// open archive; every read verifies size + modification time against the
/// open-time fingerprint. `ctime` is not exposed by `std`, so the fingerprint
/// is size + `modified` (best-effort, noted here like the TS optimization).
pub struct FileSource {
    source: String,
    byte_length: i64,
    modified: SystemTime,
    file: Option<std::fs::File>,
    closed: bool,
}

impl FileSource {
    pub fn new(path: &str) -> Result<Self, ArchiveError> {
        let file = OpenOptions::new()
            .read(true)
            .open(path)
            .map_err(|error| ArchiveError::new(path, 0, &format!("cannot open archive: {error}")))?;
        let metadata = file
            .metadata()
            .map_err(|error| ArchiveError::new(path, 0, &format!("cannot stat archive: {error}")))?;
        let byte_length = i64::try_from(metadata.len()).map_err(|_| {
            ArchiveError::new(path, 0, "expected a regular file with a safe byte length")
        })?;
        if !metadata.is_file() {
            return Err(ArchiveError::new(
                path,
                0,
                "expected a regular file with a safe byte length",
            ));
        }
        let modified = metadata
            .modified()
            .map_err(|error| ArchiveError::new(path, 0, &format!("cannot stat archive: {error}")))?;
        Ok(Self {
            source: path.to_string(),
            byte_length,
            modified,
            file: Some(file),
            closed: false,
        })
    }

    fn verify_unchanged(&self, offset: i64) -> Result<(), ArchiveError> {
        let file = match &self.file {
            Some(file) => file,
            None => {
                return Err(ArchiveError::new(&self.source, offset, "archive is closed"));
            }
        };
        let metadata = file
            .metadata()
            .map_err(|error| ArchiveError::new(&self.source, offset, &format!("cannot stat archive: {error}")))?;
        let current_modified = metadata
            .modified()
            .map_err(|error| ArchiveError::new(&self.source, offset, &format!("cannot stat archive: {error}")))?;
        if metadata.len() as i64 != self.byte_length || current_modified != self.modified {
            return Err(ArchiveError::new(&self.source, offset, "source changed after it was opened"));
        }
        Ok(())
    }
}

impl ArchiveStorage for FileSource {
    fn source(&self) -> &str {
        &self.source
    }

    fn byte_length(&self) -> i64 {
        self.byte_length
    }

    fn read(&self, offset: i64, length: i64) -> Result<Vec<u8>, ArchiveError> {
        if self.closed {
            return Err(ArchiveError::new(&self.source, offset, "archive is closed"));
        }
        check_range(&self.source, self.byte_length, offset, length)?;
        self.verify_unchanged(offset)?;
        let file = match &self.file {
            Some(file) => file,
            None => return Err(ArchiveError::new(&self.source, offset, "archive is closed")),
        };
        // A cloned handle owns the seek for this read; sequential callers
        // never observe a shared-cursor race.
        let mut handle = file
            .try_clone()
            .map_err(|error| ArchiveError::new(&self.source, offset, &format!("cannot read archive: {error}")))?;
        handle
            .seek(SeekFrom::Start(offset as u64))
            .map_err(|error| ArchiveError::new(&self.source, offset, &format!("cannot read archive: {error}")))?;
        let mut bytes = vec![0u8; length as usize];
        handle
            .read_exact(&mut bytes)
            .map_err(|_| ArchiveError::new(&self.source, offset, &format!("short read: expected {length} bytes")))?;
        self.verify_unchanged(offset)?;
        Ok(bytes)
    }

    fn close(&mut self) {
        if self.closed {
            return;
        }
        self.closed = true;
        self.file = None;
    }
}

// ---------------------------------------------------------------------------
// Handles (`content/archive/index.ts`)
// ---------------------------------------------------------------------------

/// A unified archive entry (`PakEntry`/`ZipEntry` in `types.ts`): fields
/// apply by `format` (`data_offset` for `pak`, local-header fields for ZIP).
#[derive(Clone, Debug, PartialEq)]
pub struct ArchiveEntry {
    pub ordinal: usize,
    pub path: String,
    pub raw_path: String,
    pub byte_length: i64,
    pub compressed_size: i64,
    pub is_directory: bool,
    pub format: String,
    pub data_offset: i64,
    pub compression_method: u16,
    pub flags: u16,
    pub crc32: u32,
    pub local_header_offset: i64,
}

fn from_pak(
    entry: crate::archive_pak::PakEntry,
    format: &str,
) -> ArchiveEntry {
    ArchiveEntry {
        ordinal: entry.ordinal,
        path: entry.path,
        raw_path: entry.raw_path,
        byte_length: entry.byte_length as i64,
        compressed_size: entry.byte_length as i64,
        is_directory: entry.is_directory,
        format: format.to_string(),
        data_offset: entry.data_offset as i64,
        compression_method: 0,
        flags: 0,
        crc32: 0,
        local_header_offset: 0,
    }
}

fn from_zip(
    entry: crate::archive_zip::ZipEntry,
    format: &str,
) -> ArchiveEntry {
    ArchiveEntry {
        ordinal: entry.ordinal,
        path: entry.path,
        raw_path: entry.raw_path,
        byte_length: entry.byte_length as i64,
        compressed_size: entry.compressed_size as i64,
        is_directory: entry.is_directory,
        format: format.to_string(),
        data_offset: 0,
        compression_method: entry.compression_method,
        flags: entry.flags,
        crc32: entry.crc32,
        local_header_offset: entry.local_header_offset,
    }
}

fn to_zip_entry(entry: &ArchiveEntry) -> crate::archive_zip::ZipEntry {
    crate::archive_zip::ZipEntry {
        ordinal: entry.ordinal,
        raw_path: entry.raw_path.clone(),
        path: entry.path.clone(),
        byte_length: entry.byte_length as u32,
        compressed_size: entry.compressed_size as u32,
        compression_method: entry.compression_method,
        flags: entry.flags,
        crc32: entry.crc32,
        local_header_offset: entry.local_header_offset,
        is_directory: entry.is_directory,
    }
}

/// `detectFormat` in `index.ts`: PACK magic wins, then the source extension.
pub fn detect_format(header: &[u8], source: &str) -> &'static str {
    if header.starts_with(b"PACK") {
        return "pak";
    }
    let base = source.rsplit('/').next().unwrap_or(source);
    let extension = match base.rfind('.') {
        Some(at) => base[at..].to_ascii_lowercase(),
        None => String::new(),
    };
    match extension.as_str() {
        ".pk3" => "pk3",
        ".kpf" => "kpf",
        ".pak" => "pak",
        _ => "zip",
    }
}

fn decode_pak(
    bytes: &[u8],
    source: &str,
    selected: &str,
) -> Result<(Vec<ArchiveEntry>, i64), ArchiveError> {
    let (offset, _) = read_pak_header(bytes, source, bytes.len() as i64)?;
    let entries = read_pak_directory(bytes, source, bytes.len() as i64)?
        .into_iter()
        .map(|entry| from_pak(entry, selected))
        .collect();
    Ok((entries, offset))
}

fn decode_zip(
    bytes: &[u8],
    source: &str,
    selected: &str,
) -> Result<(Vec<ArchiveEntry>, i64), ArchiveError> {
    let tail_length = bytes.len().min(ZIP_TAIL_LENGTH);
    let directory = read_zip_tail(
        &bytes[bytes.len() - tail_length..],
        source,
        bytes.len() as i64,
    )?;
    let entries = read_zip_directory(bytes, source, &directory)?
        .into_iter()
        .map(|entry| from_zip(entry, selected))
        .collect();
    Ok((entries, directory.offset))
}

fn open_with(
    storage: &dyn ArchiveStorage,
    path: &str,
    byte_length: i64,
    format: Option<&str>,
) -> Result<(String, Vec<ArchiveEntry>, i64), ArchiveError> {
    let header = storage.read(0, (12i64).min(byte_length))?;
    let selected = match format {
        Some(format) => format.to_string(),
        None => detect_format(&header, path).to_string(),
    };
    if selected == "pak" {
        let (offset, length) = read_pak_header(&header, path, byte_length)?;
        let directory = storage.read(offset, length)?;
        let entries = read_pak_directory_bytes(&directory, path, byte_length, offset)?
            .into_iter()
            .map(|entry| from_pak(entry, &selected))
            .collect();
        Ok((selected, entries, offset))
    } else {
        let tail_length = (byte_length as usize).min(ZIP_TAIL_LENGTH);
        let tail = storage.read(byte_length - tail_length as i64, tail_length as i64)?;
        let directory = read_zip_tail(&tail, path, byte_length)?;
        let bytes = storage.read(directory.offset, directory.byte_length)?;
        let entries = read_zip_directory_bytes(&bytes, path, &directory)?
            .into_iter()
            .map(|entry| from_zip(entry, &selected))
            .collect();
        Ok((selected, entries, directory.offset))
    }
}

/// An open archive (`OpenArchive` in `index.ts`): directories are parsed
/// once; payloads are read on demand from the backing source.
pub struct OpenArchive {
    storage: Box<dyn ArchiveStorage>,
    format: String,
    entries: Vec<ArchiveEntry>,
    central_offset: i64,
    closed: bool,
}

impl OpenArchive {
    pub fn format(&self) -> &str {
        &self.format
    }

    pub fn source(&self) -> &str {
        self.storage.source()
    }

    pub fn byte_length(&self) -> i64 {
        self.storage.byte_length()
    }

    pub fn entries(&self) -> &[ArchiveEntry] {
        &self.entries
    }

    /// Entries matching a path under an archive comparison (exact by
    /// default, mirroring `findEntries`).
    pub fn find_entries(
        &self,
        path: &str,
        comparison: &str,
    ) -> Result<Vec<&ArchiveEntry>, String> {
        let key = compare_entry_path(path, comparison)?;
        Ok(self
            .entries
            .iter()
            .filter(|entry| {
                compare_entry_path(&entry.path, comparison)
                    .map(|candidate| candidate == key)
                    .unwrap_or(false)
            })
            .collect())
    }

    fn select(&self, ordinal: usize) -> Result<&ArchiveEntry, ArchiveError> {
        let entry = self
            .entries
            .get(ordinal)
            .ok_or_else(|| {
                ArchiveError::new(self.source(), 0, &format!("entry {ordinal} does not belong to this archive"))
            })?;
        if entry.is_directory {
            return Err(ArchiveError::new(
                self.source(),
                0,
                &format!("entry {ordinal} is a directory"),
            ));
        }
        Ok(entry)
    }

    /// `readEntry`: fetch one entry's decoded bytes (PAK slice, or ZIP
    /// local-header + stored/DEFLATE decode with CRC verification).
    pub fn read_entry(&self, ordinal: usize) -> Result<Vec<u8>, ArchiveError> {
        if self.closed {
            return Err(ArchiveError::new(self.source(), 0, "archive is closed"));
        }
        let entry = self.select(ordinal)?;
        if entry.format == "pak" {
            return self.storage.read(entry.data_offset, entry.byte_length);
        }
        let view = to_zip_entry(entry);
        let local = self.storage.read(entry.local_header_offset, 30)?;
        let variable_length = read_zip_local_header_bytes(&local, self.source(), &view)?;
        let name_length =
            u16::from_le_bytes([local[26], local[27]]) as usize;
        let variable = self
            .storage
            .read(entry.local_header_offset + 30, variable_length as i64)?;
        let offset = zip_data_offset(
            &variable,
            name_length,
            self.source(),
            self.central_offset,
            &view,
        )?;
        let compressed = self.storage.read(offset, entry.compressed_size)?;
        decode_zip_entry(&compressed, self.source(), offset, &view)
    }

    pub fn close(&mut self) {
        if self.closed {
            return;
        }
        self.closed = true;
        self.storage.close();
    }
}

/// `decodeArchive`: copies the input so later caller mutations cannot
/// replace retained entry bytes.
pub fn decode_archive(
    bytes: &[u8],
    format: Option<&str>,
    source: &str,
) -> Result<OpenArchive, ArchiveError> {
    let header = &bytes[..bytes.len().min(12)];
    let selected = match format {
        Some(format) => format.to_string(),
        None => detect_format(header, source).to_string(),
    };
    let (entries, central_offset) = if selected == "pak" {
        decode_pak(bytes, source, &selected)?
    } else {
        decode_zip(bytes, source, &selected)?
    };
    Ok(OpenArchive {
        storage: Box::new(MemorySource::new(bytes, source)) as Box<dyn ArchiveStorage>,
        format: selected,
        entries,
        central_offset,
        closed: false,
    })
}

/// `openArchiveSource`: takes ownership of the retained source, including
/// on parse failure.
pub fn open_archive_source(
    mut storage: Box<dyn ArchiveStorage>,
    format: Option<&str>,
) -> Result<OpenArchive, ArchiveError> {
    let path = storage.source().to_owned();
    let byte_length = storage.byte_length();
    match open_with(&*storage, &path, byte_length, format) {
        Ok((format, entries, central_offset)) => Ok(OpenArchive {
            storage,
            format,
            entries,
            central_offset,
            closed: false,
        }),
        Err(error) => {
            storage.close();
            Err(error)
        }
    }
}

/// `openArchive`: file-backed open with on-demand entry reads.
pub fn open_archive_file(
    path: &str,
    format: Option<&str>,
) -> Result<OpenArchive, ArchiveError> {
    open_archive_source(Box::new(FileSource::new(path)?), format)
}

/// `readEntry` free-function form.
pub fn read_entry(archive: &OpenArchive, ordinal: usize) -> Result<Vec<u8>, ArchiveError> {
    archive.read_entry(ordinal)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn scratch(name: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "quake-archive-open-{name}-{}-{nanos}",
            std::process::id()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn build_pak(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut bytes = b"PACK".to_vec();
        bytes.extend(12u32.to_le_bytes());
        bytes.extend_from_slice(&((files.len() * 64) as u32).to_le_bytes());
        let mut data_offset = 12 + files.len() * 64;
        let mut data = Vec::new();
        for (path, payload) in files {
            let mut entry = vec![0u8; 64];
            entry[..path.len()].copy_from_slice(path.as_bytes());
            entry[56..60].copy_from_slice(&(data_offset as u32).to_le_bytes());
            entry[60..64].copy_from_slice(&(payload.len() as u32).to_le_bytes());
            bytes.extend_from_slice(&entry);
            data.extend_from_slice(payload);
            data_offset += payload.len();
        }
        bytes.extend_from_slice(&data);
        bytes
    }

    fn deflate(payload: &[u8]) -> Vec<u8> {
        use flate2::write::DeflateEncoder;
        use flate2::Compression;
        use std::io::Write;
        let mut encoder = DeflateEncoder::new(Vec::new(), Compression::default());
        encoder.write_all(payload).unwrap();
        encoder.finish().unwrap()
    }

    fn build_zip(files: &[(&str, &[u8], bool)]) -> Vec<u8> {
        let mut bytes = Vec::new();
        let mut central = Vec::new();
        let mut local_offset = 0usize;
        for (name, payload, use_deflate) in files {
            let compressed = if *use_deflate { deflate(payload) } else { payload.to_vec() };
            let method = if *use_deflate { 8u16 } else { 0u16 };
            let crc32 = crate::archive_zip::crc32_ieee(payload);
            let name_bytes = name.as_bytes();
            let mut local = Vec::new();
            local.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
            local.extend_from_slice(&20u16.to_le_bytes());
            local.extend_from_slice(&0u16.to_le_bytes());
            local.extend_from_slice(&method.to_le_bytes());
            local.extend_from_slice(&0u16.to_le_bytes());
            local.extend_from_slice(&0u16.to_le_bytes());
            local.extend_from_slice(&crc32.to_le_bytes());
            local.extend_from_slice(&(compressed.len() as u32).to_le_bytes());
            local.extend_from_slice(&(payload.len() as u32).to_le_bytes());
            local.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
            local.extend_from_slice(&0u16.to_le_bytes());
            local.extend_from_slice(name_bytes);
            let mut entry = local.clone();
            entry.extend_from_slice(&compressed);
            bytes.extend_from_slice(&entry);
            let mut directory = Vec::new();
            directory.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
            directory.extend_from_slice(&20u16.to_le_bytes());
            directory.extend_from_slice(&20u16.to_le_bytes());
            directory.extend_from_slice(&0u16.to_le_bytes());
            directory.extend_from_slice(&method.to_le_bytes());
            directory.extend_from_slice(&0u16.to_le_bytes());
            directory.extend_from_slice(&0u16.to_le_bytes());
            directory.extend_from_slice(&crc32.to_le_bytes());
            directory.extend_from_slice(&(compressed.len() as u32).to_le_bytes());
            directory.extend_from_slice(&(payload.len() as u32).to_le_bytes());
            directory.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
            directory.extend_from_slice(&0u16.to_le_bytes());
            directory.extend_from_slice(&0u16.to_le_bytes());
            directory.extend_from_slice(&0u16.to_le_bytes());
            directory.extend_from_slice(&0u16.to_le_bytes());
            directory.extend_from_slice(&0u32.to_le_bytes());
            directory.extend_from_slice(&(local_offset as u32).to_le_bytes());
            directory.extend_from_slice(name_bytes);
            central.extend_from_slice(&directory);
            local_offset += entry.len();
        }
        let central_offset = bytes.len();
        let central_len = central.len();
        bytes.extend_from_slice(&central);
        bytes.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
        bytes.extend_from_slice(&0u16.to_le_bytes());
        bytes.extend_from_slice(&0u16.to_le_bytes());
        bytes.extend_from_slice(&(files.len() as u16).to_le_bytes());
        bytes.extend_from_slice(&(files.len() as u16).to_le_bytes());
        bytes.extend_from_slice(&(central_len as u32).to_le_bytes());
        bytes.extend_from_slice(&(central_offset as u32).to_le_bytes());
        bytes.extend_from_slice(&0u16.to_le_bytes());
        bytes
    }

    #[test]
    fn pak_roundtrip() {
        let bytes = build_pak(&[("maps/e1m1.bsp", b"bsp-data-123"), ("dir/", b""), ("readme.txt", b"hi")]);
        let mut archive = decode_archive(&bytes, None, "test.pak").unwrap();
        assert_eq!(archive.format(), "pak");
        assert_eq!(archive.entries().len(), 3);
        let found = archive.find_entries("MAPS/E1M1.BSP", "case-insensitive").unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].ordinal, 0);
        assert_eq!(read_entry(&archive, 0).unwrap(), b"bsp-data-123");
        assert!(archive.read_entry(1).is_err());
        assert!(archive.read_entry(99).is_err());
        assert_eq!(archive.read_entry(2).unwrap(), b"hi");
        archive.close();
        assert!(archive.read_entry(0).is_err());
    }

    #[test]
    fn zip_stored_roundtrip() {
        let bytes = build_zip(&[("hello.txt", b"hello", false), ("folder/a.dat", b"xyz", false)]);
        let archive = decode_archive(&bytes, None, "test.zip").unwrap();
        assert_eq!(archive.format(), "zip");
        assert_eq!(archive.entries().len(), 2);
        assert_eq!(archive.read_entry(0).unwrap(), b"hello");
        assert_eq!(archive.read_entry(1).unwrap(), b"xyz");
        let found = archive.find_entries("HELLO.TXT", "case-insensitive").unwrap();
        assert_eq!(found.len(), 1);
    }

    #[test]
    fn zip_deflate_roundtrip() {
        let payload = vec![b'q'; 400];
        let bytes = build_zip(&[("big.txt", &payload, true)]);
        let archive = decode_archive(&bytes, Some("zip"), "mem.zip").unwrap();
        assert_eq!(archive.read_entry(0).unwrap(), payload);
    }

    #[test]
    fn format_detection() {
        assert_eq!(detect_format(b"PACK.......", "x.zip"), "pak");
        assert_eq!(detect_format(b"PK\x03\x04", "x.pk3"), "pk3");
        assert_eq!(detect_format(b"", "x.kpf"), "kpf");
        assert_eq!(detect_format(b"", "x.Pak"), "pak");
        assert_eq!(detect_format(b"", "<memory>"), "zip");
    }

    #[test]
    fn file_source_roundtrip_and_change_detection() {
        let dir = scratch("file");
        let path = dir.join("test.pak");
        let bytes = build_pak(&[("a.txt", b"alpha"), ("b.txt", b"beta")]);
        fs::write(&path, &bytes).unwrap();
        let mut archive = open_archive_file(path.to_str().unwrap(), None).unwrap();
        assert_eq!(archive.format(), "pak");
        assert_eq!(archive.read_entry(0).unwrap(), b"alpha");
        fs::write(&path, build_pak(&[("a.txt", b"ALPHA-DIFFERENT")])).unwrap();
        assert!(archive.read_entry(0).is_err());
        archive.close();
        let second = open_archive_file(path.to_str().unwrap(), None).unwrap();
        assert_eq!(second.read_entry(0).unwrap(), b"ALPHA-DIFFERENT");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn memory_source_close_gate() {
        let mut source = MemorySource::new(b"0123456789", "mem");
        assert_eq!(source.read(0, 4).unwrap(), b"0123");
        source.close();
        assert!(source.read(0, 4).is_err());
        source.close();
        source.close();
    }
}
