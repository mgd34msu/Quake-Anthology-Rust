// SPDX-License-Identifier: GPL-2.0-or-later
//! Library variables translated from id Software's
//! `botlib/l_libvar.c`. Port of `bots/behavior/library/libvars.ts`.

use std::collections::{HashMap, HashSet};

use super::memory::{
    BotMemory, BotMemoryAllocation, BotMemoryCapture, BotMemoryCheckpoint, BotMemoryRestore,
};

fn f(value: f64) -> f64 {
    value as f32 as f64
}

/// Release32 `libvar_t`: two pointers, int, qboolean, float, next pointer.
const RECORD_BYTES: usize = 24;

/// Case-insensitive name comparison over borrowed bytes (0-99998).
fn same_name(name: &[u8], read_byte: &dyn Fn(usize) -> Option<u8>) -> bool {
    for index in 0..99999 {
        let a = name.get(index).copied();
        let b = read_byte(index);
        if a.is_none() || b.is_none() {
            panic!("Source name read requires an allocated byte");
        }
        let a = a.unwrap();
        let b = b.unwrap();
        let left = if (97..=122).contains(&a) { a - 32 } else { a };
        let right = if (97..=122).contains(&b) { b - 32 } else { b };
        if left != right {
            return false;
        }
        if a == 0 {
            return true;
        }
    }
    true
}

/// Latin-1 text before NUL; `RangeError` beyond U+00FF.
pub fn byte_cstring(text: &str) -> Result<String, String> {
    let terminator = text.find('\0');
    let visible = match terminator {
        Some(index) => &text[..index],
        None => text,
    };
    for character in visible.chars() {
        if character as u32 > 0xff {
            return Err(
                "Bot library variable text must contain only Latin-1 bytes before NUL".to_string(),
            );
        }
    }
    Ok(visible.to_string())
}

fn parse_value(text: &str) -> Result<f32, String> {
    let bytes = text.as_bytes();
    let mut denominator: i64 = 0;
    let mut value = 0.0f64;
    let mut index = 0;
    while index < bytes.len() {
        let mut byte = bytes[index];
        if !((48..=57).contains(&byte)) {
            if denominator != 0 || byte != b'.' {
                return Ok(0.0);
            }
            denominator = 10;
            index += 1;
            if index == bytes.len() {
                // Port policy: a terminal dot is nonnumeric; C would
                // read beyond its owned string.
                return Ok(0.0);
            }
            byte = bytes[index];
        }
        if denominator != 0 {
            // Native x64 signed-char, binary32 division/addition;
            // the post-dot byte is unchecked in C.
            let signed_byte: i64 = if byte < 128 {
                byte as i64
            } else {
                byte as i64 - 256
            };
            value = f(value + f((signed_byte - 48) as f64 / denominator as f64));
            if denominator.saturating_mul(10) > 2147483647 {
                return Err(
                    "LibVarStringValue: fractional denominator would overflow the source signed int"
                        .to_string(),
                );
            }
            denominator *= 10;
        } else {
            // The source literal 10.0 promotes this expression to
            // double before float assignment.
            value = f(value * 10.0 + (byte as i64 - 48) as f64);
        }
        index += 1;
    }
    Ok(value as f32)
}

/// Native x64 binary32/signed-char parsing; terminal-dot
/// undefined inputs use numeric zero.
pub fn lib_var_string_value(text: &str) -> Result<f32, String> {
    parse_value(&byte_cstring(text)?)
}

/// One libvar value (pointer-word accessors over the record bytes).
#[derive(Clone, Debug, PartialEq)]
pub struct BotLibVar {
    pub name: String,
    pub string: String,
    pub flags: i32,
    pub modified: bool,
    pub value: f32,
}

struct VariableRecord {
    allocation: BotMemoryAllocation,
}

struct StringPointer {
    allocation: BotMemoryAllocation,
    offset: usize,
}

pub struct BotLibVarsCapture {
    pub next_pointer: u64,
    pub head: u32,
    pub records: Vec<(u32, usize)>,
    pub strings: Vec<(u32, usize, usize)>,
}

enum LibVarsMemory<'a> {
    Borrowed(&'a mut BotMemory<'a>),
    Owned(Box<BotMemory<'a>>),
}

impl<'a> std::ops::Deref for LibVarsMemory<'a> {
    type Target = BotMemory<'a>;

    fn deref(&self) -> &Self::Target {
        match self {
            LibVarsMemory::Borrowed(memory) => memory,
            LibVarsMemory::Owned(memory) => memory,
        }
    }
}

impl<'a> std::ops::DerefMut for LibVarsMemory<'a> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        match self {
            LibVarsMemory::Borrowed(memory) => memory,
            LibVarsMemory::Owned(memory) => memory,
        }
    }
}

pub struct BotLibVars<'a> {
    /// Pointer words contain owner-local IDs, not native virtual addresses.
    memory: LibVarsMemory<'a>,
    records: HashMap<u32, VariableRecord>,
    strings: HashMap<u32, StringPointer>,
    next_pointer: u64,
    head: u32,
}

impl<'a> BotLibVars<'a> {
    pub fn new(memory: &'a mut BotMemory<'a>) -> Self {
        BotLibVars {
            memory: LibVarsMemory::Borrowed(memory),
            records: HashMap::new(),
            strings: HashMap::new(),
            next_pointer: 1,
            head: 0,
        }
    }

    /// Constructs a `BotLibVars` owning its [`BotMemory`] directly so it
    /// drops cleanly without leaking.
    pub fn with_owned_memory(memory: BotMemory<'a>) -> Self {
        BotLibVars {
            memory: LibVarsMemory::Owned(Box::new(memory)),
            records: HashMap::new(),
            strings: HashMap::new(),
            next_pointer: 1,
            head: 0,
        }
    }

    fn pointer(&mut self) -> Result<u32, String> {
        if self.next_pointer > 0xffffffff {
            return Err("Bot library variable pointer IDs exhausted".to_string());
        }
        let pointer = self.next_pointer as u32;
        self.next_pointer += 1;
        Ok(pointer)
    }

    pub fn memory_restore(
        &mut self,
        image: &BotMemoryCheckpoint,
    ) -> Result<BotMemoryRestore, String> {
        self.memory.restore(image)
    }

    pub fn capture_self(&self) -> Result<(BotMemoryCapture, BotLibVarsCapture), String> {
        let capture = self.memory.checkpoint()?;
        let lib_capture = self.checkpoint(&capture)?;
        Ok((capture, lib_capture))
    }

    pub fn checkpoint(&self, memory: &BotMemoryCapture) -> Result<BotLibVarsCapture, String> {
        let mut records = Vec::new();
        for (pointer, record) in &self.records {
            records.push((*pointer, memory.reference(record.allocation)?));
        }
        let mut strings = Vec::new();
        for (pointer, reference) in &self.strings {
            strings.push((
                *pointer,
                memory.reference(reference.allocation)?,
                reference.offset,
            ));
        }
        Ok(BotLibVarsCapture {
            next_pointer: self.next_pointer,
            head: self.head,
            records,
            strings,
        })
    }

    pub fn restore(
        &mut self,
        image: &BotLibVarsCapture,
        memory: &BotMemoryRestore,
    ) -> Result<(), String> {
        if !self.records.is_empty()
            || !self.strings.is_empty()
            || image.next_pointer < 1
            || image.next_pointer > 0x100000000u64
        {
            return Err("Invalid bot library variable restoration".to_string());
        }
        let mut pointers: HashSet<u32> = HashSet::new();
        let mut admit = |pointer: u32| -> Result<(), String> {
            if (pointer as u64) >= image.next_pointer
                || !(1..image.next_pointer).contains(&(pointer as u64))
                || pointers.contains(&pointer)
            {
                return Err("Invalid saved bot variable pointer".to_string());
            }
            pointers.insert(pointer);
            Ok(())
        };
        let mut strings: HashMap<u32, StringPointer> = HashMap::new();
        for (pointer, allocation_ref, offset) in &image.strings {
            admit(*pointer)?;
            let allocation = memory.allocation(*allocation_ref)?;
            let bytes = self.memory.bytes(allocation);
            if *offset >= bytes.len() || !bytes[*offset..].contains(&0) {
                return Err("Invalid saved bot variable string".to_string());
            }
            strings.insert(
                *pointer,
                StringPointer {
                    allocation,
                    offset: *offset,
                },
            );
        }
        let mut records: HashMap<u32, VariableRecord> = HashMap::new();
        for (pointer, allocation_ref) in &image.records {
            admit(*pointer)?;
            let allocation = memory.allocation(*allocation_ref)?;
            if self.memory.bytes(allocation).len() < RECORD_BYTES + 1 {
                return Err("Saved bot variable record is truncated".to_string());
            }
            let name_word = Self::record_u32(self.memory.bytes(allocation), 0);
            let string_word = Self::record_u32(self.memory.bytes(allocation), 4);
            if !strings.contains_key(&name_word) || !strings.contains_key(&string_word) {
                return Err("Saved bot variable string reference is missing".to_string());
            }
            records.insert(*pointer, VariableRecord { allocation });
        }
        let mut visited: HashSet<u32> = HashSet::new();
        let mut pointer = image.head;
        while pointer != 0 {
            let Some(record) = records.get(&pointer) else {
                return Err("Invalid saved bot variable list".to_string());
            };
            if visited.contains(&pointer) {
                return Err("Invalid saved bot variable list".to_string());
            }
            visited.insert(pointer);
            pointer = Self::record_u32(self.memory.bytes(record.allocation), 20);
        }
        if visited.len() != records.len() {
            return Err("Saved bot variable list has unreachable records".to_string());
        }
        self.records = records;
        self.strings = strings;
        self.head = image.head;
        self.next_pointer = image.next_pointer;
        Ok(())
    }

    pub fn reference(&self, variable: &BotLibVar) -> Result<u32, String> {
        for (pointer, record) in &self.records {
            if self.record_value(record) == *variable {
                return Ok(*pointer);
            }
        }
        Err("Bot library variable reference belongs to another owner".to_string())
    }

    pub fn resolve(&self, pointer: u32) -> BotLibVar {
        self.record_value(self.record(pointer))
    }

    fn record(&self, pointer: u32) -> &VariableRecord {
        self.records
            .get(&pointer)
            .expect("Bot library variable record pointer is not live")
    }

    fn read_string(&self, pointer: u32) -> String {
        let Some(reference) = self.strings.get(&pointer) else {
            panic!("Bot library variable string pointer is null or freed");
        };
        let bytes = self.memory.bytes(reference.allocation);
        let mut text = String::new();
        for &byte in bytes.iter().skip(reference.offset) {
            if byte == 0 {
                return text;
            }
            text.push(byte as char);
        }
        panic!("Bot library variable string has no allocated terminator");
    }

    fn record_view_u32(&self, record: &VariableRecord, offset: usize) -> u32 {
        Self::record_u32(self.memory.bytes(record.allocation), offset)
    }

    fn record_u32(bytes: &[u8], offset: usize) -> u32 {
        u32::from_le_bytes([
            bytes[offset],
            bytes[offset + 1],
            bytes[offset + 2],
            bytes[offset + 3],
        ])
    }

    fn record_value(&self, record: &VariableRecord) -> BotLibVar {
        let bytes = self.memory.bytes(record.allocation);
        let name = self.read_string(Self::record_u32(bytes, 0));
        let string = self.read_string(Self::record_u32(bytes, 4));
        let flags = i32::from_le_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]);
        let modified = i32::from_le_bytes([bytes[12], bytes[13], bytes[14], bytes[15]]) != 0;
        let value = f32::from_le_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
        BotLibVar {
            name,
            string,
            flags,
            modified,
            value,
        }
    }

    fn allocate(&mut self, name: &str) -> VariableRecord {
        let pointer = self.pointer().expect("pointer IDs");
        let name_pointer = self.pointer().expect("pointer IDs");
        let allocation = self
            .memory
            .allocate(
                RECORD_BYTES + name.len() + 1,
                super::memory::BlockKind::Heap,
                false,
                None,
            )
            .expect("record allocation");
        {
            let bytes = self.memory.bytes_mut(allocation);
            bytes[..RECORD_BYTES].fill(0);
            for (index, byte) in name.bytes().enumerate() {
                let cell = &mut bytes[RECORD_BYTES + index];
                *cell = byte;
            }
            bytes[RECORD_BYTES + name.len()] = 0;
        }
        {
            let bytes = self.memory.bytes_mut(allocation);
            bytes[0..4].copy_from_slice(&name_pointer.to_le_bytes());
            bytes[20..24].copy_from_slice(&self.head.to_le_bytes());
        }
        self.strings.insert(
            name_pointer,
            StringPointer {
                allocation,
                offset: RECORD_BYTES,
            },
        );
        self.records.insert(pointer, VariableRecord { allocation });
        self.head = pointer;
        VariableRecord { allocation }
    }

    fn assign(&mut self, record: &VariableRecord, text: &str, numeric_value: f32) {
        let pointer = self.pointer().expect("pointer IDs");
        let allocation = self
            .memory
            .allocate(text.len() + 1, super::memory::BlockKind::Heap, false, None)
            .expect("string allocation");
        self.strings.insert(
            pointer,
            StringPointer {
                allocation,
                offset: 0,
            },
        );
        let old = self.strings.keys().copied().find(|candidate| {
            let bytes = self.memory.bytes(record.allocation);
            Self::record_u32(bytes, 4) == *candidate
        });
        {
            let bytes = self.memory.bytes_mut(record.allocation);
            bytes[4..8].copy_from_slice(&pointer.to_le_bytes());
            bytes[12..16].copy_from_slice(&1i32.to_le_bytes());
            bytes[16..20].copy_from_slice(&numeric_value.to_le_bytes());
        }
        if let Some(old) = old {
            self.strings.remove(&old);
        }
        let bytes = self.memory.bytes_mut(allocation);
        for (index, byte) in text.bytes().enumerate() {
            bytes[index] = byte;
        }
        bytes[text.len()] = 0;
    }

    fn free_string(&mut self, record: &VariableRecord) {
        let bytes = self.memory.bytes(record.allocation);
        let pointer = Self::record_u32(bytes, 4);
        let Some(reference) = self.strings.remove(&pointer) else {
            panic!("Bot library variable string pointer is not owned");
        };
        self.memory
            .free(Some(reference.allocation))
            .expect("free string");
        // Allocation failure retains the source dangling pointer. A
        // subsequent access or source deallocation reaches
        // BotMemory's freed-allocation guard.
    }

    pub fn get(&self, name: &str) -> Option<BotLibVar> {
        let visible = byte_cstring(name).expect("name bytes");
        self.get_by_name_bytes(&|index| visible.as_bytes().get(index).copied().or(Some(0)))
            .map(|record| self.record_value(record))
    }

    pub fn get_string(&self, name: &str) -> String {
        self.get(name).map(|v| v.string).unwrap_or_default()
    }

    /// `LibVarGetString`/`Q_stricmp`: read a borrowed name only
    /// while candidates still match.
    pub fn get_string_by_name_bytes(
        &self,
        read_byte: Option<&dyn Fn(usize) -> Option<u8>>,
    ) -> String {
        self.get_by_name_bytes_opt(read_byte)
            .map(|record| self.record_value(record).string)
            .unwrap_or_default()
    }

    fn get_by_name_bytes(
        &self,
        read_byte: &dyn Fn(usize) -> Option<u8>,
    ) -> Option<&VariableRecord> {
        self.get_by_name_bytes_opt(Some(read_byte))
    }

    fn get_by_name_bytes_opt(
        &self,
        read_byte: Option<&dyn Fn(usize) -> Option<u8>>,
    ) -> Option<&VariableRecord> {
        let read_byte = read_byte?;
        // LibVarAlloc prepends new variables; updating an existing
        // variable leaves its position alone.
        let mut pointer = self.head;
        while pointer != 0 {
            let variable = self.record(pointer);
            let bytes = self.memory.bytes(variable.allocation);
            let name = &bytes[RECORD_BYTES..];
            if same_name(name, read_byte) {
                return Some(variable);
            }
            pointer = self.record_view_u32(variable, 20);
        }
        None
    }

    pub fn get_value(&self, name: &str) -> f32 {
        self.get(name).map(|v| v.value).unwrap_or(0.0)
    }

    pub fn get_or_create(&mut self, name: &str, default_value: &str) -> BotLibVar {
        let visible_name = byte_cstring(name).expect("name bytes");
        if let Some(existing) = self.get(&visible_name) {
            return existing;
        }
        let text = byte_cstring(default_value).expect("default bytes");
        let numeric_value = parse_value(&text).expect("default numeric");
        let variable = self.allocate(&visible_name);
        self.assign(&variable, &text, numeric_value);
        self.record_value(&variable)
    }

    pub fn string(&mut self, name: &str, default_value: &str) -> String {
        self.get_or_create(name, default_value).string
    }

    pub fn value(&mut self, name: &str, default_value: &str) -> f32 {
        self.get_or_create(name, default_value).value
    }

    pub fn set(&mut self, name: &str, value: &str) {
        let visible_name = byte_cstring(name).expect("name bytes");
        let text = byte_cstring(value).expect("value bytes");
        let numeric_value = parse_value(&text).expect("value numeric");
        let existing = self.find_pointer(&visible_name);
        let variable = if let Some(pointer) = existing {
            let allocation = self.record(pointer).allocation;
            self.free_string(&VariableRecord { allocation });
            VariableRecord { allocation }
        } else {
            self.allocate(&visible_name)
        };
        self.assign(&variable, &text, numeric_value);
    }

    fn find_pointer(&self, name: &str) -> Option<u32> {
        let mut pointer = self.head;
        while pointer != 0 {
            let variable = self.record(pointer);
            let bytes = self.memory.bytes(variable.allocation);
            if same_name(&bytes[RECORD_BYTES..], &|index| {
                name.as_bytes().get(index).copied().or(Some(0))
            }) {
                return Some(pointer);
            }
            pointer = self.record_view_u32(variable, 20);
        }
        None
    }

    /// `LibVarSet` consumes a full borrowed name only when
    /// `LibVarAlloc` needs a new variable.
    pub fn set_by_name_bytes(
        &mut self,
        read_byte: Option<&dyn Fn(usize) -> Option<u8>>,
        read_name: &dyn Fn() -> String,
        value: &str,
    ) {
        let existing = self.get_by_name_bytes_opt(read_byte);
        let name = match existing {
            Some(record) => self.record_value(record).name,
            None => read_name(),
        };
        self.set(&name, value);
    }

    pub fn changed(&self, name: &str) -> bool {
        self.get(name).map(|v| v.modified).unwrap_or(false)
    }

    pub fn set_not_modified(&mut self, name: &str) {
        let visible = byte_cstring(name).expect("name bytes");
        if let Some(variable) =
            self.get_by_name_bytes(&|index| visible.as_bytes().get(index).copied().or(Some(0)))
        {
            let allocation = variable.allocation;
            let bytes = self.memory.bytes_mut(allocation);
            bytes[12..16].copy_from_slice(&0i32.to_le_bytes());
        }
    }

    /// `LibVarDeAllocAll`. Retained handles belong to the old
    /// botlib lifetime.
    pub fn clear(&mut self) {
        while self.head != 0 {
            let pointer = self.head;
            let variable = self.record(pointer);
            let allocation = variable.allocation;
            let (next, string_w, name_w) = {
                let bytes = self.memory.bytes(allocation);
                (
                    Self::record_u32(bytes, 20),
                    Self::record_u32(bytes, 4),
                    Self::record_u32(bytes, 0),
                )
            };
            self.head = next;
            if string_w != 0 {
                self.free_string(&VariableRecord { allocation });
            }
            let string_word = string_w;
            let name_word = name_w;
            let variable = &VariableRecord { allocation };
            self.strings.remove(&string_word);
            self.strings.remove(&name_word);
            let allocation = variable.allocation;
            self.memory.free(Some(allocation)).expect("free record");
            self.records.remove(&pointer);
        }
    }
}
