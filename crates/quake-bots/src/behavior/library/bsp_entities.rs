// SPDX-License-Identifier: GPL-2.0-or-later
//! BSP entity observations from Quake III Arena `be_aas_bspq3.c`.
//! Port of `bots/behavior/library/bsp-entities.ts`.

use std::collections::HashMap;
use std::rc::Rc;

use quake_contracts::math::Vec3;

use crate::behavior::library::memory::{
    BlockKind, BotMemory, BotMemoryAllocation, BotMemoryOptions,
};
use crate::legacy_script::lexer::{
    ScriptLexer, LEXER_NO_STRING_CONCATENATION, LEXER_NO_STRING_ESCAPES,
};
use crate::legacy_script::token_memory::ScriptToken;
use crate::navigation::reach_spatial::{decimal_integer, scan_float};

const MAX_ENTITIES: usize = 2048;
const MAX_EPAIRKEY: usize = 128;
const DEFAULT_SCRIPT_TOKEN_LIMIT: usize = 1024;

/// A borrowed epair key: a literal name or a candidate predicate.
pub enum BspKey<'a> {
    Text(&'a str),
    Pred(&'a (dyn Fn(&str) -> bool + 'a)),
}

/// TS `AasBspKey` name for the borrowed epair key.
pub type AasBspKey<'a> = BspKey<'a>;

/// TS `AasBspPrint` callback: severity + text sink.
pub type AasBspPrint = Rc<dyn Fn(i32, &str)>;

impl<'a> BspKey<'a> {
    fn matches(&self, candidate: &str) -> bool {
        match self {
            BspKey::Text(key) => candidate == byte_string(key),
            BspKey::Pred(test) => test(candidate),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BspNumberResult {
    pub found: bool,
    pub value: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BspIntResult {
    pub found: bool,
    pub value: i32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BspVectorResult {
    pub found: bool,
    pub value: Vec3,
}

fn zero_vec() -> Vec3 {
    Vec3 {
        x: 0.0,
        y: 0.0,
        z: 0.0,
    }
}

use crate::behavior::library::memory::{BotMemoryCapture, BotMemoryRestore};
use quake_persistence::save_value::SaveReader;

fn byte_string(text: &str) -> String {
    let value = match text.find('\0') {
        Some(index) => &text[..index],
        None => text,
    };
    for character in value.chars() {
        if character as u32 > 255 {
            panic!("BSP entity strings require byte characters");
        }
    }
    value.to_string()
}

/// One bot-library lifetime's copied BSP entity text and epair observations.
pub struct AasBspEntities {
    print: AasBspPrint,
    memory: BotMemory<'static>,
    entities: Vec<u32>,
    entity_count: usize,
    allocations: HashMap<u32, BotMemoryAllocation>,
    next_allocation: u32,
    entity_text: Option<BotMemoryAllocation>,
    loaded: bool,
}

impl AasBspEntities {
    pub fn new(print: AasBspPrint) -> AasBspEntities {
        AasBspEntities::with_memory(
            print,
            BotMemory::new(BotMemoryOptions {
                host: None,
                debug: None,
            }),
        )
    }

    pub fn with_memory(print: AasBspPrint, memory: BotMemory<'static>) -> AasBspEntities {
        AasBspEntities {
            print,
            memory,
            entities: vec![0; MAX_ENTITIES],
            entity_count: 0,
            allocations: HashMap::new(),
            next_allocation: 1,
            entity_text: None,
            loaded: false,
        }
    }

    pub fn loaded(&self) -> bool {
        self.loaded
    }

    /// Capture this instance's private `BotMemory` alongside its BSP entity table.
    pub fn checkpoint_self(&self) -> Result<(BotMemoryCapture, serde_json::Value), String> {
        let capture = self.memory.checkpoint()?;
        let state = self.checkpoint(&capture);
        Ok((capture, state))
    }

    /// Restore this instance's private `BotMemory` and BSP entity table.
    pub fn restore_self(
        &mut self,
        memory_image: &crate::behavior::library::memory::BotMemoryCheckpoint,
        value: &serde_json::Value,
    ) -> Result<(), String> {
        let restore = self.memory.restore(memory_image)?;
        self.restore(value, &restore)
    }

    pub fn checkpoint(&self, capture: &BotMemoryCapture) -> serde_json::Value {
        let mut allocations = Vec::new();
        for (pointer, allocation) in self.allocations.iter() {
            allocations.push(serde_json::json!({
                "pointer": pointer,
                "allocation": capture.reference(*allocation).expect("bsp allocation ref"),
            }));
        }
        serde_json::json!({
            "count": self.entity_count as i64,
            "loaded": self.loaded,
            "nextAllocation": self.next_allocation as i64,
            "entityText": match self.entity_text {
                None => serde_json::Value::Null,
                Some(allocation) => serde_json::json!(capture.reference(allocation).expect("bsp text ref")),
            },
            "entities": self.entities.iter().map(|pairs| *pairs as i64).collect::<Vec<_>>(),
            "allocations": allocations,
        })
    }

    pub fn restore(
        &mut self,
        value: &serde_json::Value,
        restore: &BotMemoryRestore,
    ) -> Result<(), String> {
        if self.loaded || !self.allocations.is_empty() {
            return Err("Invalid bot BSP entity restoration".to_string());
        }
        let reader = SaveReader::with_path(value, "bot.bsp");
        let count = reader
            .field("count")
            .and_then(|f| f.integer(0))
            .map_err(|e| e.to_string())?;
        let loaded = reader
            .field("loaded")
            .and_then(|f| f.boolean())
            .map_err(|e| e.to_string())?;
        let next_allocation = reader
            .field("nextAllocation")
            .and_then(|f| f.integer(1))
            .map_err(|e| e.to_string())?;
        let entity_text = reader
            .field("entityText")
            .and_then(|f| f.nullable(|entry| entry.integer(0)))
            .map_err(|e| e.to_string())?;
        let entities_field = reader.field("entities").map_err(|e| e.to_string())?;
        let entities = entities_field
            .list(|entry| entry.integer(0))
            .map_err(|e| e.to_string())?;
        let allocations_field = reader.field("allocations").map_err(|e| e.to_string())?;
        let allocations = allocations_field
            .list(|entry| {
                Ok((
                    entry.field("pointer")?.integer(1)?,
                    entry.field("allocation")?.integer(0)?,
                ))
            })
            .map_err(|e| e.to_string())?;
        if count < 0
            || count as usize > MAX_ENTITIES
            || entities.len() != MAX_ENTITIES
            || !(1..=0x1_0000_0000).contains(&next_allocation)
        {
            return Err("Invalid bot BSP entity restoration".to_string());
        }
        for (pointer, allocation_ref) in &allocations {
            if *pointer < 1
                || *pointer >= next_allocation
                || self.allocations.contains_key(&(*pointer as u32))
            {
                return Err("Invalid saved BSP allocation pointer".to_string());
            }
            self.allocations.insert(
                *pointer as u32,
                restore.allocation(*allocation_ref as usize)?,
            );
        }
        for (index, pair) in entities.iter().enumerate() {
            let mut visited = std::collections::HashSet::new();
            let mut cursor = *pair as u32;
            while cursor != 0 {
                if visited.contains(&cursor)
                    || self.memory.bytes(self.allocation(cursor)).len() != 12
                {
                    return Err("Invalid saved BSP epair list".to_string());
                }
                visited.insert(cursor);
                for offset in [0usize, 4] {
                    let string = self.allocation(self.pointer(cursor, offset));
                    if !self.memory.bytes(string).contains(&0) {
                        return Err("Invalid saved BSP epair string is unterminated".to_string());
                    }
                }
                cursor = self.pointer(cursor, 8);
            }
            self.entities[index] = *pair as u32;
        }
        self.entity_text = match entity_text {
            None => None,
            Some(reference) => Some(restore.allocation(reference as usize)?),
        };
        self.entity_count = count as usize;
        self.next_allocation = next_allocation as u32;
        self.loaded = loaded;
        Ok(())
    }

    fn emit(&self, severity: i32, text: &str) {
        (self.print)(severity, text);
    }

    pub fn load(&mut self, entity_text: &str) -> i32 {
        self.dump();
        let text = byte_string(entity_text);
        let source = self
            .memory
            .allocate(text.len() + 1, BlockKind::Hunk, true, None)
            .expect("BSP entity text");
        self.write_string(source, &text);
        self.entity_text = Some(source);
        let mut lexer = ScriptLexer::new_text(
            &format!("{}\0", self.read_string(source)),
            "entdata",
            LEXER_NO_STRING_CONCATENATION | LEXER_NO_STRING_ESCAPES,
            DEFAULT_SCRIPT_TOKEN_LIMIT,
        )
        .expect("BSP lexer");
        self.parse(&mut lexer);
        lexer.dispose();
        self.loaded = true;
        0
    }

    pub fn dump(&mut self) {
        self.free_entities();
        if let Some(text) = self.entity_text.take() {
            self.memory.free(Some(text)).expect("BSP entity text");
        }
        self.loaded = false;
        self.entities.iter_mut().for_each(|pairs| *pairs = 0);
    }

    pub fn next_entity(&self, after: i32) -> i32 {
        if after == i32::MAX {
            panic!("AAS_NextBSPEntity would overflow signed int");
        }
        let next = after + 1;
        if next < 1 || next as usize >= self.entity_count {
            0
        } else {
            next
        }
    }

    pub fn value(&self, entity: i32, key: &BspKey<'_>, output: &mut [u8]) -> bool {
        if output.is_empty() {
            panic!("AAS_ValueForBSPEpairKey requires its first output byte");
        }
        output[0] = 0;
        if entity <= 0 || entity as usize >= self.entity_count {
            self.emit(1, "bsp entity out of range\n");
            return false;
        }
        let record = self.entities.get(entity as usize).copied().unwrap_or(0);
        let mut pair = record;
        while pair != 0 {
            let key_pointer = self.pointer(pair, 0);
            if key_pointer == 0 {
                panic!("BSP epair lookup would consume an uninitialized source key");
            }
            let candidate = self.read_string(self.allocation(key_pointer));
            if !key.matches(&candidate) {
                pair = self.pointer(pair, 8);
                continue;
            }
            let value_pointer = self.pointer(pair, 4);
            if value_pointer == 0 {
                panic!("BSP epair lookup would consume an uninitialized source value");
            }
            output.fill(0);
            let value = self.read_string(self.allocation(value_pointer));
            for (index, byte) in value.as_bytes().iter().take(output.len() - 1).enumerate() {
                output[index] = *byte;
            }
            return true;
        }
        false
    }

    pub fn vector(&self, entity: i32, key: &BspKey<'_>) -> BspVectorResult {
        let Some(text) = self.numeric_text(entity, key) else {
            return BspVectorResult {
                found: false,
                value: zero_vec(),
            };
        };
        let mut result = [0.0f32; 3];
        let mut cursor = 0;
        for slot in &mut result {
            let Some(scanned) = scan_float(&text, cursor) else {
                break;
            };
            *slot = scanned.value as f32;
            cursor = scanned.end;
        }
        BspVectorResult {
            found: true,
            value: Vec3 {
                x: result[0],
                y: result[1],
                z: result[2],
            },
        }
    }

    pub fn float(&self, entity: i32, key: &BspKey<'_>) -> BspNumberResult {
        match self.numeric_text(entity, key) {
            Some(text) => BspNumberResult {
                found: true,
                value: quake_core::numeric::native_atof(&text) as f32 as f64,
            },
            None => BspNumberResult {
                found: false,
                value: 0.0,
            },
        }
    }

    pub fn int(&self, entity: i32, key: &BspKey<'_>) -> BspIntResult {
        match self.numeric_text(entity, key) {
            Some(text) => BspIntResult {
                found: true,
                value: decimal_integer(&text),
            },
            None => BspIntResult {
                found: false,
                value: 0,
            },
        }
    }

    fn numeric_text(&self, entity: i32, key: &BspKey<'_>) -> Option<String> {
        let mut buffer = vec![0u8; MAX_EPAIRKEY];
        if !self.value(entity, key, &mut buffer) {
            return None;
        }
        Some(
            buffer
                .iter()
                .take_while(|&&byte| byte != 0)
                .map(|&byte| byte as char)
                .collect(),
        )
    }

    fn allocate(&mut self, size: usize, clear: bool) -> u32 {
        if self.next_allocation == 0 {
            panic!("BSP allocation IDs exceed release32 pointer cells");
        }
        let allocation = self
            .memory
            .allocate(size, BlockKind::Hunk, clear, None)
            .expect("BSP allocation");
        let pointer = self.next_allocation;
        self.next_allocation = self.next_allocation.wrapping_add(1);
        self.allocations.insert(pointer, allocation);
        pointer
    }

    fn allocation(&self, pointer: u32) -> BotMemoryAllocation {
        match self.allocations.get(&pointer) {
            Some(allocation) => *allocation,
            None => panic!("BSP epair pointer does not identify an owned allocation"),
        }
    }

    fn pointer(&self, pair: u32, offset: usize) -> u32 {
        let bytes = self.memory.bytes(self.allocation(pair));
        u32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap())
    }

    fn set_pointer(&mut self, pair: u32, offset: usize, pointer: u32) {
        let allocation = self.allocation(pair);
        self.memory.bytes_mut(allocation)[offset..offset + 4]
            .copy_from_slice(&pointer.to_le_bytes());
    }

    fn read_string(&self, allocation: BotMemoryAllocation) -> String {
        let mut text = String::new();
        for &byte in self.memory.bytes(allocation) {
            if byte == 0 {
                return text;
            }
            text.push(byte as char);
        }
        panic!("BSP string has no terminator within its allocation");
    }

    fn write_string(&mut self, allocation: BotMemoryAllocation, text: &str) {
        let bytes = self.memory.bytes_mut(allocation);
        for (index, byte) in text.as_bytes().iter().enumerate() {
            bytes[index] = *byte;
        }
        bytes[text.len()] = 0;
    }

    fn free_entities(&mut self) {
        for index in 1..self.entity_count {
            let mut pair = self.entities[index];
            while pair != 0 {
                let next = self.pointer(pair, 8);
                let key = self.pointer(pair, 0);
                if key != 0 {
                    let allocation = self.allocation(key);
                    self.memory.free(Some(allocation)).expect("epair key");
                }
                let value = self.pointer(pair, 4);
                if value != 0 {
                    let allocation = self.allocation(value);
                    self.memory.free(Some(allocation)).expect("epair value");
                }
                let allocation = self.allocation(pair);
                self.memory.free(Some(allocation)).expect("epair");
                pair = next;
            }
        }
        self.entity_count = 0;
    }

    fn read(&self, lexer: &mut ScriptLexer<'_>) -> Option<ScriptToken> {
        match lexer.next() {
            Ok(Some(record)) => Some(record.token),
            Ok(None) => None,
            Err(failure) => {
                for issue in &failure.diagnostics {
                    self.emit(
                        if issue.severity == "error" { 3 } else { 2 },
                        &format!(
                            "file {}, line {}: {}\n",
                            issue.path, issue.line, issue.message
                        ),
                    );
                }
                None
            }
        }
    }

    fn error(&self, lexer: &ScriptLexer<'_>, message: &str) {
        let (path, line, _) = lexer.location();
        self.emit(3, &format!("file {path}, line {line}: {message}\n"));
    }

    fn parse(&mut self, lexer: &mut ScriptLexer<'_>) {
        self.entity_count = 1;
        loop {
            let Some(opening) = self.read(lexer) else {
                return;
            };
            if token_text(&opening) != "{" {
                self.error(lexer, &format!("invalid {}\n", token_text(&opening)));
                self.free_entities();
                return;
            }
            if self.entity_count >= MAX_ENTITIES {
                self.emit(1, "too many entities in BSP file\n");
                return;
            }
            self.entities[self.entity_count] = 0;
            self.entity_count += 1;
            let index = self.entity_count - 1;
            loop {
                let Some(key) = self.read(lexer) else {
                    self.error(lexer, "missing }\n");
                    self.free_entities();
                    return;
                };
                if token_text(&key) == "}" {
                    break;
                }
                let pair = self.allocate(12, true);
                let previous = self.entities[index];
                self.set_pointer(pair, 8, previous);
                self.entities[index] = pair;
                let token::TokenKind::String { value } = token_kind(&key) else {
                    self.error(lexer, &format!("invalid {}\n", token_text(&key)));
                    self.free_entities();
                    return;
                };
                let key_pointer = self.allocate(value.len() + 1, false);
                self.set_pointer(pair, 0, key_pointer);
                let allocation = self.allocation(key_pointer);
                self.write_string(allocation, &value);
                let Some(value) = self.read(lexer) else {
                    self.error(lexer, "couldn't read expected token");
                    self.free_entities();
                    return;
                };
                let token::TokenKind::String { value: value_text } = token_kind(&value) else {
                    self.error(
                        lexer,
                        &format!("expected a string, found {}", token_text(&value)),
                    );
                    self.free_entities();
                    return;
                };
                let value_pointer = self.allocate(value_text.len() + 1, false);
                self.set_pointer(pair, 4, value_pointer);
                let allocation = self.allocation(value_pointer);
                self.write_string(allocation, &value_text);
            }
        }
    }
}

mod token {
    use crate::legacy_script::token_memory::ScriptToken;

    pub enum TokenKind {
        String { value: String },
        Other,
    }

    pub fn token_text(token: &ScriptToken) -> String {
        match token {
            ScriptToken::Primitive { text, .. } => text.clone(),
            ScriptToken::String { text, .. } => text.clone(),
            ScriptToken::Literal { text, .. } => text.clone(),
            ScriptToken::Number { text, .. } => text.clone(),
            ScriptToken::Name { text, .. } => text.clone(),
            ScriptToken::Punctuation { text, .. } => text.clone(),
        }
    }

    pub fn token_kind(token: &ScriptToken) -> TokenKind {
        match token {
            ScriptToken::String { value, .. } => TokenKind::String {
                value: value.clone(),
            },
            _ => TokenKind::Other,
        }
    }
}

use token::{token_kind, token_text};
