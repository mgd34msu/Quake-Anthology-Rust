// SPDX-License-Identifier: GPL-2.0-or-later
//! Classic guest file protection.
//! Port of `src/app/bootstrap/simulation/classic-guest-files.ts`
//! (`classicGuestFiles`): protected write extensions, creation
//! dispositions, the `openFile` factory (native contained open and
//! mounted-resource fallback), and its `WindowsFile` implementations.

use std::collections::HashMap;
use std::fs::File;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use quake_foundation::contained_file_parts;
use quake_guest::windows_contracts::{WindowsFile, WindowsOpenOptions};

/// Protected write extensions (`\.(cfg|rc|dll|so|dylib|exe|bat|sh|pak|pk3|qvm|bsp)$`).
pub const PROTECTED_WRITE_EXTENSIONS: &[&str] = &[
    ".cfg", ".rc", ".dll", ".so", ".dylib", ".exe", ".bat", ".sh", ".pak", ".pk3", ".qvm", ".bsp",
];

/// Is `name` a protected write path?
pub fn is_protected_write(name: &str) -> bool {
    let lower = name.to_lowercase();
    PROTECTED_WRITE_EXTENSIONS
        .iter()
        .any(|extension| lower.ends_with(extension))
}

/// Creation dispositions are 1..=5.
pub fn valid_creation(creation: i32) -> bool {
    (1..=5).contains(&creation)
}

/// Open eligibility: refused opens read as missing files.
pub fn open_refused(write: bool, creation: i32, name: &str) -> bool {
    if !valid_creation(creation) {
        return false;
    }
    if !write && creation != 3 {
        return true;
    }
    if write && is_protected_write(name) {
        return true;
    }
    false
}

/// Backslash path normalization (`path.replaceAll("\\", "/")`).
pub fn normalize_path(path: &str) -> String {
    path.replace('\\', "/").trim_start_matches("./").to_string()
}

/// `position` (`classic-guest-files.ts`): offset/length must not
/// overflow. TS throws `RangeError("Invalid native file range")`.
fn position(offset: usize, length: usize) {
    if offset.checked_add(length).is_none() {
        panic!("Invalid native file range");
    }
}

/// Whether an open failure reads as a missing file: refused opens read
/// as missing (`ENOENT` / `EEXIST` / `EACCES` / `ELOOP` / `ENOTDIR`).
/// `ErrorKind::FilesystemLoop` (unstable `io_error_more`, the stable
/// stand-in for `ELOOP`) is matched by raw OS error 40 (`ELOOP` on
/// Linux, the only platform this open path supports) instead.
fn opens_as_missing(error: &std::io::Error) -> bool {
    matches!(
        error.kind(),
        ErrorKind::NotFound
            | ErrorKind::AlreadyExists
            | ErrorKind::PermissionDenied
            | ErrorKind::NotADirectory
    ) || error.raw_os_error() == Some(40)
}

/// Native-open outcome: an opened regular file, or a target that is not
/// a regular file (a refused open, `null` in TS). The TS
/// `"Native file descriptor was not opened"` throw is unreachable by
/// construction, here as there: the not-a-file case returns `null`
/// before reaching it.
enum NativeOpen {
    Open(File),
    NotAFile,
}

/// Native-open failure: a message the TS `openFile` throws, or a host
/// I/O failure subject to the missing-file mapping above.
#[allow(dead_code)]
enum OpenFailure {
    Message(String),
    Io(std::io::Error),
}

#[cfg(unix)]
const O_DIRECTORY: i32 = 0o0200_0000;
#[cfg(unix)]
const O_NOFOLLOW: i32 = 0o0400_0000;
#[cfg(unix)]
const O_NONBLOCK: i32 = 0o4000;

/// Open a directory without following symlinks (`O_DIRECTORY`|`O_NOFOLLOW`).
#[cfg(unix)]
fn open_dir_nofollow(path: &Path) -> Result<File, std::io::Error> {
    use std::os::unix::fs::OpenOptionsExt;
    std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(O_DIRECTORY | O_NOFOLLOW)
        .open(path)
}

/// `openContainedParent`: walk `root` to `name`'s parent with `O_NOFOLLOW`
/// directory descriptors, returning the open parent and the leaf name.
/// A missing parent component or a symlinked component fails the open.
#[cfg(unix)]
fn open_contained_parent(
    root: &Path,
    name: &str,
    create: bool,
) -> Result<(File, String), OpenFailure> {
    use std::os::unix::io::AsRawFd;
    let parts = contained_file_parts(name).map_err(OpenFailure::Message)?;
    let leaf = parts
        .last()
        .cloned()
        .ok_or_else(|| OpenFailure::Message("File path has no filename".to_string()))?;
    let mut descriptor = open_dir_nofollow(root).map_err(OpenFailure::Io)?;
    for part in &parts[..parts.len() - 1] {
        let joined = format!("/proc/self/fd/{}/{}", descriptor.as_raw_fd(), part);
        let path = Path::new(&joined);
        if create {
            match std::fs::create_dir(path) {
                Ok(()) => {}
                Err(error) if error.kind() == ErrorKind::AlreadyExists => {}
                Err(error) => return Err(OpenFailure::Io(error)),
            }
        }
        let next = open_dir_nofollow(path).map_err(OpenFailure::Io)?;
        descriptor = next;
    }
    Ok((descriptor, leaf))
}

/// Open `leaf` beneath the open parent (`openSync` on
/// `/proc/self/fd/<parent>/<leaf>` with `O_NOFOLLOW`|`O_NONBLOCK`, mode
/// `0o600`, and the creation disposition).
#[cfg(unix)]
fn open_leaf(
    parent: &File,
    leaf: &str,
    options: &WindowsOpenOptions,
) -> Result<File, std::io::Error> {
    use std::os::unix::fs::OpenOptionsExt;
    use std::os::unix::io::AsRawFd;
    let mut command = std::fs::OpenOptions::new();
    if options.write {
        if options.read {
            command.read(true).write(true);
        } else {
            command.write(true);
        }
    } else {
        command.read(true);
    }
    match options.creation {
        1 => {
            command.create_new(true);
        }
        2 => {
            command.create(true).truncate(true);
        }
        4 => {
            command.create(true);
        }
        5 => {
            command.truncate(true);
        }
        _ => {}
    }
    command.custom_flags(O_NOFOLLOW | O_NONBLOCK).mode(0o600);
    command.open(format!("/proc/self/fd/{}/{}", parent.as_raw_fd(), leaf))
}

/// Attempt the native open (the `classicGuestFiles` try block): walk to
/// the contained parent, open the leaf with the creation disposition,
/// and verify a regular file. Closes the parent on every return.
fn open_native(
    root: &Path,
    name: &str,
    options: &WindowsOpenOptions,
    create_parents: bool,
) -> Result<NativeOpen, OpenFailure> {
    #[cfg(not(unix))]
    {
        let _ = (root, name, options, create_parents);
        Err(OpenFailure::Message(
            "Contained file storage currently requires Linux directory descriptors".to_string(),
        ))
    }
    #[cfg(unix)]
    {
        let (parent, leaf) = open_contained_parent(root, name, create_parents)?;
        let file = open_leaf(&parent, &leaf, options).map_err(OpenFailure::Io)?;
        let metadata = file.metadata().map_err(OpenFailure::Io)?;
        if !metadata.is_file() {
            return Ok(NativeOpen::NotAFile);
        }
        Ok(NativeOpen::Open(file))
    }
}

/// Positional read (`readSync` at an explicit offset).
#[cfg(unix)]
fn native_read_at(file: &File, buffer: &mut [u8], offset: u64) -> std::io::Result<usize> {
    use std::os::unix::fs::FileExt;
    file.read_at(buffer, offset)
}

#[cfg(not(unix))]
fn native_read_at(file: &File, buffer: &mut [u8], offset: u64) -> std::io::Result<usize> {
    let _ = (file, buffer, offset);
    Err(std::io::Error::new(
        ErrorKind::Other,
        "Contained file storage currently requires Linux directory descriptors",
    ))
}

/// Positional write (`writeSync` at an explicit offset).
#[cfg(unix)]
fn native_write_at(file: &File, bytes: &[u8], offset: u64) -> std::io::Result<usize> {
    use std::os::unix::fs::FileExt;
    file.write_at(bytes, offset)
}

#[cfg(not(unix))]
fn native_write_at(file: &File, bytes: &[u8], offset: u64) -> std::io::Result<usize> {
    let _ = (file, bytes, offset);
    Err(std::io::Error::new(
        ErrorKind::Other,
        "Contained file storage currently requires Linux directory descriptors",
    ))
}

/// Opened host file: `WindowsFile` over a native descriptor (the TS
/// `fd` branch). The descriptor closes on `close` and on drop.
struct NativeFile {
    file: Option<File>,
    readable: bool,
    writable: bool,
}

impl NativeFile {
    fn file(&self) -> &File {
        self.file.as_ref().expect("Native file is closed")
    }
}

impl WindowsFile for NativeFile {
    fn read(&self, offset: usize, length: usize) -> Vec<u8> {
        if !self.readable {
            panic!("Native file is not readable");
        }
        position(offset, length);
        let mut bytes = vec![0u8; length];
        match native_read_at(self.file(), &mut bytes, offset as u64) {
            Ok(read) => {
                bytes.truncate(read);
                bytes
            }
            Err(error) => panic!("{error}"),
        }
    }

    fn write(&mut self, offset: usize, bytes: &[u8]) -> usize {
        if !self.writable {
            panic!("Native file is not writable");
        }
        position(offset, bytes.len());
        match native_write_at(self.file(), bytes, offset as u64) {
            Ok(written) => written,
            Err(error) => panic!("{error}"),
        }
    }

    fn size(&self) -> usize {
        match self.file().metadata() {
            Ok(metadata) => metadata.len() as usize,
            Err(error) => panic!("{error}"),
        }
    }

    fn truncate(&mut self, length: usize) {
        if !self.writable {
            panic!("Native file is not writable");
        }
        position(length, 0);
        if let Err(error) = self.file().set_len(length as u64) {
            panic!("{error}");
        }
    }

    fn flush(&mut self) {
        if let Err(error) = self.file().sync_all() {
            panic!("{error}");
        }
    }

    fn close(&mut self) {
        self.file = None;
    }
}

/// Mounted read-only file: the `resources` fallback (in-memory bytes).
/// Reads clamp at EOF like `Uint8Array.slice`; writes and truncates
/// throw read-only, exactly as in TS.
struct ResourceFile {
    bytes: Vec<u8>,
    closed: bool,
}

impl ResourceFile {
    fn live(&self) {
        if self.closed {
            panic!("Native file is closed");
        }
    }
}

impl WindowsFile for ResourceFile {
    fn read(&self, offset: usize, length: usize) -> Vec<u8> {
        self.live();
        position(offset, length);
        if offset >= self.bytes.len() {
            Vec::new()
        } else {
            let end = (offset + length).min(self.bytes.len());
            self.bytes[offset..end].to_vec()
        }
    }

    fn write(&mut self, _offset: usize, _bytes: &[u8]) -> usize {
        panic!("Native mounted file is read-only");
    }

    fn size(&self) -> usize {
        self.live();
        self.bytes.len()
    }

    fn truncate(&mut self, _length: usize) {
        panic!("Native mounted file is read-only");
    }

    fn flush(&mut self) {
        self.live();
    }

    fn close(&mut self) {
        self.closed = true;
    }
}

/// Guest file factory (`classicGuestFiles`): owns the writable game
/// directory and the mounted-resource fallback map. Refused opens read
/// as missing files; throws are panics with the TS messages.
pub struct ClassicGuestFiles {
    root: PathBuf,
    resources: HashMap<String, Vec<u8>>,
}

impl ClassicGuestFiles {
    /// New factory over `root` with `resources` for the mounted fallback.
    pub fn new(root: String, resources: HashMap<String, Vec<u8>>) -> Self {
        Self {
            root: PathBuf::from(root),
            resources,
        }
    }

    /// `openFile(path, options)`: `None` is a refused open.
    pub fn open_file(
        &self,
        path: &str,
        options: &WindowsOpenOptions,
    ) -> Option<Box<dyn WindowsFile>> {
        let name = normalize_path(path);
        if let Err(message) = contained_file_parts(&name) {
            panic!("{message}");
        }
        if !(1..=5).contains(&options.creation) {
            panic!("Invalid native file creation disposition");
        }
        if open_refused(options.write, options.creation as i32, &name) {
            return None;
        }
        let create_parents = options.write && options.creation != 3 && options.creation != 5;
        match open_native(&self.root, &name, options, create_parents) {
            Ok(NativeOpen::Open(file)) => Some(Box::new(NativeFile {
                file: Some(file),
                readable: options.read,
                writable: options.write,
            })),
            Ok(NativeOpen::NotAFile) => None,
            Err(OpenFailure::Message(message)) => panic!("{message}"),
            Err(OpenFailure::Io(error)) => {
                if !opens_as_missing(&error) {
                    panic!("{error}");
                }
                if !options.write && options.creation == 3 {
                    if let Some(bytes) = self.resources.get(&name) {
                        return Some(Box::new(ResourceFile {
                            bytes: bytes.clone(),
                            closed: false,
                        }));
                    }
                }
                None
            }
        }
    }
}

/// `classicGuestFiles`: the `openFile` closure suitable for
/// `WindowsCapabilities::open_file`.
pub fn classic_guest_files(
    root: String,
    resources: HashMap<String, Vec<u8>>,
) -> Box<dyn FnMut(&str, &WindowsOpenOptions) -> Option<Box<dyn WindowsFile>>> {
    let files = ClassicGuestFiles::new(root, resources);
    Box::new(move |path, options| files.open_file(path, options))
}
