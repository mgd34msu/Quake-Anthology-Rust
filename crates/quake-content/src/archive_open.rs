// SPDX-License-Identifier: GPL-2.0-or-later
//! Archive open/decode layer.
//! Port of `content/archive/index.ts` (`OpenArchive`/`decodeArchive`/
//! `readEntry`), `content/archive/loose.ts` (`LooseEntryHandle`/
//! `openLooseEntry`/`readLooseEntry`), and `content/archive/source.ts`
//! (`MemorySource`/`FileSource`): in-memory decoding, file-backed opens,
//! and on-demand entry reads over [`crate::archive_pak`] and
//! [`crate::archive_zip`]. The `types.ts` items re-exported below
//! (`ArchiveError`, `PakEntry`, `ZipEntry`, path normalization) mirror
//! the `index.ts` barrel.

use std::collections::HashMap;
use std::fs::OpenOptions;
#[cfg(not(unix))]
use std::io::{Read, Seek, SeekFrom};
use std::time::SystemTime;

pub use crate::archive_pak::{
    check_range, compare_entry_path, normalize_entry_path, try_normalize_entry_path, ArchiveError,
    PakEntry,
};
use crate::archive_pak::{read_pak_directory, read_pak_directory_bytes, read_pak_header};
pub use crate::archive_zip::ZipEntry;
use crate::archive_zip::{
    decode_zip_entry, read_zip_directory, read_zip_directory_bytes, read_zip_local_header_bytes,
    read_zip_tail, zip_data_offset, ZIP_TAIL_LENGTH,
};

// ---------------------------------------------------------------------------
// Sources (`content/archive/source.ts`)
// ---------------------------------------------------------------------------

/// A byte source backing an open archive: the `ArchiveSource` union in TS.
pub trait ArchiveStorage: Send {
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
        let file = OpenOptions::new().read(true).open(path).map_err(|error| {
            ArchiveError::new(path, 0, &format!("cannot open archive: {error}"))
        })?;
        let metadata = file.metadata().map_err(|error| {
            ArchiveError::new(path, 0, &format!("cannot stat archive: {error}"))
        })?;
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
        let modified = metadata.modified().map_err(|error| {
            ArchiveError::new(path, 0, &format!("cannot stat archive: {error}"))
        })?;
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
        let metadata = file.metadata().map_err(|error| {
            ArchiveError::new(
                &self.source,
                offset,
                &format!("cannot stat archive: {error}"),
            )
        })?;
        let current_modified = metadata.modified().map_err(|error| {
            ArchiveError::new(
                &self.source,
                offset,
                &format!("cannot stat archive: {error}"),
            )
        })?;
        if metadata.len() as i64 != self.byte_length || current_modified != self.modified {
            return Err(ArchiveError::new(
                &self.source,
                offset,
                "source changed after it was opened",
            ));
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
        let mut bytes = vec![0u8; length as usize];
        #[cfg(unix)]
        {
            use std::os::unix::fs::FileExt;
            file.read_exact_at(&mut bytes, offset as u64).map_err(|_| {
                ArchiveError::new(
                    &self.source,
                    offset,
                    &format!("short read: expected {length} bytes"),
                )
            })?;
        }
        #[cfg(not(unix))]
        {
            let mut handle = file.try_clone().map_err(|error| {
                ArchiveError::new(
                    &self.source,
                    offset,
                    &format!("cannot read archive: {error}"),
                )
            })?;
            handle
                .seek(SeekFrom::Start(offset as u64))
                .map_err(|error| {
                    ArchiveError::new(
                        &self.source,
                        offset,
                        &format!("cannot read archive: {error}"),
                    )
                })?;
            handle.read_exact(&mut bytes).map_err(|_| {
                ArchiveError::new(
                    &self.source,
                    offset,
                    &format!("short read: expected {length} bytes"),
                )
            })?;
        }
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

fn from_pak(entry: crate::archive_pak::PakEntry, format: &str) -> ArchiveEntry {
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

fn from_zip(entry: crate::archive_zip::ZipEntry, format: &str) -> ArchiveEntry {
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
    lower_index: HashMap<String, Vec<usize>>,
    central_offset: i64,
    closed: bool,
}

fn build_lower_index(entries: &[ArchiveEntry]) -> HashMap<String, Vec<usize>> {
    let mut index: HashMap<String, Vec<usize>> = HashMap::with_capacity(entries.len());
    for (pos, entry) in entries.iter().enumerate() {
        let key = entry.path.replace('\\', "/").to_ascii_lowercase();
        index.entry(key).or_default().push(pos);
    }
    index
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
    pub fn find_entries(&self, path: &str, comparison: &str) -> Result<Vec<&ArchiveEntry>, String> {
        let key = compare_entry_path(path, comparison)?;
        let bucket_key = key.replace('\\', "/").to_ascii_lowercase();
        let Some(positions) = self.lower_index.get(&bucket_key) else {
            return Ok(Vec::new());
        };
        Ok(positions
            .iter()
            .filter_map(|&pos| self.entries.get(pos))
            .filter(|entry| {
                compare_entry_path(&entry.path, comparison)
                    .map(|candidate| candidate == key)
                    .unwrap_or(false)
            })
            .collect())
    }

    fn select(&self, ordinal: usize) -> Result<&ArchiveEntry, ArchiveError> {
        let entry = self.entries.get(ordinal).ok_or_else(|| {
            ArchiveError::new(
                self.source(),
                0,
                &format!("entry {ordinal} does not belong to this archive"),
            )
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
        let name_length = u16::from_le_bytes([local[26], local[27]]) as usize;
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

// ---------------------------------------------------------------------------
// Named interfaces (`content/archive/types.ts`)
// ---------------------------------------------------------------------------

/// `ArchivePathComparison` in `content/archive/types.ts`:
/// `"exact"`, `"ascii-insensitive"` (the default), or
/// `"case-insensitive"`. Comparisons are passed as `&str` throughout the
/// codebase (see [`crate::archive_pak::compare_entry_path`]); this alias
/// names the domain for re-export.
pub type ArchivePathComparison<'a> = &'a str;

/// `ArchiveHandle` in `content/archive/types.ts`. Rust is fully
/// synchronous, so TS `Promise<Uint8Array>` reads are plain
/// `Result<Vec<u8>, ArchiveError>`; the TS `ArchiveEntry | number`
/// argument is the entry `ordinal`, since Rust entries are indexed by
/// ordinal. [`OpenArchive`] implements this interface.
pub trait ArchiveHandle {
    fn format(&self) -> &str;
    fn source(&self) -> &str;
    fn byte_length(&self) -> i64;
    fn entries(&self) -> &[ArchiveEntry];
    fn find_entries(&self, path: &str, comparison: &str) -> Result<Vec<&ArchiveEntry>, String>;
    fn read_entry(&self, ordinal: usize) -> Result<Vec<u8>, ArchiveError>;
    fn close(&mut self);
}

/// `MemoryArchiveHandle` in `content/archive/types.ts`: the handle also
/// offers synchronous reads. Every Rust read is already synchronous, so
/// `read_entry_sync` delegates to [`ArchiveHandle::read_entry`].
pub trait MemoryArchiveHandle: ArchiveHandle {
    fn read_entry_sync(&self, ordinal: usize) -> Result<Vec<u8>, ArchiveError>;
}

impl ArchiveHandle for OpenArchive {
    fn format(&self) -> &str {
        OpenArchive::format(self)
    }

    fn source(&self) -> &str {
        OpenArchive::source(self)
    }

    fn byte_length(&self) -> i64 {
        OpenArchive::byte_length(self)
    }

    fn entries(&self) -> &[ArchiveEntry] {
        OpenArchive::entries(self)
    }

    fn find_entries(&self, path: &str, comparison: &str) -> Result<Vec<&ArchiveEntry>, String> {
        OpenArchive::find_entries(self, path, comparison)
    }

    fn read_entry(&self, ordinal: usize) -> Result<Vec<u8>, ArchiveError> {
        OpenArchive::read_entry(self, ordinal)
    }

    fn close(&mut self) {
        OpenArchive::close(self)
    }
}

impl MemoryArchiveHandle for OpenArchive {
    fn read_entry_sync(&self, ordinal: usize) -> Result<Vec<u8>, ArchiveError> {
        OpenArchive::read_entry(self, ordinal)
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
    let lower_index = build_lower_index(&entries);
    Ok(OpenArchive {
        storage: Box::new(MemorySource::new(bytes, source)) as Box<dyn ArchiveStorage>,
        format: selected,
        entries,
        lower_index,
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
        Ok((format, entries, central_offset)) => {
            let lower_index = build_lower_index(&entries);
            Ok(OpenArchive {
                storage,
                format,
                entries,
                lower_index,
                central_offset,
                closed: false,
            })
        }
        Err(error) => {
            storage.close();
            Err(error)
        }
    }
}

/// `openArchive`: file-backed open with on-demand entry reads.
pub fn open_archive_file(path: &str, format: Option<&str>) -> Result<OpenArchive, ArchiveError> {
    open_archive_source(Box::new(FileSource::new(path)?), format)
}

/// `readEntry` free-function form.
pub fn read_entry(archive: &OpenArchive, ordinal: usize) -> Result<Vec<u8>, ArchiveError> {
    archive.read_entry(ordinal)
}

// ---------------------------------------------------------------------------
// Loose entries (`content/archive/loose.ts`)
// ---------------------------------------------------------------------------

/// A loose file handle (`LooseEntryHandle` in `loose.ts`): a confined file
/// inside a loose root, backed by [`FileSource`] with its size +
/// modification-time verification. Rust reads are synchronous, so TS
/// `read(): Promise<Uint8Array>` is `Result<Vec<u8>, ArchiveError>`.
pub struct LooseEntryHandle {
    path: String,
    storage: FileSource,
}

impl LooseEntryHandle {
    /// Normalized member path (e.g. `progs/grenade.qc`).
    pub fn path(&self) -> &str {
        &self.path
    }

    /// Canonical source path of the loose file.
    pub fn source(&self) -> &str {
        self.storage.source()
    }

    /// Byte length captured at open time.
    pub fn byte_length(&self) -> i64 {
        self.storage.byte_length()
    }

    /// Fetch the whole loose file's bytes.
    pub fn read(&self) -> Result<Vec<u8>, ArchiveError> {
        self.storage.read(0, self.storage.byte_length())
    }

    pub fn close(&mut self) {
        self.storage.close();
    }
}

/// `openLooseEntry` in `loose.ts`: native path resolution is confined to
/// the selected loose root. The member path is normalized with
/// [`normalize_entry_path`]; directories and symlinks escaping the root
/// are rejected.
pub fn open_loose_entry(
    root_path: &str,
    member_path: &str,
) -> Result<LooseEntryHandle, ArchiveError> {
    let path = normalize_entry_path(member_path)
        .map_err(|message| ArchiveError::new(member_path, 0, &message))?;
    if path.ends_with('/') {
        return Err(ArchiveError::new(
            member_path,
            0,
            "Expected a loose file path",
        ));
    }
    let root = std::fs::canonicalize(root_path).map_err(|error| {
        ArchiveError::new(root_path, 0, &format!("cannot open archive: {error}"))
    })?;
    let resolved = std::fs::canonicalize(root.join(&path)).map_err(|error| {
        ArchiveError::new(member_path, 0, &format!("cannot open archive: {error}"))
    })?;
    if !resolved.starts_with(&root) {
        return Err(ArchiveError::new(
            member_path,
            0,
            &format!("Loose entry escapes root: {member_path}"),
        ));
    }
    let source = resolved.to_string_lossy().into_owned();
    let storage = FileSource::new(&source)?;
    Ok(LooseEntryHandle { path, storage })
}

/// `readLooseEntry` in `loose.ts`: reads a confined loose file's bytes,
/// closing the handle afterwards.
pub fn read_loose_entry(root_path: &str, member_path: &str) -> Result<Vec<u8>, ArchiveError> {
    let mut entry = open_loose_entry(root_path, member_path)?;
    let bytes = entry.read();
    entry.close();
    bytes
}
