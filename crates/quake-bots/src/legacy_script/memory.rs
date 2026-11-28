// SPDX-License-Identifier: GPL-2.0-or-later
//! Script storage from Quake III Arena `botlib/l_script.c`.
//! Port of `content/legacy-script/memory.ts`.
//!
//! Buffer pointer words are offsets in the script block.
//! Pointer words resolve owner-local IDs to the lexer's actual
//! static punctuation records.

use quake_persistence::save_value::SaveReader;

use crate::behavior::library::memory::{BlockKind, BotMemory, BotMemoryRestore};
use crate::behavior::library::memory::{BotMemoryAllocation, BotMemoryCapture};
use crate::legacy_script::token_memory::{SourceTokenMemory, SOURCE_TOKEN_BYTES};

fn question<T>(
    result: Result<T, quake_persistence::save_value::SaveFormatError>,
) -> Result<T, String> {
    result.map_err(|e| e.to_string())
}

// Linux i386: four-byte pointers/longs, 12-byte long double
// aligned to four. token_t begins at 1076 and occupies 1068
// bytes; script_t.next is at 2144.
pub const SOURCE_SCRIPT_BYTES: usize = 2148;
pub const SOURCE_PUNCTUATION_TABLE_BYTES: usize = 256 * 4;

const FILENAME_BYTES: usize = 1024;
const BUFFER: usize = 1024;
const SCRIPT_POINTER: usize = 1028;
const END_POINTER: usize = 1032;
const LAST_SCRIPT_POINTER: usize = 1036;
const WHITESPACE_POINTER: usize = 1040;
const END_WHITESPACE_POINTER: usize = 1044;
const LENGTH: usize = 1048;
const LINE: usize = 1052;
const LAST_LINE: usize = 1056;
const TOKEN_AVAILABLE: usize = 1060;
const FLAGS: usize = 1064;
const PUNCTUATIONS: usize = 1068;
const PUNCTUATION_TABLE: usize = 1072;
const TOKEN: usize = 1076;
const NEXT_SCRIPT: usize = 2144;

/// Borrowed bytes view for one operation; an already returned
/// view cannot be revoked.
pub trait ScriptMemory {
    fn allocate(&mut self, size: usize, clear: bool) -> Result<ScriptMemoryAllocation, String>;
    fn free(&mut self, allocation: ScriptMemoryAllocation);
    fn bytes(&self, allocation: ScriptMemoryAllocation) -> &[u8];
    fn bytes_mut(&mut self, allocation: ScriptMemoryAllocation) -> &mut [u8];
    /// Owner-side checkpoint of the whole arena; only
    /// `BotMemory` supports it.
    fn checkpoint(&self) -> Result<crate::behavior::library::memory::BotMemoryCapture, String> {
        Err("Script memory does not support checkpoint".to_string())
    }
}

impl ScriptMemory for BotMemory<'_> {
    fn allocate(&mut self, size: usize, clear: bool) -> Result<ScriptMemoryAllocation, String> {
        self.allocate(size, BlockKind::Heap, clear, None)
            .map(ScriptMemoryAllocation)
    }

    fn free(&mut self, allocation: ScriptMemoryAllocation) {
        self.free(Some(allocation.0))
            .expect("Bot memory free of a live script allocation");
    }

    fn bytes(&self, allocation: ScriptMemoryAllocation) -> &[u8] {
        self.bytes(allocation.0)
    }

    fn bytes_mut(&mut self, allocation: ScriptMemoryAllocation) -> &mut [u8] {
        self.bytes_mut(allocation.0)
    }

    fn checkpoint(&self) -> Result<crate::behavior::library::memory::BotMemoryCapture, String> {
        self.checkpoint()
    }
}

/// One `LoadScriptFile`/`LoadScriptMemory` allocation. Kind is
/// fixed `"heap"` (source signature).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ScriptMemoryAllocation(pub BotMemoryAllocation);

/// Checkpoint reference side: maps one live allocation to its
/// owner-local save ID. Port of TS `ScriptMemoryCapture`.
pub trait ScriptMemoryCapture {
    fn reference(&self, allocation: ScriptMemoryAllocation) -> Result<usize, String>;
}

/// Restore side: maps a save ID back to its freshly restored
/// allocation. Port of TS `ScriptMemoryRestore`.
pub trait ScriptMemoryRestore {
    fn allocation(&self, id: usize) -> Result<ScriptMemoryAllocation, String>;
}

impl ScriptMemoryCapture for BotMemoryCapture {
    fn reference(&self, allocation: ScriptMemoryAllocation) -> Result<usize, String> {
        self.reference(allocation.0)
    }
}

impl ScriptMemoryRestore for BotMemoryRestore {
    fn allocation(&self, id: usize) -> Result<ScriptMemoryAllocation, String> {
        self.allocation(id).map(ScriptMemoryAllocation)
    }
}

fn view_u32(bytes: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap())
}

fn view_i32(bytes: &[u8], offset: usize) -> i32 {
    i32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap())
}

fn set_u32(bytes: &mut [u8], offset: usize, value: u32) {
    bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
}

fn set_i32(bytes: &mut [u8], offset: usize, value: i32) {
    bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
}

/// One `LoadScriptFile`/`LoadScriptMemory` allocation and its
/// punctuation table.
pub struct SourceScriptStorage<'a> {
    memory: &'a mut dyn ScriptMemory,
    allocation: ScriptMemoryAllocation,
    punctuation_table: Option<ScriptMemoryAllocation>,
    token: SourceTokenMemory,
    disposed: bool,
}

/// `SourceScriptStorage::allocate` (`LoadScriptFile`).
pub fn storage_allocate<'a>(
    length: usize,
    path: &str,
    memory: &'a mut dyn ScriptMemory,
) -> Result<SourceScriptStorage<'a>, String> {
    if length > 0x7fffffff_usize.saturating_sub(SOURCE_SCRIPT_BYTES + 1) {
        return Err("script allocation must fit its nonnegative source signed size".to_string());
    }
    let allocation = memory.allocate(SOURCE_SCRIPT_BYTES + length + 1, true)?;
    let mut storage = SourceScriptStorage {
        memory,
        allocation,
        punctuation_table: None,
        token: SourceTokenMemory::new_zero(),
        disposed: false,
    };
    {
        let bytes = storage.memory_bytes_mut();
        bytes[..SOURCE_SCRIPT_BYTES].fill(0);
        let characters: Vec<char> = path.chars().collect();
        let mut index = 0usize;
        loop {
            let character = if index < characters.len() {
                characters[index] as u32
            } else {
                0
            };
            if index >= FILENAME_BYTES {
                return Err(
                    "LoadScript filename exceeds its 1024-byte source allocation".to_string(),
                );
            }
            if character > 255 {
                return Err("LoadScript filename requires source byte characters".to_string());
            }
            bytes[index] = character as u8;
            if character == 0 {
                break;
            }
            index += 1;
        }
    }
    {
        let bytes = storage.memory_bytes_mut();
        set_u32(bytes, BUFFER, SOURCE_SCRIPT_BYTES as u32);
        bytes[SOURCE_SCRIPT_BYTES + length] = 0;
        set_i32(bytes, LENGTH, length as i32);
        set_u32(bytes, SCRIPT_POINTER, SOURCE_SCRIPT_BYTES as u32);
        set_u32(bytes, LAST_SCRIPT_POINTER, SOURCE_SCRIPT_BYTES as u32);
        set_u32(bytes, END_POINTER, (SOURCE_SCRIPT_BYTES + length) as u32);
        set_i32(bytes, TOKEN_AVAILABLE, 0);
        set_i32(bytes, LINE, 1);
        set_i32(bytes, LAST_LINE, 1);
    }
    Ok(storage)
}

impl<'a> SourceScriptStorage<'a> {
    fn memory_bytes_mut(&mut self) -> &mut [u8] {
        self.memory.bytes_mut(self.allocation)
    }

    pub fn token(&self) -> &SourceTokenMemory {
        &self.token
    }

    pub fn token_mut(&mut self) -> &mut SourceTokenMemory {
        &mut self.token
    }

    pub fn capture_save_state(
        &self,
        capture: &impl ScriptMemoryCapture,
    ) -> Result<ScriptStorageCheckpoint, String> {
        if self.disposed {
            return Err("Cannot checkpoint disposed script storage".to_string());
        }
        Ok(ScriptStorageCheckpoint {
            allocation: capture.reference(self.allocation)?,
            punctuation_table: match self.punctuation_table {
                None => None,
                Some(table) => Some(capture.reference(table)?),
            },
            token_bytes: self.token.bytes().to_vec(),
            token_extent: self.token.text_extent,
        })
    }

    pub fn restore_save_state(
        value: &serde_json::Value,
        memory: &'a mut dyn ScriptMemory,
        restore: &impl ScriptMemoryRestore,
    ) -> Result<SourceScriptStorage<'a>, String> {
        let reader = SaveReader::with_path(value, "script.storage");
        let allocation_id =
            question(reader.field("allocation")).and_then(|field| question(field.integer(0)))?;
        let allocation = restore.allocation(allocation_id as usize)?;
        {
            let bytes = memory.bytes(allocation);
            if bytes.len() < SOURCE_SCRIPT_BYTES + 1 {
                return Err("script.storage: invalid script storage extent".to_string());
            }
        }
        let mut storage = SourceScriptStorage {
            memory,
            allocation,
            punctuation_table: None,
            token: SourceTokenMemory::new_zero(),
            disposed: false,
        };
        let table_id = question(reader.field("punctuationTable")).and_then(|field| {
            field
                .nullable(|cell| cell.integer(0))
                .map_err(|e| e.to_string())
        })?;
        if let Some(table_id) = table_id {
            let table = restore.allocation(table_id as usize)?;
            if storage.memory.bytes(table).len() != SOURCE_PUNCTUATION_TABLE_BYTES {
                return Err("script.storage: invalid punctuation table extent".to_string());
            }
            storage.punctuation_table = Some(table);
        }
        let token_reader = question(reader.field("token"))?;
        let expected = {
            let bytes = storage.memory.bytes(storage.allocation).to_vec();
            bytes[TOKEN..TOKEN + SOURCE_TOKEN_BYTES].to_vec()
        };
        storage
            .token
            .restore_save_state(token_reader, true, Some(&expected))?;
        // The TypeScript token borrows the restored allocation, so its
        // bytes are the verified allocation slice.
        storage.token.bytes_mut().copy_from_slice(&expected);
        // Restore validates the buffer pointers and filename terminator,
        // like `void script.buffer; void script.path` in the source.
        {
            let bytes = storage.memory.bytes(storage.allocation);
            let start = view_u32(bytes, BUFFER) as usize;
            let end = view_u32(bytes, END_POINTER) as usize;
            if start != SOURCE_SCRIPT_BYTES || end < start || end >= bytes.len() {
                return Err(
                    "script.storage: script buffer pointers are outside their allocation"
                        .to_string(),
                );
            }
            let terminated = bytes.iter().take(FILENAME_BYTES).any(|&b| b == 0);
            if !terminated {
                return Err(
                    "script.storage: script filename lacks its source terminator".to_string(),
                );
            }
        }
        Ok(storage)
    }

    /// SetScriptPunctuations allocates, clears and populates
    /// before publishing its set.
    pub fn set_default_punctuations(&mut self, heads: &[i32]) -> Result<(), String> {
        if heads.len() != 256 {
            return Err("script punctuation table requires 256 heads".to_string());
        }
        if view_u32(self.memory_bytes_mut(), PUNCTUATION_TABLE) == 0 {
            let table = self
                .memory
                .allocate(SOURCE_PUNCTUATION_TABLE_BYTES, false)?;
            self.punctuation_table = Some(table);
            set_u32(self.memory_bytes_mut(), PUNCTUATION_TABLE, 1);
        }
        if view_u32(self.memory_bytes_mut(), PUNCTUATION_TABLE) != 1
            || self.punctuation_table.is_none()
        {
            return Err(
                "script punctuation pointer does not identify its table allocation".to_string(),
            );
        }
        let table = self.punctuation_table.expect("table");
        let bytes = self.memory.bytes_mut(table);
        bytes.fill(0);
        for (index, &head) in heads.iter().enumerate() {
            bytes[index * 4..index * 4 + 4].copy_from_slice(&(head as u32).to_le_bytes());
        }
        set_u32(self.memory_bytes_mut(), PUNCTUATIONS, 1);
        Ok(())
    }

    pub fn path(&self) -> String {
        let bytes = self.memory.bytes(self.allocation);
        let mut result = String::new();
        for index in 0..FILENAME_BYTES {
            let byte = *bytes
                .get(index)
                .expect("script filename is outside its allocation");
            if byte == 0 {
                return result;
            }
            result.push(byte as char);
        }
        panic!("script filename lacks its source terminator");
    }

    /// Compatibility observation; scanners retain this storage,
    /// never this copy.
    pub fn text(&self) -> String {
        let bytes = self.buffer();
        let mut text = String::new();
        for byte in bytes {
            if byte == 0 {
                break;
            }
            text.push(byte as char);
        }
        text
    }

    /// `LoadScriptFile` buffer fill: the allocation already
    /// carries the length and terminator.
    pub fn set_buffer(&mut self, bytes: &[u8]) {
        let end = view_u32(self.memory_bytes_mut(), END_POINTER) as usize;
        let length = view_i32(self.memory_bytes_mut(), LENGTH) as usize;
        assert_eq!(bytes.len(), length, "script buffer fill size mismatch");
        let target = self.memory_bytes_mut();
        target[SOURCE_SCRIPT_BYTES..end].copy_from_slice(bytes);
    }

    /// FS_Read borrows the original length, excluding the
    /// initialized NUL byte.
    pub fn buffer(&self) -> Vec<u8> {
        let bytes = self.memory.bytes(self.allocation);
        let start = view_u32(bytes, BUFFER) as usize;
        let end = view_u32(bytes, END_POINTER) as usize;
        if start != SOURCE_SCRIPT_BYTES || end < start || end >= bytes.len() {
            panic!("script buffer pointers are outside their allocation");
        }
        bytes[start..end].to_vec()
    }

    pub fn length(&self) -> i32 {
        view_i32(self.memory.bytes(self.allocation), LENGTH)
    }

    pub fn next_script(&self) -> u32 {
        view_u32(self.memory.bytes(self.allocation), NEXT_SCRIPT)
    }

    pub fn set_next_script(&mut self, value: u32) {
        set_u32(self.memory_bytes_mut(), NEXT_SCRIPT, value);
    }

    pub fn offset(&self) -> u32 {
        view_u32(self.memory.bytes(self.allocation), SCRIPT_POINTER) - SOURCE_SCRIPT_BYTES as u32
    }

    pub fn set_offset(&mut self, value: u32) {
        set_u32(
            self.memory_bytes_mut(),
            SCRIPT_POINTER,
            SOURCE_SCRIPT_BYTES as u32 + value,
        );
    }

    pub fn last_offset(&self) -> u32 {
        view_u32(self.memory.bytes(self.allocation), LAST_SCRIPT_POINTER)
            - SOURCE_SCRIPT_BYTES as u32
    }

    pub fn lines_crossed(&self) -> i32 {
        self.line() - view_i32(self.memory.bytes(self.allocation), LAST_LINE)
    }

    pub fn next_whitespace_char(&mut self) -> i32 {
        let bytes = self.memory.bytes(self.allocation).to_vec();
        let pointer = view_u32(&bytes, WHITESPACE_POINTER) as usize;
        let binding = view_u32(&bytes, END_WHITESPACE_POINTER) as usize;
        if pointer == binding {
            return 0;
        }
        if pointer < SOURCE_SCRIPT_BYTES {
            panic!("script whitespace pointer exceeds its source allocation");
        }
        let byte = bytes[pointer] as i32;
        let signed = if byte < 128 { byte } else { byte - 256 };
        set_u32(
            self.memory_bytes_mut(),
            WHITESPACE_POINTER,
            (pointer + 1) as u32,
        );
        signed
    }

    pub fn line(&self) -> i32 {
        view_i32(self.memory.bytes(self.allocation), LINE)
    }

    pub fn set_line(&mut self, value: i32) {
        set_i32(self.memory_bytes_mut(), LINE, value);
    }

    pub fn flags(&self) -> i32 {
        view_i32(self.memory.bytes(self.allocation), FLAGS)
    }

    pub fn set_flags(&mut self, value: i32) {
        set_i32(self.memory_bytes_mut(), FLAGS, value);
    }

    pub fn token_available(&self) -> bool {
        view_i32(self.memory.bytes(self.allocation), TOKEN_AVAILABLE) != 0
    }

    pub fn set_token_available(&mut self, value: bool) {
        set_i32(
            self.memory_bytes_mut(),
            TOKEN_AVAILABLE,
            if value { 1 } else { 0 },
        );
    }

    pub fn begin_token(&mut self) {
        let bytes = self.memory.bytes(self.allocation).to_vec();
        let pointer = view_u32(&bytes, SCRIPT_POINTER);
        set_u32(self.memory_bytes_mut(), LAST_SCRIPT_POINTER, pointer);
        set_i32(self.memory_bytes_mut(), LAST_LINE, view_i32(&bytes, LINE));
        set_u32(self.memory_bytes_mut(), WHITESPACE_POINTER, pointer);
    }

    pub fn end_whitespace(&mut self) {
        let bytes = self.memory.bytes(self.allocation).to_vec();
        set_u32(
            self.memory_bytes_mut(),
            END_WHITESPACE_POINTER,
            view_u32(&bytes, SCRIPT_POINTER),
        );
    }

    pub fn punctuation_head(&self, character: i32) -> u32 {
        let bytes = self.memory.bytes(self.allocation).to_vec();
        if view_u32(&bytes, PUNCTUATIONS) != 1
            || view_u32(&bytes, PUNCTUATION_TABLE) != 1
            || self.punctuation_table.is_none()
        {
            panic!("script punctuation pointer does not identify its default table");
        }
        assert!(
            (0..=255).contains(&character),
            "script punctuation lookup requires a source byte"
        );
        view_u32(
            self.memory.bytes(self.punctuation_table.unwrap()),
            (character * 4) as usize,
        )
    }

    /// LoadScriptMemory copies after both allocations and
    /// punctuation publication.
    pub fn copy_text(&mut self, text: &str) -> Result<(), String> {
        let buffer = self.buffer();
        // `text.len()` is a UTF-8 byte count; the source counts one unit
        // per character.
        let characters: Vec<char> = text.chars().collect();
        if characters.len() != buffer.len() {
            return Err("script text does not match its allocated length".to_string());
        }
        for (index, character) in characters.iter().enumerate() {
            let byte = *character as u32;
            if byte > 255 {
                return Err(format!(
                    "LoadScriptMemory input is not a source byte at {}",
                    index
                ));
            }
            self.memory.bytes_mut(self.allocation)[SOURCE_SCRIPT_BYTES + index] = byte as u8;
        }
        Ok(())
    }

    /// COM_Compress writes back into the loaded buffer without
    /// moving end_p.
    pub fn compress(&mut self) {
        let mut bytes = self.memory_bytes_mut().to_vec();
        let start = view_u32(&bytes, BUFFER) as usize;
        let mut input = start;
        let mut output = start;
        let mut newline = false;
        let mut whitespace = false;
        let read = |bytes: &[u8], offset: usize| -> u8 {
            *bytes
                .get(offset)
                .expect("COM_Compress read outside its script allocation")
        };
        loop {
            let byte = read(&bytes, input);
            if byte == 0 {
                break;
            }
            if byte == 47 && read(&bytes, input + 1) == 47 {
                loop {
                    let byte = read(&bytes, input);
                    if byte == 0 || byte == 10 {
                        break;
                    }
                    input += 1;
                }
            } else if byte == 47 && read(&bytes, input + 1) == 42 {
                loop {
                    let first = read(&bytes, input);
                    if first == 0 || (first == 42 && read(&bytes, input + 1) == 47) {
                        break;
                    }
                    input += 1;
                }
                if read(&bytes, input) != 0 {
                    input += 2;
                }
            } else if byte == 10 || byte == 13 {
                newline = true;
                input += 1;
            } else if byte == 32 || byte == 9 {
                whitespace = true;
                input += 1;
            } else {
                if newline {
                    bytes[output] = 10;
                    output += 1;
                    newline = false;
                    whitespace = false;
                }
                if whitespace {
                    bytes[output] = 32;
                    output += 1;
                    whitespace = false;
                }
                let copied = read(&bytes, input);
                bytes[output] = copied;
                output += 1;
                input += 1;
                if copied == 34 {
                    loop {
                        let byte = read(&bytes, input);
                        if byte == 0 || byte == 34 {
                            break;
                        }
                        bytes[output] = read(&bytes, input);
                        output += 1;
                        input += 1;
                    }
                    if read(&bytes, input) == 34 {
                        bytes[output] = read(&bytes, input);
                        output += 1;
                        input += 1;
                    }
                }
            }
        }
        bytes[output] = 0;
        set_i32(&mut bytes, LENGTH, (output - start) as i32);
        self.memory_bytes_mut().copy_from_slice(&bytes);
    }

    pub fn reset(&mut self) {
        let bytes = self.memory.bytes(self.allocation).to_vec();
        let pointer = view_u32(&bytes, BUFFER);
        set_u32(self.memory_bytes_mut(), SCRIPT_POINTER, pointer);
        set_u32(self.memory_bytes_mut(), LAST_SCRIPT_POINTER, pointer);
        set_u32(self.memory_bytes_mut(), WHITESPACE_POINTER, 0);
        set_u32(self.memory_bytes_mut(), END_WHITESPACE_POINTER, 0);
        set_i32(self.memory_bytes_mut(), TOKEN_AVAILABLE, 0);
        set_i32(self.memory_bytes_mut(), LINE, 1);
        set_i32(self.memory_bytes_mut(), LAST_LINE, 1);
        self.token.clear();
    }

    /// FreeScript frees the punctuation table before its
    /// containing script block.
    pub fn dispose(&mut self) {
        if self.disposed {
            return;
        }
        let bytes = self.memory.bytes(self.allocation).to_vec();
        let pointer = view_u32(&bytes, PUNCTUATION_TABLE);
        if pointer != 0 {
            if pointer != 1 {
                panic!("script punctuation pointer does not identify its table allocation");
            }
            let table = self.punctuation_table.expect("table");
            self.memory.free(table);
        }
        self.memory.free(self.allocation);
        self.disposed = true;
    }
}

pub struct ScriptStorageCheckpoint {
    pub allocation: usize,
    pub punctuation_table: Option<usize>,
    pub token_bytes: Vec<u8>,
    pub token_extent: Option<usize>,
}

/// COM_Compress over a string: comments out, whitespace runs
/// reduced to one space or newline, quoted text kept.
pub fn compress_script_text(text: &str) -> String {
    // Walk characters like the TypeScript `charCodeAt` walk so
    // non-ASCII source bytes are kept as-is.
    let characters: Vec<char> = text.chars().collect();
    let mut output = String::new();
    let mut newline = false;
    let mut whitespace = false;
    let mut index = 0usize;
    let at = |characters: &[char], offset: usize| -> char {
        characters.get(offset).copied().unwrap_or('\0')
    };
    loop {
        let byte = at(&characters, index);
        if byte == '\0' {
            break;
        }
        if byte == '/' && at(&characters, index + 1) == '/' {
            loop {
                let byte = at(&characters, index);
                if byte == '\0' || byte == '\n' {
                    break;
                }
                index += 1;
            }
        } else if byte == '/' && at(&characters, index + 1) == '*' {
            loop {
                let first = at(&characters, index);
                if first == '\0' || (first == '*' && at(&characters, index + 1) == '/') {
                    break;
                }
                index += 1;
            }
            if at(&characters, index) != '\0' {
                index += 2;
            }
        } else if byte == '\n' || byte == '\r' {
            newline = true;
            index += 1;
        } else if byte == ' ' || byte == '\t' {
            whitespace = true;
            index += 1;
        } else {
            if newline {
                output.push('\n');
                newline = false;
                whitespace = false;
            }
            if whitespace {
                output.push(' ');
                whitespace = false;
            }
            output.push(characters[index]);
            index += 1;
            if byte == '"' {
                loop {
                    let byte = at(&characters, index);
                    if byte == '\0' || byte == '"' {
                        break;
                    }
                    output.push(characters[index]);
                    index += 1;
                }
                if at(&characters, index) == '"' {
                    output.push(characters[index]);
                    index += 1;
                }
            }
        }
    }
    output
}
