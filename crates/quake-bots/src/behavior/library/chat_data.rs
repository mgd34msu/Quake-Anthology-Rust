// SPDX-License-Identifier: GPL-2.0-or-later
//! Chat configuration readers translated from id Software's
//! `botlib/be_ai_chat.c`.
//! Port of `bots/behavior/library/chat-data.ts`.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use crate::behavior::library::memory::{
    BlockKind, BotMemory, BotMemoryAllocation, BotMemoryCapture, BotMemoryOptions, BotMemoryRestore,
};
use crate::legacy_script::lexer::ScriptDiagnostic;
use crate::legacy_script::preprocessor::{IncludeResolver, ScriptSourceReader};
use crate::legacy_script::token_memory::{ScriptToken, ScriptTokenRecord};
use quake_persistence::save_value::SaveReader;

pub const CHAT_ESCAPE: char = '\x01';
pub const CHAT_MESSAGE_SIZE: usize = 256;

/// A borrowed chat text source: a literal or a capped reader.
pub enum ChatTextSource<'a> {
    Text(&'a str),
    Read(&'a dyn Fn(usize) -> String),
}

/// Q_stricmp and strcmp stop reading at the first different source byte.
pub fn chat_text_equals(
    expected: &str,
    input: Option<&ChatTextSource<'_>>,
    case_sensitive: bool,
) -> bool {
    let Some(input) = input else {
        return false;
    };
    let expected_bytes = expected.as_bytes();
    for index in 0..=expected.len() {
        let text = match input {
            ChatTextSource::Text(text) => (*text).to_string(),
            ChatTextSource::Read(read) => read(index + 1),
        };
        let mut first = if index < expected_bytes.len() {
            expected_bytes[index] as i32
        } else {
            0
        };
        let mut second = if index < text.len() {
            text.as_bytes()[index] as i32
        } else {
            0
        };
        if first > 255 || second > 255 {
            panic!("bot chat strings must contain byte-valued code units");
        }
        if !case_sensitive {
            if (97..=122).contains(&first) {
                first -= 32;
            }
            if (97..=122).contains(&second) {
                second -= 32;
            }
        }
        if first != second {
            return false;
        }
        if first == 0 {
            return true;
        }
    }
    false
}

#[derive(Clone, Debug, PartialEq)]
pub struct ChatMessage {
    pub text: String,
    pub time: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ChatType {
    pub name: String,
    pub messages: Vec<ChatMessage>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct InitialChat {
    pub types: Vec<ChatType>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct RandomChatList {
    pub name: String,
    pub messages: Vec<String>,
}

impl RandomChatList {
    pub fn num_messages(&self) -> usize {
        self.messages.len()
    }

    pub fn message(&self, index: usize) -> Option<String> {
        self.messages.get(index).cloned()
    }
}

/// Stored random chat list; same snapshot shape as [`RandomChatList`].
pub type StoredRandomChatList = RandomChatList;

#[derive(Clone, Debug, PartialEq)]
pub struct Synonym {
    pub text: String,
    pub weight: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SynonymGroup {
    pub context: u32,
    pub entries: Vec<Synonym>,
    pub total_weight: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub enum MatchPiece {
    Variable { index: i32 },
    String { alternatives: Vec<String> },
}

#[derive(Clone, Debug, PartialEq)]
pub struct MatchTemplate {
    pub context: u32,
    pub type_: i32,
    pub subtype: i32,
    pub pieces: Vec<MatchPiece>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ReplyTest {
    Name,
    Gender { gender: i32 },
    BotNames { names: String },
    Text { text: String },
    Match { pieces: Vec<MatchPiece> },
}

#[derive(Clone, Debug, PartialEq)]
pub struct ReplyKey {
    pub mode: String,
    pub test: ReplyTest,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ReplyChat {
    pub keys: Vec<ReplyKey>,
    pub priority: f32,
    pub messages: Vec<ChatMessage>,
}

fn string_value(value: &str) -> String {
    match value.find('\0') {
        Some(index) => value[..index].to_string(),
        None => value.to_string(),
    }
}

fn contains_chat_text(text: &str, part: &str) -> bool {
    let upper = |value: &str| -> String {
        value
            .chars()
            .map(|character: char| {
                if character.is_ascii_lowercase() {
                    char::from_u32(character as u32 - 32).expect("uppercase")
                } else {
                    character
                }
            })
            .collect::<String>()
    };
    upper(text).contains(&upper(part))
}

fn f(value: f64) -> f64 {
    value as f32 as f64
}

// ---------------------------------------------------------------------------
// Initial chat: packed records over one allocation
// ---------------------------------------------------------------------------

/// BotLoadInitialChat packs Release32 records without alignment padding.
/// Internal pointer words are byte offsets plus one; zero remains NULL.
#[derive(Clone)]
pub struct ChatInitial {
    memory: Rc<RefCell<BotMemory<'static>>>,
    allocation: BotMemoryAllocation,
    pointer: u32,
}

impl ChatInitial {
    pub fn new(
        memory: Rc<RefCell<BotMemory<'static>>>,
        allocation: BotMemoryAllocation,
    ) -> ChatInitial {
        ChatInitial {
            memory,
            allocation,
            pointer: 1,
        }
    }

    pub fn checkpoint(&self, capture: &BotMemoryCapture) -> serde_json::Value {
        serde_json::json!({
            "allocation": capture.reference(self.allocation).expect("initial chat ref"),
            "pointer": self.pointer,
            "types": self.type_pointers(),
            "messages": self.message_pointers(),
        })
    }

    pub fn restore(
        value: &serde_json::Value,
        memory: Rc<RefCell<BotMemory<'static>>>,
        restore: &BotMemoryRestore,
    ) -> Result<ChatInitial, String> {
        let reader = SaveReader::with_path(value, "bot.chat.initial");
        let allocation_ref = reader
            .field("allocation")
            .and_then(|f| f.integer(0))
            .map_err(|e| e.to_string())?;
        let pointer = reader
            .field("pointer")
            .and_then(|f| f.integer(1))
            .map_err(|e| e.to_string())?;
        let types_field = reader.field("types").map_err(|e| e.to_string())?;
        let types = types_field
            .list(|entry| entry.integer(1))
            .map_err(|e| e.to_string())?;
        let messages_field = reader.field("messages").map_err(|e| e.to_string())?;
        let messages = messages_field
            .list(|entry| entry.integer(1))
            .map_err(|e| e.to_string())?;
        let allocation = restore.allocation(allocation_ref as usize)?;
        let chat = ChatInitial {
            memory,
            allocation,
            pointer: pointer as u32,
        };
        let mut seen_types = std::collections::HashSet::new();
        for pointer in &types {
            if *pointer < 1 || !seen_types.insert(*pointer as u32) {
                return Err("Invalid saved initial chat type pointer".to_string());
            }
            chat.view((*pointer as usize) - 1, 44);
        }
        let mut seen_messages = std::collections::HashSet::new();
        for pointer in &messages {
            if *pointer < 1 || !seen_messages.insert(*pointer as u32) {
                return Err("Invalid saved initial chat message pointer".to_string());
            }
            chat.view((*pointer as usize) - 1, 12);
        }
        let mut types_seen = std::collections::HashSet::new();
        let mut current = chat.first_type();
        while let Some(type_) = current {
            if !types_seen.insert(type_.pointer()) {
                return Err("Saved initial chat type list cycles".to_string());
            }
            let mut messages_seen = std::collections::HashSet::new();
            let mut message = type_.first_message();
            let mut count = 0;
            while let Some(item) = message {
                if !messages_seen.insert(item.pointer()) {
                    return Err("Saved initial chat message list cycles".to_string());
                }
                let _ = item.text();
                count += 1;
                message = item.next();
            }
            if count as usize != type_.num_messages() as usize {
                return Err("Saved initial chat message count mismatch".to_string());
            }
            current = type_.next();
        }
        Ok(chat)
    }

    fn view(&self, offset: usize, size: usize) {
        let memory = self.memory.borrow();
        if offset + size > memory.bytes(self.allocation).len() {
            panic!("initial chat record exceeds its allocation");
        }
    }

    fn text(&self, offset: usize) -> String {
        let memory = self.memory.borrow();
        let bytes = memory.bytes(self.allocation);
        if offset >= bytes.len() {
            panic!("initial chat string pointer is outside its allocation");
        }
        let mut text = String::new();
        for &byte in &bytes[offset..] {
            if byte == 0 {
                return text;
            }
            text.push(byte as char);
        }
        panic!("initial chat string has no terminator before allocation end");
    }

    fn copy_text(&self, offset: usize, text: &str, size: usize) {
        let mut memory = self.memory.borrow_mut();
        let bytes = memory.bytes_mut(self.allocation);
        let copied = text.len().min(size);
        for (index, &byte) in text.as_bytes()[..copied].iter().enumerate() {
            bytes[offset + index] = byte;
        }
        for index in copied..size {
            bytes[offset + index] = 0;
        }
    }

    fn type_pointers(&self) -> Vec<u32> {
        let mut pointers = Vec::new();
        let mut current = self.first_type();
        while let Some(type_) = current {
            pointers.push(type_.pointer());
            current = type_.next();
        }
        pointers
    }

    fn message_pointers(&self) -> Vec<u32> {
        let mut pointers = Vec::new();
        let mut current = self.first_type();
        while let Some(type_) = current {
            let mut message = type_.first_message();
            while let Some(item) = message {
                pointers.push(item.pointer());
                message = item.next();
            }
            current = type_.next();
        }
        pointers
    }

    pub fn allocation(&self) -> BotMemoryAllocation {
        self.allocation
    }

    pub fn pointer(&self) -> u32 {
        self.pointer
    }

    pub fn with_pointer(
        memory: Rc<RefCell<BotMemory<'static>>>,
        allocation: BotMemoryAllocation,
        pointer: u32,
    ) -> ChatInitial {
        ChatInitial {
            memory,
            allocation,
            pointer,
        }
    }

    pub fn first_type(&self) -> Option<ChatInitialType> {
        let pointer = self.read_u32(0);
        self.type_at(pointer)
    }

    pub fn type_at(&self, pointer: u32) -> Option<ChatInitialType> {
        if pointer == 0 {
            return None;
        }
        Some(ChatInitialType {
            owner: self.clone(),
            offset: (pointer - 1) as usize,
        })
    }

    pub fn message_at(&self, pointer: u32) -> Option<ChatInitialMessage> {
        if pointer == 0 {
            return None;
        }
        Some(ChatInitialMessage {
            owner: self.clone(),
            offset: (pointer - 1) as usize,
        })
    }

    fn read_u32(&self, offset: usize) -> u32 {
        let memory = self.memory.borrow();
        u32::from_le_bytes(
            memory.bytes(self.allocation)[offset..offset + 4]
                .try_into()
                .unwrap(),
        )
    }

    fn write_u32(&self, offset: usize, value: u32) {
        self.memory.borrow_mut().bytes_mut(self.allocation)[offset..offset + 4]
            .copy_from_slice(&value.to_le_bytes());
    }

    pub fn add_type(&self, offset: usize, name: &str) -> ChatInitialType {
        let type_ = ChatInitialType {
            owner: self.clone(),
            offset,
        };
        self.copy_text(offset, name, 32);
        type_.set_first_message(None);
        let previous = self.first_type();
        type_.set_next(previous);
        self.write_u32(0, type_.pointer());
        type_
    }

    pub fn add_message(&self, type_: &ChatInitialType, offset: usize) -> ChatInitialMessage {
        let message = ChatInitialMessage {
            owner: self.clone(),
            offset,
        };
        message.set_time(-40.0);
        message.set_next(type_.first_message());
        type_.set_first_message(Some(message.clone()));
        self.write_u32(offset, (offset + 12 + 1) as u32);
        message
    }

    pub fn write_message(&self, type_: &ChatInitialType, offset: usize, text: &str) {
        self.copy_text(offset, text, text.len() + 1);
        type_.set_num_messages(type_.num_messages() + 1);
    }

    pub fn all_messages(&self) -> Vec<ChatMessage> {
        let mut messages = Vec::new();
        let mut current = self.first_type();
        while let Some(type_) = current {
            let mut message = type_.first_message();
            while let Some(item) = message {
                messages.push(ChatMessage {
                    text: item.text(),
                    time: item.time(),
                });
                message = item.next();
            }
            current = type_.next();
        }
        messages
    }

    pub fn snapshot(&self) -> InitialChat {
        let mut types = Vec::new();
        let mut current = self.first_type();
        while let Some(type_) = current {
            let mut messages = Vec::new();
            let mut message = type_.first_message();
            while let Some(item) = message {
                messages.push(ChatMessage {
                    text: item.text(),
                    time: item.time(),
                });
                message = item.next();
            }
            types.push(ChatType {
                name: type_.name(),
                messages,
            });
            current = type_.next();
        }
        InitialChat { types }
    }
}

#[derive(Clone)]
pub struct ChatInitialType {
    owner: ChatInitial,
    offset: usize,
}

impl ChatInitialType {
    pub fn pointer(&self) -> u32 {
        (self.offset + 1) as u32
    }

    pub fn name(&self) -> String {
        self.owner.text(self.offset)
    }

    pub fn num_messages(&self) -> i32 {
        self.owner.read_i32(self.offset + 32)
    }

    pub fn set_num_messages(&self, value: i32) {
        self.owner.write_i32(self.offset + 32, value);
    }

    pub fn first_message(&self) -> Option<ChatInitialMessage> {
        self.owner.message_at(self.owner.read_u32(self.offset + 36))
    }

    pub fn set_first_message(&self, value: Option<ChatInitialMessage>) {
        self.owner.write_u32(
            self.offset + 36,
            value.map(|item| item.pointer()).unwrap_or(0),
        );
    }

    pub fn next(&self) -> Option<ChatInitialType> {
        self.owner.type_at(self.owner.read_u32(self.offset + 40))
    }

    pub fn set_next(&self, value: Option<ChatInitialType>) {
        self.owner.write_u32(
            self.offset + 40,
            value.map(|item| item.pointer()).unwrap_or(0),
        );
    }

    pub fn messages(&self) -> Vec<ChatInitialMessage> {
        let mut messages = Vec::new();
        let mut message = self.first_message();
        while let Some(item) = message {
            messages.push(item.clone());
            message = item.next();
        }
        messages
    }
}

impl ChatInitial {
    fn read_i32(&self, offset: usize) -> i32 {
        let memory = self.memory.borrow();
        i32::from_le_bytes(
            memory.bytes(self.allocation)[offset..offset + 4]
                .try_into()
                .unwrap(),
        )
    }

    fn write_i32(&self, offset: usize, value: i32) {
        self.memory.borrow_mut().bytes_mut(self.allocation)[offset..offset + 4]
            .copy_from_slice(&value.to_le_bytes());
    }
}

#[derive(Clone)]
pub struct ChatInitialMessage {
    owner: ChatInitial,
    offset: usize,
}

impl ChatInitialMessage {
    pub fn pointer(&self) -> u32 {
        (self.offset + 1) as u32
    }

    pub fn text(&self) -> String {
        let target = self.owner.read_u32(self.offset) as usize;
        self.owner.text(target - 1)
    }

    pub fn time(&self) -> f32 {
        let memory = self.owner.memory.borrow();
        f32::from_le_bytes(
            memory.bytes(self.owner.allocation)[self.offset + 4..self.offset + 8]
                .try_into()
                .unwrap(),
        )
    }

    pub fn set_time(&self, value: f32) {
        self.owner
            .memory
            .borrow_mut()
            .bytes_mut(self.owner.allocation)[self.offset + 4..self.offset + 8]
            .copy_from_slice(&value.to_le_bytes());
    }

    pub fn next(&self) -> Option<ChatInitialMessage> {
        self.owner.message_at(self.owner.read_u32(self.offset + 8))
    }

    pub fn set_next(&self, value: Option<ChatInitialMessage>) {
        self.owner.write_u32(
            self.offset + 8,
            value.map(|item| item.pointer()).unwrap_or(0),
        );
    }
}

// ---------------------------------------------------------------------------
// Chat graph: release32 pointer words over typed blocks
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum GraphKind {
    Text,
    MatchText,
    Piece,
    Template,
    Key,
    Message,
    Reply,
}

#[derive(Clone, Copy)]
struct StoredCell {
    kind: GraphKind,
    allocation: BotMemoryAllocation,
    offset: usize,
}

/// Release32 pointer words identify typed views; every reached field is
/// read from its block.
#[derive(Clone)]
pub struct ChatGraphMemory {
    memory: Rc<RefCell<BotMemory<'static>>>,
    pointers: Rc<RefCell<HashMap<u32, StoredCell>>>,
}

impl ChatGraphMemory {
    pub fn with_shared(memory: Rc<RefCell<BotMemory<'static>>>) -> ChatGraphMemory {
        ChatGraphMemory {
            memory,
            pointers: Rc::new(RefCell::new(HashMap::new())),
        }
    }

    pub fn new(memory: Option<BotMemory<'static>>) -> ChatGraphMemory {
        ChatGraphMemory {
            memory: Rc::new(RefCell::new(memory.unwrap_or_else(|| {
                BotMemory::new(BotMemoryOptions {
                    host: None,
                    debug: None,
                })
            }))),
            pointers: Rc::new(RefCell::new(HashMap::new())),
        }
    }

    pub fn checkpoint(&self, capture: &BotMemoryCapture) -> serde_json::Value {
        let mut entries = Vec::new();
        for (pointer, cell) in self.pointers.borrow().iter() {
            entries.push(serde_json::json!({
                "pointer": pointer,
                "allocation": capture.reference(cell.allocation).expect("chat graph ref"),
                "kind": match cell.kind {
                    GraphKind::Text => "string",
                    GraphKind::MatchText => "match-string",
                    GraphKind::Piece => "piece",
                    GraphKind::Template => "template",
                    GraphKind::Key => "key",
                    GraphKind::Message => "message",
                    GraphKind::Reply => "reply",
                },
                "offset": if cell.kind == GraphKind::Text { cell.offset as i64 } else { 0 },
            }));
        }
        serde_json::Value::Array(entries)
    }

    pub fn restore(
        value: &serde_json::Value,
        memory: Option<BotMemory<'static>>,
        restore: &BotMemoryRestore,
    ) -> Result<ChatGraphMemory, String> {
        let memory = Rc::new(RefCell::new(memory.unwrap_or_else(|| {
            BotMemory::new(BotMemoryOptions {
                host: None,
                debug: None,
            })
        })));
        Self::restore_shared(value, memory, restore)
    }

    pub fn restore_shared(
        value: &serde_json::Value,
        memory: Rc<RefCell<BotMemory<'static>>>,
        restore: &BotMemoryRestore,
    ) -> Result<ChatGraphMemory, String> {
        let image = SaveReader::with_path(value, "bot.chat.graph")
            .list(|entry| {
                Ok((
                    entry.field("pointer")?.integer(1)?,
                    entry.field("allocation")?.integer(0)?,
                    entry.field("kind")?.choice(&[
                        "string",
                        "match-string",
                        "piece",
                        "template",
                        "key",
                        "message",
                        "reply",
                    ])?,
                    entry.field("offset")?.integer(0)?,
                ))
            })
            .map_err(|e| e.to_string())?;
        let graph = ChatGraphMemory::with_shared(Rc::clone(&memory));
        for (pointer, allocation_ref, kind, offset) in &image {
            if *pointer < 1 || graph.pointers.borrow().contains_key(&(*pointer as u32)) {
                return Err("Invalid saved chat graph pointer".to_string());
            }
            let allocation = restore.allocation(*allocation_ref as usize)?;
            if kind == "string" {
                if *offset < 0 || *offset as usize >= graph.memory.borrow().bytes(allocation).len()
                {
                    return Err("Invalid saved chat string offset".to_string());
                }
                let cell = StoredCell {
                    kind: GraphKind::Text,
                    allocation,
                    offset: *offset as usize,
                };
                graph.pointers.borrow_mut().insert(*pointer as u32, cell);
                let _ = graph.string_text(*pointer as u32);
            } else {
                let kind = match kind.as_str() {
                    "match-string" => GraphKind::MatchText,
                    "piece" => GraphKind::Piece,
                    "template" => GraphKind::Template,
                    "key" => GraphKind::Key,
                    "message" => GraphKind::Message,
                    _ => GraphKind::Reply,
                };
                graph.pointers.borrow_mut().insert(
                    *pointer as u32,
                    StoredCell {
                        kind,
                        allocation,
                        offset: 0,
                    },
                );
            }
        }
        let roots: Vec<u32> = graph.pointers.borrow().keys().copied().collect();
        for pointer in roots {
            graph.visit(pointer)?;
        }
        Ok(graph)
    }

    fn visit(&self, pointer: u32) -> Result<(), String> {
        // Cycle check over the reachable graph, mirroring the source
        // DFS with pending/visited sets.
        fn scan(
            graph: &ChatGraphMemory,
            pointer: u32,
            visited: &mut std::collections::HashSet<u32>,
            pending: &mut std::collections::HashSet<u32>,
        ) -> Result<(), String> {
            if visited.contains(&pointer) {
                return Ok(());
            }
            if pending.contains(&pointer) {
                return Err("Saved chat graph contains a cycle".to_string());
            }
            pending.insert(pointer);
            let cell = graph.stored(pointer);
            match cell.kind {
                GraphKind::MatchText => {
                    let string = graph.read_pointer(cell.allocation, 0);
                    let next = graph.read_pointer(cell.allocation, 4);
                    if string != 0 {
                        scan(graph, string, visited, pending)?;
                    }
                    if next != 0 {
                        scan(graph, next, visited, pending)?;
                    }
                }
                GraphKind::Message => {
                    let string = graph.read_pointer(cell.allocation, 0);
                    let next = graph.read_pointer(cell.allocation, 8);
                    if string != 0 {
                        scan(graph, string, visited, pending)?;
                    }
                    if next != 0 {
                        scan(graph, next, visited, pending)?;
                    }
                }
                GraphKind::Piece => {
                    let first = graph.read_pointer(cell.allocation, 4);
                    let next = graph.read_pointer(cell.allocation, 12);
                    if first != 0 {
                        scan(graph, first, visited, pending)?;
                    }
                    if next != 0 {
                        scan(graph, next, visited, pending)?;
                    }
                }
                GraphKind::Template => {
                    let first = graph.read_pointer(cell.allocation, 12);
                    let next = graph.read_pointer(cell.allocation, 16);
                    if first != 0 {
                        scan(graph, first, visited, pending)?;
                    }
                    if next != 0 {
                        scan(graph, next, visited, pending)?;
                    }
                }
                GraphKind::Key => {
                    let string = graph.read_pointer(cell.allocation, 4);
                    let matched = graph.read_pointer(cell.allocation, 8);
                    let next = graph.read_pointer(cell.allocation, 12);
                    for target in [string, matched, next] {
                        if target != 0 {
                            scan(graph, target, visited, pending)?;
                        }
                    }
                }
                GraphKind::Reply => {
                    let keys = graph.read_pointer(cell.allocation, 0);
                    let first = graph.read_pointer(cell.allocation, 12);
                    let next = graph.read_pointer(cell.allocation, 16);
                    for target in [keys, first, next] {
                        if target != 0 {
                            scan(graph, target, visited, pending)?;
                        }
                    }
                }
                GraphKind::Text => {}
            }
            pending.remove(&pointer);
            visited.insert(pointer);
            Ok(())
        }
        let mut visited = std::collections::HashSet::new();
        let mut pending = std::collections::HashSet::new();
        scan(self, pointer, &mut visited, &mut pending)
    }

    fn stored(&self, pointer: u32) -> StoredCell {
        match self.pointers.borrow().get(&pointer) {
            Some(cell) => *cell,
            None => panic!("chat pointer is outside its allocated graph"),
        }
    }

    fn resolve(&self, pointer: u32, kind: GraphKind, label: &str) -> Option<StoredCell> {
        if pointer == 0 {
            return None;
        }
        let cell = self.stored(pointer);
        if cell.kind != kind {
            panic!("chat pointer does not identify a {label}");
        }
        Some(cell)
    }

    fn read_pointer(&self, allocation: BotMemoryAllocation, offset: usize) -> u32 {
        let memory = self.memory.borrow();
        u32::from_le_bytes(
            memory.bytes(allocation)[offset..offset + 4]
                .try_into()
                .unwrap(),
        )
    }

    fn write_pointer(&self, allocation: BotMemoryAllocation, offset: usize, value: u32) {
        self.memory.borrow_mut().bytes_mut(allocation)[offset..offset + 4]
            .copy_from_slice(&value.to_le_bytes());
    }

    fn read_i32(&self, allocation: BotMemoryAllocation, offset: usize) -> i32 {
        let memory = self.memory.borrow();
        i32::from_le_bytes(
            memory.bytes(allocation)[offset..offset + 4]
                .try_into()
                .unwrap(),
        )
    }

    fn write_i32(&self, allocation: BotMemoryAllocation, offset: usize, value: i32) {
        self.memory.borrow_mut().bytes_mut(allocation)[offset..offset + 4]
            .copy_from_slice(&value.to_le_bytes());
    }

    fn read_f32(&self, allocation: BotMemoryAllocation, offset: usize) -> f32 {
        let memory = self.memory.borrow();
        f32::from_le_bytes(
            memory.bytes(allocation)[offset..offset + 4]
                .try_into()
                .unwrap(),
        )
    }

    fn write_f32(&self, allocation: BotMemoryAllocation, offset: usize, value: f32) {
        self.memory.borrow_mut().bytes_mut(allocation)[offset..offset + 4]
            .copy_from_slice(&value.to_le_bytes());
    }

    fn string_text(&self, pointer: u32) -> String {
        let cell = self.stored(pointer);
        let memory = self.memory.borrow();
        let bytes = memory.bytes(cell.allocation);
        let mut text = String::new();
        for &byte in &bytes[cell.offset..] {
            if byte == 0 {
                return text;
            }
            text.push(byte as char);
        }
        panic!("chat string has no terminator before allocation end");
    }

    fn register(&self, kind: GraphKind, allocation: BotMemoryAllocation, offset: usize) -> u32 {
        let pointer = (self.pointers.borrow().len() + 1) as u32;
        self.pointers.borrow_mut().insert(
            pointer,
            StoredCell {
                kind,
                allocation,
                offset,
            },
        );
        pointer
    }

    fn allocate(&self, size: usize, kind: GraphKind) -> u32 {
        let allocation = self
            .memory
            .borrow_mut()
            .allocate(size, BlockKind::Hunk, true, None)
            .expect("chat graph block");
        self.register(kind, allocation, 0)
    }

    fn write_string_into(&self, allocation: BotMemoryAllocation, offset: usize, text: &str) -> u32 {
        {
            let mut memory = self.memory.borrow_mut();
            let bytes = memory.bytes_mut(allocation);
            for (index, &byte) in text.as_bytes().iter().enumerate() {
                bytes[offset + index] = byte;
            }
            bytes[offset + text.len()] = 0;
        }
        self.register(GraphKind::Text, allocation, offset)
    }

    pub fn new_string(&self, text: &str) -> ChatGraphString {
        let allocation = self
            .memory
            .borrow_mut()
            .allocate(text.len() + 1, BlockKind::Hunk, true, None)
            .expect("chat string");
        let pointer = self.write_string_into(allocation, 0, text);
        ChatGraphString {
            owner: self.clone(),
            allocation,
            pointer,
            offset: 0,
        }
    }

    pub fn new_match_string(&self, text: &str) -> ChatMatchString {
        let pointer = self.allocate(8 + text.len() + 1, GraphKind::MatchText);
        let cell = self.stored(pointer);
        let string = self.write_string_into(cell.allocation, 8, text);
        self.write_pointer(cell.allocation, 0, string);
        ChatMatchString {
            owner: self.clone(),
            allocation: cell.allocation,
            pointer,
        }
    }

    pub fn new_piece(&self) -> ChatMatchPiece {
        let pointer = self.allocate(16, GraphKind::Piece);
        let cell = self.stored(pointer);
        ChatMatchPiece {
            owner: self.clone(),
            allocation: cell.allocation,
            pointer,
        }
    }

    pub fn new_template(&self) -> ChatMatchTemplate {
        let pointer = self.allocate(20, GraphKind::Template);
        let cell = self.stored(pointer);
        ChatMatchTemplate {
            owner: self.clone(),
            allocation: cell.allocation,
            pointer,
        }
    }

    pub fn new_key(&self) -> ChatReplyKey {
        let pointer = self.allocate(16, GraphKind::Key);
        let cell = self.stored(pointer);
        ChatReplyKey {
            owner: self.clone(),
            allocation: cell.allocation,
            pointer,
        }
    }

    pub fn new_message(&self, text: &str) -> ChatReplyMessage {
        let pointer = self.allocate(12 + text.len() + 1, GraphKind::Message);
        let cell = self.stored(pointer);
        let string = self.write_string_into(cell.allocation, 12, text);
        self.write_pointer(cell.allocation, 0, string);
        ChatReplyMessage {
            owner: self.clone(),
            allocation: cell.allocation,
            pointer,
        }
    }

    pub fn new_reply(&self) -> ChatReply {
        let pointer = self.allocate(20, GraphKind::Reply);
        let cell = self.stored(pointer);
        ChatReply {
            owner: self.clone(),
            allocation: cell.allocation,
            pointer,
        }
    }

    pub fn free(&self, allocation: BotMemoryAllocation) {
        self.memory
            .borrow_mut()
            .free(Some(allocation))
            .expect("chat graph block");
    }

    pub fn string_at(&self, pointer: u32) -> Option<ChatGraphString> {
        let cell = self.resolve(pointer, GraphKind::Text, "string")?;
        Some(ChatGraphString {
            owner: self.clone(),
            allocation: cell.allocation,
            pointer,
            offset: cell.offset,
        })
    }

    pub fn match_string_at(&self, pointer: u32) -> Option<ChatMatchString> {
        let cell = self.resolve(pointer, GraphKind::MatchText, "match string")?;
        Some(ChatMatchString {
            owner: self.clone(),
            allocation: cell.allocation,
            pointer,
        })
    }

    pub fn piece_at(&self, pointer: u32) -> Option<ChatMatchPiece> {
        let cell = self.resolve(pointer, GraphKind::Piece, "match piece")?;
        Some(ChatMatchPiece {
            owner: self.clone(),
            allocation: cell.allocation,
            pointer,
        })
    }

    pub fn template_at(&self, pointer: u32) -> Option<ChatMatchTemplate> {
        let cell = self.resolve(pointer, GraphKind::Template, "match template")?;
        Some(ChatMatchTemplate {
            owner: self.clone(),
            allocation: cell.allocation,
            pointer,
        })
    }

    pub fn key_at(&self, pointer: u32) -> Option<ChatReplyKey> {
        let cell = self.resolve(pointer, GraphKind::Key, "reply key")?;
        Some(ChatReplyKey {
            owner: self.clone(),
            allocation: cell.allocation,
            pointer,
        })
    }

    pub fn message_at(&self, pointer: u32) -> Option<ChatReplyMessage> {
        let cell = self.resolve(pointer, GraphKind::Message, "reply message")?;
        Some(ChatReplyMessage {
            owner: self.clone(),
            allocation: cell.allocation,
            pointer,
        })
    }

    pub fn reply_at(&self, pointer: u32) -> Option<ChatReply> {
        let cell = self.resolve(pointer, GraphKind::Reply, "reply")?;
        Some(ChatReply {
            owner: self.clone(),
            allocation: cell.allocation,
            pointer,
        })
    }
}

pub struct ChatGraphString {
    owner: ChatGraphMemory,
    allocation: BotMemoryAllocation,
    pointer: u32,
    offset: usize,
}

impl ChatGraphString {
    pub fn offset(&self) -> usize {
        self.offset
    }

    pub fn text(&self) -> String {
        self.owner.string_text(self.pointer)
    }

    pub fn free_block(&self) {
        self.owner.free(self.allocation);
    }
}

pub struct ChatMatchString {
    owner: ChatGraphMemory,
    allocation: BotMemoryAllocation,
    pointer: u32,
}

impl ChatMatchString {
    pub fn string(&self) -> Option<ChatGraphString> {
        self.owner
            .string_at(self.owner.read_pointer(self.allocation, 0))
    }

    pub fn set_string(&self, value: Option<ChatGraphString>) {
        self.owner.write_pointer(
            self.allocation,
            0,
            value.map(|item| item.pointer).unwrap_or(0),
        );
    }

    pub fn text(&self) -> String {
        match self.string() {
            Some(string) => string.text(),
            None => panic!("match string has a null string pointer"),
        }
    }

    pub fn next(&self) -> Option<ChatMatchString> {
        self.owner
            .match_string_at(self.owner.read_pointer(self.allocation, 4))
    }

    pub fn set_next(&self, value: Option<ChatMatchString>) {
        self.owner.write_pointer(
            self.allocation,
            4,
            value.map(|item| item.pointer).unwrap_or(0),
        );
    }

    pub fn free_block(&self) {
        self.owner.free(self.allocation);
    }
}

pub struct ChatMatchPiece {
    owner: ChatGraphMemory,
    allocation: BotMemoryAllocation,
    pointer: u32,
}

impl ChatMatchPiece {
    pub fn type_(&self) -> i32 {
        self.owner.read_i32(self.allocation, 0)
    }

    pub fn set_type(&self, value: i32) {
        self.owner.write_i32(self.allocation, 0, value);
    }

    pub fn first_string(&self) -> Option<ChatMatchString> {
        self.owner
            .match_string_at(self.owner.read_pointer(self.allocation, 4))
    }

    pub fn set_first_string(&self, value: Option<ChatMatchString>) {
        self.owner.write_pointer(
            self.allocation,
            4,
            value.map(|item| item.pointer).unwrap_or(0),
        );
    }

    pub fn variable(&self) -> i32 {
        self.owner.read_i32(self.allocation, 8)
    }

    pub fn set_variable(&self, value: i32) {
        self.owner.write_i32(self.allocation, 8, value);
    }

    pub fn next(&self) -> Option<ChatMatchPiece> {
        self.owner
            .piece_at(self.owner.read_pointer(self.allocation, 12))
    }

    pub fn set_next(&self, value: Option<ChatMatchPiece>) {
        self.owner.write_pointer(
            self.allocation,
            12,
            value.map(|item| item.pointer).unwrap_or(0),
        );
    }

    pub fn snapshot(&self) -> MatchPiece {
        let type_ = self.type_();
        if type_ == 1 {
            return MatchPiece::Variable {
                index: self.variable(),
            };
        }
        if type_ != 2 {
            panic!("unknown source match piece type");
        }
        let mut alternatives = Vec::new();
        let mut value = self.first_string();
        while let Some(item) = value {
            alternatives.push(item.text());
            value = item.next();
        }
        MatchPiece::String { alternatives }
    }

    pub fn free(&self) {
        let mut piece = Some(self.clone_view());
        while let Some(current) = piece {
            let next = current.next();
            if current.type_() == 2 {
                let mut value = current.first_string();
                while let Some(item) = value {
                    let next_string = item.next();
                    item.free_block();
                    value = next_string;
                }
            }
            current.free_block();
            piece = next;
        }
    }

    fn clone_view(&self) -> ChatMatchPiece {
        ChatMatchPiece {
            owner: self.owner.clone(),
            allocation: self.allocation,
            pointer: self.pointer,
        }
    }

    pub fn free_block(&self) {
        self.owner.free(self.allocation);
    }
}

impl Clone for ChatMatchPiece {
    fn clone(&self) -> Self {
        ChatMatchPiece {
            owner: self.owner.clone(),
            allocation: self.allocation,
            pointer: self.pointer,
        }
    }
}

impl Clone for ChatMatchString {
    fn clone(&self) -> Self {
        ChatMatchString {
            owner: self.owner.clone(),
            allocation: self.allocation,
            pointer: self.pointer,
        }
    }
}

pub struct ChatMatchTemplate {
    owner: ChatGraphMemory,
    allocation: BotMemoryAllocation,
    pointer: u32,
}

impl ChatMatchTemplate {
    pub fn restore_graph_shared(
        value: &serde_json::Value,
        memory: Rc<RefCell<BotMemory<'static>>>,
        restore: &BotMemoryRestore,
    ) -> Result<ChatMatchTemplate, String> {
        let reader = SaveReader::with_path(value, "bot.chat.matches");
        let root = ChatGraphMemory::restore_shared(
            reader
                .field("pointers")
                .map_err(|e| e.to_string())?
                .raw()
                .ok_or_else(|| "Saved chat graph pointers are absent".to_string())?,
            memory,
            restore,
        )?
        .template_at(
            reader
                .field("root")
                .and_then(|f| f.integer(1))
                .map_err(|e| e.to_string())? as u32,
        );
        match root {
            Some(root) => Ok(root),
            None => Err("Saved chat match graph has no root".to_string()),
        }
    }

    pub fn pointer(&self) -> u32 {
        self.pointer
    }

    pub fn context(&self) -> u32 {
        self.owner.read_pointer(self.allocation, 0)
    }

    pub fn set_context(&self, value: u32) {
        self.owner.write_pointer(self.allocation, 0, value);
    }

    pub fn type_(&self) -> i32 {
        self.owner.read_i32(self.allocation, 4)
    }

    pub fn set_type(&self, value: i32) {
        self.owner.write_i32(self.allocation, 4, value);
    }

    pub fn subtype(&self) -> i32 {
        self.owner.read_i32(self.allocation, 8)
    }

    pub fn set_subtype(&self, value: i32) {
        self.owner.write_i32(self.allocation, 8, value);
    }

    pub fn first(&self) -> Option<ChatMatchPiece> {
        self.owner
            .piece_at(self.owner.read_pointer(self.allocation, 12))
    }

    pub fn set_first(&self, value: Option<ChatMatchPiece>) {
        self.owner.write_pointer(
            self.allocation,
            12,
            value.map(|item| item.pointer).unwrap_or(0),
        );
    }

    pub fn next(&self) -> Option<ChatMatchTemplate> {
        self.owner
            .template_at(self.owner.read_pointer(self.allocation, 16))
    }

    pub fn set_next(&self, value: Option<ChatMatchTemplate>) {
        self.owner.write_pointer(
            self.allocation,
            16,
            value.map(|item| item.pointer).unwrap_or(0),
        );
    }

    pub fn snapshot(&self) -> MatchTemplate {
        let mut pieces = Vec::new();
        let mut piece = self.first();
        while let Some(item) = piece {
            pieces.push(item.snapshot());
            piece = item.next();
        }
        MatchTemplate {
            context: self.context(),
            type_: self.type_(),
            subtype: self.subtype(),
            pieces,
        }
    }

    pub fn free(&self) {
        let mut template = Some(self.clone_view());
        while let Some(current) = template {
            let next = current.next();
            if let Some(first) = current.first() {
                first.free();
            }
            current.free_block();
            template = next;
        }
    }

    fn clone_view(&self) -> ChatMatchTemplate {
        ChatMatchTemplate {
            owner: self.owner.clone(),
            allocation: self.allocation,
            pointer: self.pointer,
        }
    }

    pub fn free_block(&self) {
        self.owner.free(self.allocation);
    }
}

impl Clone for ChatMatchTemplate {
    fn clone(&self) -> Self {
        ChatMatchTemplate {
            owner: self.owner.clone(),
            allocation: self.allocation,
            pointer: self.pointer,
        }
    }
}

pub struct ChatReplyKey {
    owner: ChatGraphMemory,
    allocation: BotMemoryAllocation,
    pointer: u32,
}

impl ChatReplyKey {
    pub fn flags(&self) -> i32 {
        self.owner.read_i32(self.allocation, 0)
    }

    pub fn set_flags(&self, value: i32) {
        self.owner.write_i32(self.allocation, 0, value);
    }

    pub fn string(&self) -> Option<ChatGraphString> {
        self.owner
            .string_at(self.owner.read_pointer(self.allocation, 4))
    }

    pub fn set_string(&self, value: Option<ChatGraphString>) {
        self.owner.write_pointer(
            self.allocation,
            4,
            value.map(|item| item.pointer).unwrap_or(0),
        );
    }

    pub fn text(&self) -> String {
        match self.string() {
            Some(string) => string.text(),
            None => panic!("reply key has a null string pointer"),
        }
    }

    pub fn match_(&self) -> Option<ChatMatchPiece> {
        self.owner
            .piece_at(self.owner.read_pointer(self.allocation, 8))
    }

    pub fn set_match(&self, value: Option<ChatMatchPiece>) {
        self.owner.write_pointer(
            self.allocation,
            8,
            value.map(|item| item.pointer).unwrap_or(0),
        );
    }

    pub fn next(&self) -> Option<ChatReplyKey> {
        self.owner
            .key_at(self.owner.read_pointer(self.allocation, 12))
    }

    pub fn set_next(&self, value: Option<ChatReplyKey>) {
        self.owner.write_pointer(
            self.allocation,
            12,
            value.map(|item| item.pointer).unwrap_or(0),
        );
    }

    pub fn snapshot(&self) -> ReplyKey {
        let flags = self.flags();
        let mode = if (flags & 1) != 0 {
            "and"
        } else if (flags & 2) != 0 {
            "not"
        } else {
            "any"
        };
        let test = if (flags & 4) != 0 {
            ReplyTest::Name
        } else if (flags & 32) != 0 {
            ReplyTest::BotNames { names: self.text() }
        } else if (flags & 64) != 0 {
            ReplyTest::Gender { gender: 1 }
        } else if (flags & 128) != 0 {
            ReplyTest::Gender { gender: 2 }
        } else if (flags & 256) != 0 {
            ReplyTest::Gender { gender: 0 }
        } else if (flags & 16) != 0 {
            let mut pieces = Vec::new();
            let mut piece = self.match_();
            while let Some(item) = piece {
                pieces.push(item.snapshot());
                piece = item.next();
            }
            ReplyTest::Match { pieces }
        } else if (flags & 8) != 0 {
            ReplyTest::Text { text: self.text() }
        } else {
            panic!("unknown source reply key flags");
        };
        ReplyKey {
            mode: mode.to_string(),
            test,
        }
    }

    pub fn free_block(&self) {
        self.owner.free(self.allocation);
    }
}

pub struct ChatReplyMessage {
    owner: ChatGraphMemory,
    allocation: BotMemoryAllocation,
    pointer: u32,
}

impl ChatReplyMessage {
    pub fn string(&self) -> Option<ChatGraphString> {
        self.owner
            .string_at(self.owner.read_pointer(self.allocation, 0))
    }

    pub fn set_string(&self, value: Option<ChatGraphString>) {
        self.owner.write_pointer(
            self.allocation,
            0,
            value.map(|item| item.pointer).unwrap_or(0),
        );
    }

    pub fn text(&self) -> String {
        match self.string() {
            Some(string) => string.text(),
            None => panic!("reply message has a null string pointer"),
        }
    }

    pub fn time(&self) -> f32 {
        self.owner.read_f32(self.allocation, 4)
    }

    pub fn set_time(&self, value: f32) {
        self.owner.write_f32(self.allocation, 4, value);
    }

    pub fn next(&self) -> Option<ChatReplyMessage> {
        self.owner
            .message_at(self.owner.read_pointer(self.allocation, 8))
    }

    pub fn set_next(&self, value: Option<ChatReplyMessage>) {
        self.owner.write_pointer(
            self.allocation,
            8,
            value.map(|item| item.pointer).unwrap_or(0),
        );
    }

    pub fn free_block(&self) {
        self.owner.free(self.allocation);
    }
}

pub struct ChatReply {
    owner: ChatGraphMemory,
    allocation: BotMemoryAllocation,
    pointer: u32,
}

impl ChatReply {
    pub fn restore_graph_shared(
        value: &serde_json::Value,
        memory: Rc<RefCell<BotMemory<'static>>>,
        restore: &BotMemoryRestore,
    ) -> Result<ChatReply, String> {
        let reader = SaveReader::with_path(value, "bot.chat.replies");
        let root = ChatGraphMemory::restore_shared(
            reader
                .field("pointers")
                .map_err(|e| e.to_string())?
                .raw()
                .ok_or_else(|| "Saved chat graph pointers are absent".to_string())?,
            memory,
            restore,
        )?
        .reply_at(
            reader
                .field("root")
                .and_then(|f| f.integer(1))
                .map_err(|e| e.to_string())? as u32,
        );
        match root {
            Some(root) => Ok(root),
            None => Err("Saved chat reply graph has no root".to_string()),
        }
    }

    pub fn keys(&self) -> Option<ChatReplyKey> {
        self.owner
            .key_at(self.owner.read_pointer(self.allocation, 0))
    }

    pub fn set_keys(&self, value: Option<ChatReplyKey>) {
        self.owner.write_pointer(
            self.allocation,
            0,
            value.map(|item| item.pointer).unwrap_or(0),
        );
    }

    pub fn priority(&self) -> f32 {
        self.owner.read_f32(self.allocation, 4)
    }

    pub fn set_priority(&self, value: f32) {
        self.owner.write_f32(self.allocation, 4, value);
    }

    pub fn num_messages(&self) -> i32 {
        self.owner.read_i32(self.allocation, 8)
    }

    pub fn set_num_messages(&self, value: i32) {
        self.owner.write_i32(self.allocation, 8, value);
    }

    pub fn first_message(&self) -> Option<ChatReplyMessage> {
        self.owner
            .message_at(self.owner.read_pointer(self.allocation, 12))
    }

    pub fn set_first_message(&self, value: Option<ChatReplyMessage>) {
        self.owner.write_pointer(
            self.allocation,
            12,
            value.map(|item| item.pointer).unwrap_or(0),
        );
    }

    pub fn next(&self) -> Option<ChatReply> {
        self.owner
            .reply_at(self.owner.read_pointer(self.allocation, 16))
    }

    pub fn set_next(&self, value: Option<ChatReply>) {
        self.owner.write_pointer(
            self.allocation,
            16,
            value.map(|item| item.pointer).unwrap_or(0),
        );
    }

    pub fn messages(&self) -> Vec<ChatReplyMessage> {
        let mut messages = Vec::new();
        let mut message = self.first_message();
        while let Some(item) = message {
            let next = item.next();
            messages.push(item);
            message = next;
        }
        messages
    }

    pub fn snapshot(&self) -> ReplyChat {
        let mut keys = Vec::new();
        let mut key = self.keys();
        while let Some(item) = key {
            keys.push(item.snapshot());
            key = item.next();
        }
        let messages: Vec<ChatMessage> = self
            .messages()
            .iter()
            .map(|item| ChatMessage {
                text: item.text(),
                time: item.time(),
            })
            .collect();
        ReplyChat {
            keys,
            priority: self.priority(),
            messages,
        }
    }

    pub fn free(&self) {
        let mut reply = Some(self.clone_view());
        while let Some(current) = reply {
            let next = current.next();
            let mut key = current.keys();
            while let Some(item) = key {
                let next_key = item.next();
                if let Some(matched) = item.match_() {
                    matched.free();
                }
                if let Some(string) = item.string() {
                    string.free_block();
                }
                item.free_block();
                key = next_key;
            }
            let mut message = current.first_message();
            while let Some(item) = message {
                let next_message = item.next();
                item.free_block();
                message = next_message;
            }
            current.free_block();
            reply = next;
        }
    }

    fn clone_view(&self) -> ChatReply {
        ChatReply {
            owner: self.owner.clone(),
            allocation: self.allocation,
            pointer: self.pointer,
        }
    }

    pub fn free_block(&self) {
        self.owner.free(self.allocation);
    }
}

impl Clone for ChatReply {
    fn clone(&self) -> Self {
        ChatReply {
            owner: self.owner.clone(),
            allocation: self.allocation,
            pointer: self.pointer,
        }
    }
}

impl Clone for ChatReplyKey {
    fn clone(&self) -> Self {
        ChatReplyKey {
            owner: self.owner.clone(),
            allocation: self.allocation,
            pointer: self.pointer,
        }
    }
}

impl Clone for ChatReplyMessage {
    fn clone(&self) -> Self {
        ChatReplyMessage {
            owner: self.owner.clone(),
            allocation: self.allocation,
            pointer: self.pointer,
        }
    }
}

/// Release pointer-width record sizing; linked membership remains typed references.
#[derive(Clone)]
pub struct ChatDataMemory {
    bytes: Rc<RefCell<Vec<u8>>>,
    cursor: Rc<RefCell<usize>>,
}

impl ChatDataMemory {
    pub fn new() -> ChatDataMemory {
        ChatDataMemory {
            bytes: Rc::new(RefCell::new(Vec::new())),
            cursor: Rc::new(RefCell::new(0)),
        }
    }

    pub fn byte_length(&self) -> usize {
        *self.cursor.borrow()
    }

    pub fn reserve(&self, size: usize) -> usize {
        let mut cursor = self.cursor.borrow_mut();
        let offset = *cursor;
        *cursor += size;
        if self.bytes.borrow().len() < *cursor {
            self.bytes.borrow_mut().resize(*cursor, 0);
        }
        offset
    }

    pub fn integer(&self, offset: usize, value: u32) {
        self.bytes.borrow_mut()[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    }

    pub fn read_integer(&self, offset: usize) -> u32 {
        u32::from_le_bytes(self.bytes.borrow()[offset..offset + 4].try_into().unwrap())
    }

    pub fn float(&self, offset: usize, value: f32) {
        self.bytes.borrow_mut()[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    }

    pub fn read_float(&self, offset: usize) -> f32 {
        f32::from_le_bytes(self.bytes.borrow()[offset..offset + 4].try_into().unwrap())
    }

    pub fn string(&self, value: &str) -> usize {
        let offset = self.reserve(value.len() + 1);
        self.bytes.borrow_mut()[offset..offset + value.len()].copy_from_slice(value.as_bytes());
        self.bytes.borrow_mut()[offset + value.len()] = 0;
        offset
    }

    pub fn read_string(&self, offset: usize) -> String {
        let bytes = self.bytes.borrow();
        let mut text = String::new();
        for &byte in &bytes[offset..] {
            if byte == 0 {
                return text;
            }
            text.push(byte as char);
        }
        panic!("chat string has no terminator before allocation end");
    }
}

/// Arrays retain the original linked-list order, including each head insertion.
pub struct InitialChatNotFoundError {
    pub chat_name: String,
}

impl InitialChatNotFoundError {
    pub fn message(&self) -> String {
        format!("couldn't find chat {}", self.chat_name)
    }
}

// ---------------------------------------------------------------------------
// Chat data parser
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq)]
enum CleanupMode {
    Outer,
    Pieces,
    Graphs,
}

fn token_text(token: &ScriptToken) -> String {
    match token {
        ScriptToken::Primitive { text, .. } => text.clone(),
        ScriptToken::String { text, .. } => text.clone(),
        ScriptToken::Literal { text, .. } => text.clone(),
        ScriptToken::Number { text, .. } => text.clone(),
        ScriptToken::Name { text, .. } => text.clone(),
        ScriptToken::Punctuation { text, .. } => text.clone(),
    }
}

fn token_string(token: &ScriptToken) -> Option<String> {
    match token {
        ScriptToken::String { value, .. } => Some(value.clone()),
        ScriptToken::Literal { value, .. } => Some(value.clone()),
        _ => None,
    }
}

pub struct ChatDataParser<'a, R: IncludeResolver> {
    source: &'a mut ScriptSourceReader<'static, R>,
    path: String,
    location_path: String,
    location_line: i32,
    location_column: i32,
    issues: Vec<ScriptDiagnostic>,
    graph: ChatGraphMemory,
    data: ChatDataMemory,
    report: Option<&'a dyn Fn(&ScriptDiagnostic)>,
    match_head: Option<ChatMatchTemplate>,
    reply_head: Option<ChatReply>,
    unfinished_pieces: Option<ChatMatchPiece>,
    last_record: Option<ScriptTokenRecord>,
    failure: Option<String>,
    error_cleanup: CleanupMode,
}

impl<'a, R: IncludeResolver> ChatDataParser<'a, R> {
    pub fn source(&self) -> &ScriptSourceReader<'static, R> {
        self.source
    }

    pub fn path(&self) -> &str {
        &self.path
    }

    pub fn new(
        source: &'a mut ScriptSourceReader<'static, R>,
        path: &str,
        report: Option<&'a dyn Fn(&ScriptDiagnostic)>,
    ) -> ChatDataParser<'a, R> {
        Self::with_memory(
            source,
            path,
            report,
            ChatDataMemory::new(),
            ChatGraphMemory::new(None),
        )
    }

    pub fn with_memory(
        source: &'a mut ScriptSourceReader<'static, R>,
        path: &str,
        report: Option<&'a dyn Fn(&ScriptDiagnostic)>,
        data: ChatDataMemory,
        graph: ChatGraphMemory,
    ) -> ChatDataParser<'a, R> {
        ChatDataParser {
            source,
            path: path.to_string(),
            location_path: path.to_string(),
            location_line: 1,
            location_column: 1,
            issues: Vec::new(),
            graph,
            data,
            report,
            match_head: None,
            reply_head: None,
            unfinished_pieces: None,
            last_record: None,
            failure: None,
            error_cleanup: CleanupMode::Outer,
        }
    }

    pub fn last_failure(&self) -> Option<String> {
        self.failure.clone()
    }

    pub fn failed_with(&self, message: &str) -> bool {
        self.failure.as_deref() == Some(message)
    }

    pub fn diagnostics(&self) -> Vec<ScriptDiagnostic> {
        let mut all = self.source.diagnostics().to_vec();
        all.extend(self.issues.iter().cloned());
        all
    }

    pub fn dispose(&mut self) {
        self.source.dispose();
    }

    fn next(&mut self) -> Option<ScriptToken> {
        self.last_record = None;
        match self.source.next() {
            Ok(Some(record)) => self.last_record = Some(record),
            Ok(None) => {}
            Err(failure) => {
                if !self.source.is_source_failure(&failure) {
                    panic!("{}", failure.diagnostic.message);
                }
            }
        }
        let token = self.last_record.as_ref().map(|record| record.token.clone());
        let column = self
            .last_record
            .as_ref()
            .map(|record| record.location_column)
            .unwrap_or(self.location_column);
        self.location_path = self.source.current_script_filename();
        self.location_line = self.source.position().1;
        self.location_column = column;
        token
    }

    fn unread(&mut self, token: &ScriptToken) {
        let record = self
            .last_record
            .take()
            .expect("chat parser can only unread its last source token");
        if &record.token != token {
            panic!("chat parser can only unread its last source token");
        }
        self.source.unread(&record);
    }

    fn required(&mut self) -> ScriptToken {
        match self.next() {
            Some(token) => token,
            None => self.fail("couldn't read expected token"),
        }
    }

    fn fail(&mut self, message: &str) -> ! {
        let issue = ScriptDiagnostic {
            severity: "error".to_string(),
            message: message.to_string(),
            path: self.location_path.clone(),
            line: self.location_line,
            column: self.location_column,
        };
        self.issues.push(issue.clone());
        if let Some(report) = self.report {
            report(&issue);
        }
        self.failure = Some(message.to_string());
        panic!("{}", message);
    }

    fn empty_pieces(&mut self, message: &str) -> ! {
        self.error_cleanup = CleanupMode::Graphs;
        self.failure = Some(message.to_string());
        panic!("{}", message);
    }

    fn warn(&mut self, message: &str) {
        let issue = ScriptDiagnostic {
            severity: "warning".to_string(),
            message: message.to_string(),
            path: self.location_path.clone(),
            line: self.location_line,
            column: self.location_column,
        };
        self.issues.push(issue.clone());
        if let Some(report) = self.report {
            report(&issue);
        }
    }

    fn check(&mut self, text: &str) -> bool {
        let Some(token) = self.next() else {
            return false;
        };
        if token_text(&token) == text {
            return true;
        }
        self.unread(&token);
        false
    }

    fn expect(&mut self, text: &str) {
        match self.next() {
            None => self.fail(&format!("couldn't find expected {text}")),
            Some(token) => {
                if token_text(&token) != text {
                    self.fail(&format!("expected {text}, found {}", token_text(&token)));
                }
            }
        }
    }

    fn string(&mut self) -> String {
        let token = self.required();
        match token_string(&token) {
            Some(value) => string_value(&value),
            None => self.fail(&format!("expected a string, found {}", token_text(&token))),
        }
    }

    fn number(&mut self, integer: bool) -> f64 {
        let token = self.required();
        let ScriptToken::Number {
            flags,
            integer_value,
            float_value,
            ..
        } = &token
        else {
            self.fail(&format!("expected a number, found {}", token_text(&token)));
        };
        let is_integer_flag = (*flags & 0x1000) != 0;
        if integer && !is_integer_flag {
            self.fail(&format!("expected integer, found {}", token_text(&token)));
        }
        let value = if integer {
            *integer_value as f64
        } else {
            f(*float_value)
        };
        if !value.is_finite() {
            panic!("chat number exceeds finite source range");
        }
        value
    }

    fn message(&mut self) -> String {
        let mut message = String::new();
        loop {
            let token = self.required();
            let text = match &token {
                ScriptToken::String { value, .. } => string_value(value),
                ScriptToken::Number {
                    flags,
                    integer_value,
                    ..
                } if (*flags & 0x1000) != 0 => {
                    if message.len() + 7 > CHAT_MESSAGE_SIZE {
                        self.fail("chat message too long\n");
                    }
                    format!("{CHAT_ESCAPE}v{integer_value}{CHAT_ESCAPE}")
                }
                ScriptToken::Name { value, .. } => {
                    if message.len() + 7 > CHAT_MESSAGE_SIZE {
                        self.fail("chat message too long\n");
                    }
                    format!("{CHAT_ESCAPE}r{value}{CHAT_ESCAPE}")
                }
                other => self.fail(&format!(
                    "unknown message component {}\n",
                    token_text(other)
                )),
            };
            if message.len() + text.len() >= CHAT_MESSAGE_SIZE {
                match &token {
                    ScriptToken::String { .. } => self.fail("chat message too long\n"),
                    _ => panic!("encoded chat message exceeds the source 256-byte buffer"),
                }
            }
            message.push_str(&text);
            if self.check(";") {
                return message;
            }
            self.expect(",");
        }
    }

    pub fn synonyms(&mut self) -> Vec<SynonymGroup> {
        let mut groups: Vec<SynonymGroup> = Vec::new();
        let mut contexts: Vec<i64> = Vec::new();
        let mut context: u32 = 0;
        while let Some(token) = self.next() {
            match &token {
                ScriptToken::Number { integer_value, .. } => {
                    let value = *integer_value as i64;
                    context |= value as u32;
                    contexts.push(value);
                    if contexts.len() >= 32 {
                        self.fail("more than 32 context levels");
                    }
                    self.expect("{");
                }
                ScriptToken::Punctuation { text, .. } => {
                    if text == "}" {
                        let Some(ended) = contexts.pop() else {
                            self.fail("too many }");
                        };
                        context &= !(ended as u32);
                    } else if text == "[" {
                        let record = self.data.reserve(16);
                        self.data.integer(record, context);
                        self.data.float(record + 4, 0.0);
                        let mut entries: Vec<Synonym> = Vec::new();
                        let mut total_weight = 0.0f64;
                        loop {
                            self.expect("(");
                            let text = self.string();
                            if text.is_empty() {
                                self.fail("empty string");
                            }
                            let entry_record = self.data.reserve(12);
                            let text_offset = self.data.string(&text);
                            self.expect(",");
                            let weight = self.number(false) as f32;
                            self.expect(")");
                            total_weight = f(total_weight + weight as f64);
                            self.data.float(entry_record + 4, weight);
                            self.data.float(record + 4, total_weight as f32);
                            entries.push(Synonym {
                                text: self.data.read_string(text_offset),
                                weight: self.data.read_float(entry_record + 4),
                            });
                            if self.check("]") {
                                break;
                            }
                            self.expect(",");
                        }
                        if entries.len() < 2 {
                            self.fail("synonym must have at least two entries\n");
                        }
                        groups.push(SynonymGroup {
                            context: self.data.read_integer(record),
                            entries,
                            total_weight: self.data.read_float(record + 4),
                        });
                    } else {
                        self.fail(&format!("unexpected {}", token_text(&token)));
                    }
                }
                _ => self.fail(&format!("unexpected {}", token_text(&token))),
            }
        }
        if !contexts.is_empty() {
            self.fail("unclosed context\n");
        }
        self.dispose();
        groups
    }

    pub fn randoms(&mut self) -> Vec<RandomChatList> {
        let mut lists: Vec<RandomChatList> = Vec::new();
        while let Some(token) = self.next() {
            let ScriptToken::Name { value, .. } = &token else {
                self.fail(&format!("unknown random {}", token_text(&token)));
            };
            let record = self.data.reserve(16);
            let name_offset = self.data.string(value);
            self.data.integer(record + 4, 0);
            self.expect("=");
            self.expect("{");
            let mut messages: Vec<usize> = Vec::new();
            while !self.check("}") {
                let message = self.message();
                self.data.reserve(8);
                messages.insert(0, self.data.string(&message));
                self.data.integer(record + 4, messages.len() as u32);
            }
            lists.push(RandomChatList {
                name: self.data.read_string(name_offset),
                messages: messages
                    .iter()
                    .map(|offset| self.data.read_string(*offset))
                    .collect(),
            });
        }
        lists
    }

    fn pieces(&mut self, end: &str) -> Option<ChatMatchPiece> {
        self.error_cleanup = CleanupMode::Pieces;
        self.unfinished_pieces = None;
        let mut last_piece: Option<ChatMatchPiece> = None;
        let mut last_was_variable = false;
        while let Some(token) = self.next() {
            match &token {
                ScriptToken::Number {
                    flags,
                    integer_value,
                    ..
                } if (*flags & 0x1000) != 0 => {
                    if *integer_value as i64 >= 8 {
                        self.fail("can't have more than 8 match variables\n");
                    }
                    if last_was_variable {
                        self.fail("not allowed to have adjacent variables\n");
                    }
                    last_was_variable = true;
                    let piece = self.graph.new_piece();
                    piece.set_type(1);
                    piece.set_variable(*integer_value as i32);
                    match &last_piece {
                        None => self.unfinished_pieces = Some(piece.clone()),
                        Some(previous) => previous.set_next(Some(piece.clone())),
                    }
                    last_piece = Some(piece);
                }
                ScriptToken::String { .. } => {
                    let piece = self.graph.new_piece();
                    piece.set_type(2);
                    match &last_piece {
                        None => self.unfinished_pieces = Some(piece.clone()),
                        Some(previous) => previous.set_next(Some(piece.clone())),
                    }
                    last_piece = Some(piece.clone());
                    let mut last_string: Option<ChatMatchString> = None;
                    let mut empty = false;
                    loop {
                        let text = match &last_string {
                            None => {
                                string_value(token_string(&token).expect("string token").as_str())
                            }
                            Some(_) => self.string(),
                        };
                        let value = self.graph.new_match_string(&text);
                        if text.is_empty() {
                            empty = true;
                        }
                        match &last_string {
                            None => piece.set_first_string(Some(value.clone())),
                            Some(previous) => previous.set_next(Some(value.clone())),
                        }
                        last_string = Some(value);
                        if !self.check("|") {
                            break;
                        }
                    }
                    if !empty {
                        last_was_variable = false;
                    }
                }
                other => self.fail(&format!("invalid token {}\n", token_text(other))),
            }
            if self.check(end) {
                break;
            }
            self.expect(",");
        }
        let first = self.unfinished_pieces.take();
        self.error_cleanup = CleanupMode::Outer;
        first
    }

    pub fn matches(&mut self) -> Vec<MatchTemplate> {
        let mut matches = Vec::new();
        let mut current = self.match_templates();
        while let Some(template) = current {
            matches.push(template.snapshot());
            current = template.next();
        }
        matches
    }

    pub fn match_templates(&mut self) -> Option<ChatMatchTemplate> {
        self.match_head = None;
        let mut last_match: Option<ChatMatchTemplate> = None;
        loop {
            let Some(first) = self.next() else {
                return self.match_head.take();
            };
            let ScriptToken::Number {
                flags,
                integer_value,
                ..
            } = &first
            else {
                self.fail(&format!("expected integer, found {}\n", token_text(&first)));
            };
            if (*flags & 0x1000) == 0 {
                self.fail(&format!("expected integer, found {}\n", token_text(&first)));
            }
            let context = *integer_value;
            self.expect("{");
            while let Some(token) = self.next() {
                if token_text(&token) == "}" {
                    break;
                }
                self.unread(&token);
                let template = self.graph.new_template();
                template.set_context(context);
                match &last_match {
                    None => self.match_head = Some(template.clone_view()),
                    Some(previous) => previous.set_next(Some(template.clone_view())),
                }
                last_match = Some(template);
                let first_piece = self.pieces("=");
                if first_piece.is_none() {
                    self.empty_pieces("empty match template");
                }
                last_match
                    .clone()
                    .expect("last match")
                    .set_first(first_piece);
                self.expect("(");
                let type_ = self.number(true);
                last_match
                    .clone()
                    .expect("last match")
                    .set_type(type_ as i32);
                self.expect(",");
                let subtype = self.number(true);
                last_match
                    .clone()
                    .expect("last match")
                    .set_subtype(subtype as i32);
                self.expect(")");
                self.expect(";");
            }
        }
    }

    pub fn replies(&mut self) -> Vec<ReplyChat> {
        let mut replies = Vec::new();
        let mut current = self.reply_chats();
        while let Some(reply) = current {
            replies.push(reply.snapshot());
            current = reply.next();
        }
        replies
    }

    pub fn reply_chats(&mut self) -> Option<ChatReply> {
        self.reply_head = None;
        loop {
            let Some(first) = self.next() else {
                return self.reply_head.take();
            };
            if token_text(&first) != "[" {
                self.fail(&format!("expected [, found {}", token_text(&first)));
            }
            let reply = self.graph.new_reply();
            reply.set_next(self.reply_head.take());
            self.reply_head = Some(reply.clone_view());
            loop {
                let key = self.graph.new_key();
                key.set_next(reply.keys());
                reply.set_keys(Some(key.clone()));
                if self.check("&") {
                    key.set_flags(key.flags() | 1);
                } else if self.check("!") {
                    key.set_flags(key.flags() | 2);
                }
                if self.check("name") {
                    key.set_flags(key.flags() | 4);
                } else if self.check("female") {
                    key.set_flags(key.flags() | 64);
                } else if self.check("male") {
                    key.set_flags(key.flags() | 128);
                } else if self.check("it") {
                    key.set_flags(key.flags() | 256);
                } else if self.check("(") {
                    key.set_flags(key.flags() | 16);
                    let matched = self.pieces(")");
                    if matched.is_none() {
                        self.empty_pieces("empty reply match template");
                    }
                    key.set_match(matched);
                } else if self.check("<") {
                    key.set_flags(key.flags() | 32);
                    let mut names = vec![self.string()];
                    while self.check(",") {
                        names.push(self.string());
                    }
                    self.expect(">");
                    let joined = names.iter().fold(String::new(), |result, name| {
                        if result.is_empty() {
                            name.clone()
                        } else {
                            format!("{result}\\{name}")
                        }
                    });
                    if joined.len() >= CHAT_MESSAGE_SIZE {
                        panic!("bot name key exceeds the source 256-byte buffer");
                    }
                    key.set_string(Some(self.graph.new_string(&joined)));
                } else {
                    key.set_flags(key.flags() | 8);
                    let text = self.string();
                    key.set_string(Some(self.graph.new_string(&text)));
                }
                self.check(",");
                if self.check("]") {
                    break;
                }
            }
            self.reply_warnings(reply.keys());
            self.expect("=");
            let priority = self.number(false);
            reply.set_priority(priority as f32);
            self.expect("{");
            reply.set_num_messages(0);
            while !self.check("}") {
                let text = self.message();
                let message = self.graph.new_message(&text);
                message.set_time(-40.0);
                message.set_next(reply.first_message());
                reply.set_first_message(Some(message));
                reply.set_num_messages(reply.num_messages() + 1);
            }
        }
    }

    fn reply_warnings(&mut self, keys: Option<ChatReplyKey>) {
        let mut all_prefixed = true;
        let mut has_variables = false;
        let mut has_string = false;
        let mut key = keys.clone();
        while let Some(current) = key {
            if (current.flags() & 3) == 0 {
                all_prefixed = false;
                if (current.flags() & 16) != 0 {
                    let mut piece = current.match_();
                    while let Some(item) = piece {
                        if item.type_() == 1 {
                            has_variables = true;
                        }
                        piece = item.next();
                    }
                } else if (current.flags() & 8) != 0 {
                    has_string = true;
                }
            } else if (current.flags() & 1) != 0 && (current.flags() & 8) != 0 {
                let mut other = keys.clone();
                while let Some(candidate) = other {
                    if candidate.pointer != current.pointer
                        && (candidate.flags() & 2) == 0
                        && (candidate.flags() & 16) != 0
                    {
                        let mut space = false;
                        let mut piece = candidate.match_();
                        while !space {
                            let Some(item) = piece else { break };
                            if item.type_() == 2 {
                                let mut value = item.first_string();
                                while let Some(entry) = value {
                                    if contains_chat_text(&entry.text(), &current.text()) {
                                        space = true;
                                        break;
                                    }
                                    value = entry.next();
                                }
                            } else if item.type_() == 1 {
                                space = true;
                            }
                            piece = item.next();
                        }
                        if !space {
                            self.warn(&format!(
                                "one of the match templates does not leave space for the key {} with the & prefix",
                                current.text()
                            ));
                        }
                    }
                    other = candidate.next();
                }
            }
            if (current.flags() & 2) != 0 && (current.flags() & 8) != 0 {
                let mut other = keys.clone();
                while let Some(candidate) = other {
                    if candidate.pointer != current.pointer && (candidate.flags() & 2) == 0 {
                        if (candidate.flags() & 8) != 0 {
                            if contains_chat_text(&candidate.text(), &current.text()) {
                                self.warn(&format!(
                                    "the key {} with prefix ! is inside the key {}",
                                    current.text(),
                                    candidate.text()
                                ));
                            }
                        } else if (candidate.flags() & 16) != 0 {
                            let mut piece = candidate.match_();
                            while let Some(item) = piece {
                                if item.type_() == 2 {
                                    let mut value = item.first_string();
                                    while let Some(entry) = value {
                                        if contains_chat_text(&entry.text(), &current.text()) {
                                            self.warn(&format!(
                                                "the key {} with prefix ! is inside the match template string {}",
                                                current.text(),
                                                entry.text()
                                            ));
                                        }
                                        value = entry.next();
                                    }
                                }
                                piece = item.next();
                            }
                        }
                    }
                    other = candidate.next();
                }
            }
            key = current.next();
        }
        if all_prefixed {
            self.warn("all keys have a & or ! prefix");
        }
        if has_variables && has_string {
            self.warn("variables from the match template(s) could be invalid when outputting one of the chat messages");
        }
    }

    /// Error paths free unfinished pieces before their still-null parent field.
    pub fn free_graphs(&mut self) {
        if let Some(pieces) = self.unfinished_pieces.take() {
            pieces.free();
        }
        if let Some(head) = self.match_head.take() {
            head.free();
        }
        if let Some(head) = self.reply_head.take() {
            head.free();
        }
    }

    pub fn free_after_error(&mut self) {
        // BotLoadMatchPieces releases the source before its unfinished graph;
        // the outer match/reply loaders free their graphs before FreeSource.
        if matches!(self.error_cleanup, CleanupMode::Pieces) {
            self.dispose();
        }
        self.free_graphs();
        if matches!(self.error_cleanup, CleanupMode::Outer) {
            self.dispose();
        }
    }

    pub fn initial(
        &mut self,
        name: &ChatTextSource<'_>,
        previously_found: bool,
    ) -> Result<InitialChat, String> {
        let mut types: Vec<ChatType> = Vec::new();
        self.data.reserve(4);
        let mut found = previously_found;
        while let Some(token) = self.next() {
            if token_text(&token) != "chat" {
                self.fail(&format!("unknown definition {}\n", token_text(&token)));
            }
            let chat_name = self.string();
            self.expect("{");
            if !chat_text_equals(&chat_name, Some(name), false) {
                let mut depth = 1;
                while depth > 0 {
                    let skipped = self.required();
                    if token_text(&skipped) == "{" {
                        depth += 1;
                    } else if token_text(&skipped) == "}" {
                        depth -= 1;
                    }
                }
                continue;
            }
            found = true;
            loop {
                let type_token = self.required();
                if token_text(&type_token) == "}" {
                    break;
                }
                if token_text(&type_token) != "type" {
                    self.fail(&format!(
                        "expected type found {}\n",
                        token_text(&type_token)
                    ));
                }
                let type_name = self.string();
                self.expect("{");
                self.data.reserve(44);
                let mut messages: Vec<ChatMessage> = Vec::new();
                while !self.check("}") {
                    let text = self.message();
                    self.data.reserve(12);
                    self.data.reserve(text.len() + 1);
                    messages.insert(0, ChatMessage { text, time: -40.0 });
                }
                types.insert(
                    0,
                    ChatType {
                        name: type_name,
                        messages,
                    },
                );
            }
        }
        self.dispose();
        if !found {
            let requested = match name {
                ChatTextSource::Text(text) => text.to_string(),
                ChatTextSource::Read(read) => read(usize::MAX),
            };
            let error = InitialChatNotFoundError {
                chat_name: requested,
            };
            self.failure = Some(error.message());
            return Err(error.message());
        }
        Ok(InitialChat { types })
    }

    pub fn initial_stored(
        &mut self,
        name: &ChatTextSource<'_>,
        previously_found: bool,
        stored: &ChatInitial,
    ) -> Result<(), String> {
        self.data.reserve(4);
        let mut found = previously_found;
        while let Some(token) = self.next() {
            if token_text(&token) != "chat" {
                self.fail(&format!("unknown definition {}\n", token_text(&token)));
            }
            let chat_name = self.string();
            self.expect("{");
            if !chat_text_equals(&chat_name, Some(name), false) {
                let mut depth = 1;
                while depth > 0 {
                    let skipped = self.required();
                    if token_text(&skipped) == "{" {
                        depth += 1;
                    } else if token_text(&skipped) == "}" {
                        depth -= 1;
                    }
                }
                continue;
            }
            found = true;
            loop {
                let type_token = self.required();
                if token_text(&type_token) == "}" {
                    break;
                }
                if token_text(&type_token) != "type" {
                    self.fail(&format!(
                        "expected type found {}\n",
                        token_text(&type_token)
                    ));
                }
                let type_name = self.string();
                self.expect("{");
                let type_offset = self.data.reserve(44);
                let type_ = stored.add_type(type_offset, &type_name);
                while !self.check("}") {
                    let text = self.message();
                    let message_offset = self.data.reserve(12);
                    stored.add_message(&type_, message_offset);
                    let text_offset = self.data.reserve(text.len() + 1);
                    stored.write_message(&type_, text_offset, &text);
                }
            }
        }
        self.dispose();
        if !found {
            let requested = match name {
                ChatTextSource::Text(text) => text.to_string(),
                ChatTextSource::Read(read) => read(usize::MAX),
            };
            let error = InitialChatNotFoundError {
                chat_name: requested,
            };
            self.failure = Some(error.message());
            return Err(error.message());
        }
        Ok(())
    }
}

/// Checkpoint helper for a match-template graph root.
pub fn match_template_checkpoint(
    template: &ChatMatchTemplate,
    capture: &BotMemoryCapture,
) -> serde_json::Value {
    serde_json::json!({
        "root": template.pointer,
        "pointers": template.owner_checkpoint(capture),
    })
}

/// Checkpoint helper for a reply graph root.
pub fn reply_checkpoint(reply: &ChatReply, capture: &BotMemoryCapture) -> serde_json::Value {
    serde_json::json!({
        "root": reply.pointer,
        "pointers": reply.owner_checkpoint(capture),
    })
}

impl ChatMatchTemplate {
    fn owner_checkpoint(&self, capture: &BotMemoryCapture) -> serde_json::Value {
        self.owner.checkpoint(capture)
    }
}

impl ChatReply {
    fn owner_checkpoint(&self, capture: &BotMemoryCapture) -> serde_json::Value {
        self.owner.checkpoint(capture)
    }
}
