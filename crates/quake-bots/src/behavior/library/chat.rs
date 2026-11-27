// SPDX-License-Identifier: GPL-2.0-or-later
//! Bot chat matching and replying translated from id Software's
//! `code/botlib/be_ai_chat.c` and `code/game/be_ai_chat.h`.
//! Port of `bots/behavior/library/chat.ts`.

use std::borrow::Cow;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use crate::behavior::library::actions::BotActionHost;
use crate::behavior::library::call_steps::finish_calls;
use crate::behavior::library::chat_data::{
    chat_text_equals, ChatDataMemory, ChatDataParser, ChatInitial, ChatMatchPiece,
    ChatMatchTemplate, ChatMessage, ChatReply, ChatReplyKey, RandomChatList, Synonym, SynonymGroup,
    CHAT_ESCAPE, CHAT_MESSAGE_SIZE,
};
use crate::behavior::library::memory::{
    BlockKind, BotMemory, BotMemoryAllocation, BotMemoryCapture, BotMemoryCheckpoint,
    BotMemoryOptions, BotMemoryRestore,
};
use crate::behavior::library::script_sources::BotScriptSources;
use crate::behavior::library::weights::{source_unit_random, BotRandom};
use crate::behavior::library::SharedOrBorrowed;
use crate::legacy_script::lexer::ScriptDiagnostic;
use crate::legacy_script::preprocessor::{PreprocessorOptions, ScriptSourceReader};
use quake_persistence::save_value::SaveReader;

pub const CHAT_GENDERLESS: i32 = 0;
pub const CHAT_FEMALE: i32 = 1;
pub const CHAT_MALE: i32 = 2;

pub const CHAT_DESTINATION_ALL: i32 = 0;
pub const CHAT_DESTINATION_TEAM: i32 = 1;
pub const CHAT_DESTINATION_TELL: i32 = 2;

pub type ChatTextSource<'a> = crate::behavior::library::chat_data::ChatTextSource<'a>;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ChatCapture {
    Absent,
    Present { offset: i32, length: i32 },
}

pub type ChatCaptures = [ChatCapture; 8];

#[derive(Clone, Debug, PartialEq)]
pub struct ChatMatch {
    pub text: String,
    pub type_: i32,
    pub subtype: i32,
    pub variables: ChatCaptures,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ConsoleChatMessage {
    pub handle: i32,
    pub time: f32,
    pub type_: i32,
    pub message: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ChatDiagnostic {
    pub severity: String,
    pub code: String,
    pub source: String,
    pub message: String,
    pub location: Option<(String, i32, i32)>,
}

pub trait BotChatHost: BotActionHost {
    fn next_random(&self) -> i64;
    fn time(&self) -> f64;
    fn report(&self, diagnostic: &ChatDiagnostic);
}

struct RandomAdapter<'a>(&'a dyn BotChatHost);

impl BotRandom for RandomAdapter<'_> {
    fn next_int(&mut self) -> i64 {
        self.0.next_random()
    }
}

pub struct BotChatOptions<'a> {
    pub debug_milliseconds: Option<SharedOrBorrowed<'a, dyn Fn() -> f64 + 'a>>,
    pub log_write: Option<SharedOrBorrowed<'a, dyn Fn(&str) + 'a>>,
    pub log_present: bool,
    pub max_messages: Option<f64>,
    pub synonym_file: Option<Cow<'a, str>>,
    pub random_file: Option<Cow<'a, str>>,
    pub match_file: Option<Cow<'a, str>>,
    pub reply_file: Option<Cow<'a, str>>,
    pub no_chat: Option<SharedOrBorrowed<'a, dyn Fn() -> bool + 'a>>,
    pub reload_characters: Option<SharedOrBorrowed<'a, dyn Fn() -> bool + 'a>>,
    pub test_initial_chats: Option<SharedOrBorrowed<'a, dyn Fn() -> bool + 'a>>,
    pub test_reply_chats: Option<SharedOrBorrowed<'a, dyn Fn() -> bool + 'a>>,
    pub developer: Option<SharedOrBorrowed<'a, dyn Fn() -> bool + 'a>>,
}

impl<'a> BotChatOptions<'a> {
    pub fn new() -> BotChatOptions<'a> {
        BotChatOptions {
            debug_milliseconds: None,
            log_write: None,
            log_present: false,
            max_messages: None,
            synonym_file: None,
            random_file: None,
            match_file: None,
            reply_file: None,
            no_chat: None,
            reload_characters: None,
            test_initial_chats: None,
            test_reply_chats: None,
            developer: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ChatConfigurationCounts {
    pub synonyms: usize,
    pub random_lists: usize,
    pub matches: usize,
    pub replies: usize,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct RawCapture {
    offset: i32,
    length: i32,
}

fn raw_captures() -> [RawCapture; 8] {
    [RawCapture {
        offset: 0,
        length: 0,
    }; 8]
}

struct RawMatch {
    text: String,
    variables: [RawCapture; 8],
}

const CONSOLE_MESSAGE_BYTES: usize = 276;
const CHAT_STATE_BYTES: usize = 316;
const CHAT_CACHE_BYTES: usize = 132;
const MAXIMUM_CHAT_ISSUES: usize = 256;

fn f(value: f64) -> f64 {
    value as f32 as f64
}

fn byte_cstring(text: &str) -> String {
    let value = match text.find('\0') {
        Some(index) => &text[..index],
        None => text,
    };
    for character in value.chars() {
        if character as u32 > 255 {
            panic!("bot chat strings must contain byte-valued code units");
        }
    }
    value.to_string()
}

fn chat_text(input: &ChatTextSource<'_>) -> String {
    match input {
        ChatTextSource::Text(text) => byte_cstring(text),
        ChatTextSource::Read(read) => byte_cstring(&read(usize::MAX)),
    }
}

fn bounded_chat_text(input: &ChatTextSource<'_>, count: usize) -> String {
    byte_cstring(&match input {
        ChatTextSource::Text(text) => (*text).to_string(),
        ChatTextSource::Read(read) => read(count),
    })
}

fn message_text(text: &str) -> String {
    let value = byte_cstring(text);
    if value.len() >= CHAT_MESSAGE_SIZE {
        panic!("chat text exceeds the source 256-byte buffer");
    }
    value
}

fn ascii_upper(text: &str) -> String {
    text.chars()
        .map(|character: char| {
            if character.is_ascii_lowercase() {
                char::from_u32(character as u32 - 32).expect("uppercase")
            } else {
                character
            }
        })
        .collect()
}

fn read_message(bytes: &[u8]) -> String {
    let end = bytes
        .iter()
        .position(|&byte| byte == 0)
        .unwrap_or(bytes.len());
    bytes[..end].iter().map(|&byte| byte as char).collect()
}

fn chat_fixed(value: f64, digits: usize) -> String {
    if !value.is_finite() {
        if value.is_nan() {
            return "nan".to_string();
        }
        return if value < 0.0 {
            "-inf".to_string()
        } else {
            "inf".to_string()
        };
    }
    let negative = value < 0.0 || value.is_sign_negative();
    let absolute = value.abs();
    if absolute >= 1e21 {
        return format!(
            "{}{}.{}",
            if negative { "-" } else { "" },
            absolute.trunc() as u64,
            "0".repeat(digits)
        )
        .trim_end_matches('.')
        .to_string();
    }
    let scale = 10f64.powi(digits as i32);
    let scaled = absolute * scale;
    let whole = scaled.floor();
    if whole.is_finite() && whole <= 9_007_199_254_740_991.0 && scaled - whole == 0.5 {
        let rounded = if whole % 2.0 == 0.0 {
            whole
        } else {
            whole + 1.0
        };
        return format!(
            "{}{:.*}",
            if negative { "-" } else { "" },
            digits,
            rounded / scale
        );
    }
    format!("{}{:.*}", if negative { "-" } else { "" }, digits, absolute)
}

pub fn string_contains(text: Option<&str>, part: Option<&str>, case_sensitive: bool) -> i32 {
    let (Some(text), Some(part)) = (text, part) else {
        return -1;
    };
    let input = byte_cstring(text);
    let needle = byte_cstring(part);
    let haystack = if case_sensitive {
        input.clone()
    } else {
        ascii_upper(&input)
    };
    let target = if case_sensitive {
        needle.clone()
    } else {
        ascii_upper(&needle)
    };
    match haystack.find(&target) {
        Some(index) => index as i32,
        None => -1,
    }
}

fn word_delimiter(character: Option<char>) -> bool {
    matches!(character, Some(' ') | Some('.') | Some(',') | Some('!'))
}

fn word_index(text: &str, part: &str, start: usize) -> i32 {
    let needle = ascii_upper(part);
    let upper = ascii_upper(text);
    let characters: Vec<char> = text.chars().collect();
    let end = text.len().saturating_sub(start).saturating_sub(part.len());
    let mut pointer = start;
    for index in 0..=end {
        if index != 0 {
            while pointer < characters.len() && !word_delimiter(characters.get(pointer).copied()) {
                pointer += 1;
            }
            if pointer == characters.len() {
                break;
            }
            pointer += 1;
        }
        let slice_start = pointer;
        let slice_end = pointer + needle.len();
        if slice_end <= upper.len()
            && upper[slice_start..slice_end] == *needle
            && (slice_end == upper.len() || word_delimiter(characters.get(slice_end).copied()))
        {
            return slice_start as i32;
        }
    }
    -1
}

fn replace_words(text: &str, synonym: &str, replacement: &str) -> String {
    let mut text = text.to_string();
    let mut found = word_index(&text, synonym, 0);
    while found >= 0 {
        let mut prior = word_index(&text, replacement, 0);
        while prior >= 0 && !(prior <= found && found < prior + replacement.len() as i32) {
            prior = word_index(&text, replacement, prior as usize + 1);
        }
        if prior < 0 {
            let tail = text[(found as usize) + synonym.len()..].to_string();
            text = format!("{}{replacement}{tail}", &text[..found as usize]);
        }
        found = word_index(&text, synonym, found as usize + replacement.len());
    }
    text
}

fn white_space(byte: u8) -> bool {
    !((65..=90).contains(&byte)
        || (97..=122).contains(&byte)
        || (48..=57).contains(&byte)
        || "()?:'/,.[]-_+=".contains(byte as char))
}

pub fn unify_white_spaces(input: &str) -> String {
    let text = byte_cstring(input);
    let mut bytes = text.as_bytes().to_vec();
    bytes.push(0);
    unify_white_spaces_in_place(&mut bytes);
    read_message(&bytes)
}

pub fn unify_white_spaces_in_place(bytes: &mut [u8]) {
    fn at(bytes: &[u8], index: usize) -> u8 {
        if index >= bytes.len() {
            panic!("bot chat byte exceeds allocation");
        }
        bytes[index]
    }
    let mut pointer = 0usize;
    let mut old = 0usize;
    while at(bytes, pointer) != 0 {
        while at(bytes, pointer) != 0 && white_space(at(bytes, pointer)) {
            pointer += 1;
        }
        if pointer > old {
            if old > 0 && at(bytes, pointer) != 0 {
                bytes[old] = 32;
                old += 1;
            }
            if pointer > old {
                let mut end = pointer;
                while at(bytes, end) != 0 {
                    end += 1;
                }
                let length = end + 1 - pointer;
                bytes.copy_within(pointer..pointer + length, old);
            }
        }
        while at(bytes, pointer) != 0 && !white_space(at(bytes, pointer)) {
            pointer += 1;
        }
        old = pointer;
    }
}

fn remove_tildes(text: &str) -> String {
    text.chars().filter(|&character| character != '~').collect()
}

// ---------------------------------------------------------------------------
// Persistent state views over bot memory
// ---------------------------------------------------------------------------

type SharedMemory = Rc<RefCell<BotMemory<'static>>>;

struct ChatState {
    memory: SharedMemory,
    allocation: BotMemoryAllocation,
    revision: i64,
}

impl ChatState {
    fn new(memory: SharedMemory, allocation: BotMemoryAllocation) -> ChatState {
        ChatState {
            memory,
            allocation,
            revision: 0,
        }
    }
    fn gender(&self) -> i32 {
        read_i32(&self.memory.borrow(), self.allocation, 0)
    }
    fn set_gender(&self, value: i32) {
        write_i32(&mut self.memory.borrow_mut(), self.allocation, 0, value);
    }
    fn client(&self) -> i32 {
        read_i32(&self.memory.borrow(), self.allocation, 4)
    }
    fn set_client(&self, value: i32) {
        write_i32(&mut self.memory.borrow_mut(), self.allocation, 4, value);
    }
    fn name(&self) -> String {
        read_message(&self.memory.borrow().bytes(self.allocation)[8..40])
    }
    fn set_name(&self, value: &str) {
        copy_chat_text(&mut self.memory.borrow_mut(), self.allocation, 8, value, 32);
    }
    fn message_write(&self, offset: usize, byte: u8) {
        let mut bytes = self.memory.borrow_mut();
        bytes.bytes_mut(self.allocation)[40 + offset] = byte;
    }

    fn message_write_message(&self, offset: usize, text: &str) {
        if text.len() >= CHAT_MESSAGE_SIZE - offset {
            panic!("chat capture exceeds the source 256-byte buffer");
        }
        let mut bytes = self.memory.borrow_mut();
        bytes.bytes_mut(self.allocation)[40 + offset..40 + offset + text.len()]
            .copy_from_slice(text.as_bytes());
        bytes.bytes_mut(self.allocation)[40 + offset + text.len()] = 0;
    }

    fn message_bytes(&self) -> Vec<u8> {
        self.memory.borrow().bytes(self.allocation)[40..296].to_vec()
    }
    fn set_message_bytes(&self, bytes: &[u8]) {
        self.memory.borrow_mut().bytes_mut(self.allocation)[40..40 + bytes.len()]
            .copy_from_slice(bytes);
    }
    fn handle(&self) -> i32 {
        read_i32(&self.memory.borrow(), self.allocation, 296)
    }
    fn set_handle(&self, value: i32) {
        write_i32(&mut self.memory.borrow_mut(), self.allocation, 296, value);
    }
    fn console_word(&self, offset: usize) -> u32 {
        read_u32(&self.memory.borrow(), self.allocation, offset)
    }
    fn set_console_word(&self, offset: usize, value: u32) {
        write_u32(
            &mut self.memory.borrow_mut(),
            self.allocation,
            offset,
            value,
        );
    }
    fn num_console_messages(&self) -> i32 {
        read_i32(&self.memory.borrow(), self.allocation, 308)
    }
    fn set_num_console_messages(&self, value: i32) {
        write_i32(&mut self.memory.borrow_mut(), self.allocation, 308, value);
    }
}

struct CachedChat {
    memory: SharedMemory,
    allocation: BotMemoryAllocation,
}

impl CachedChat {
    fn new(memory: SharedMemory, allocation: BotMemoryAllocation) -> CachedChat {
        CachedChat { memory, allocation }
    }
    fn chat_word(&self) -> u32 {
        read_u32(&self.memory.borrow(), self.allocation, 0)
    }
    fn set_chat_word(&self, value: u32) {
        write_u32(&mut self.memory.borrow_mut(), self.allocation, 0, value);
    }
    fn path(&self) -> String {
        read_message(&self.memory.borrow().bytes(self.allocation)[4..68])
    }
    fn set_path(&self, value: &str) {
        write_message(&mut self.memory.borrow_mut(), self.allocation, 4, 64, value);
    }
    fn name(&self) -> String {
        read_message(&self.memory.borrow().bytes(self.allocation)[68..132])
    }
    fn set_name(&self, value: &str) {
        write_message(
            &mut self.memory.borrow_mut(),
            self.allocation,
            68,
            64,
            value,
        );
    }
}

struct ConsoleMessageCell {
    memory: SharedMemory,
    allocation: BotMemoryAllocation,
    offset: usize,
    #[allow(dead_code)]
    pointer: u32,
}

impl ConsoleMessageCell {
    fn new(
        memory: SharedMemory,
        allocation: BotMemoryAllocation,
        offset: usize,
        pointer: u32,
    ) -> ConsoleMessageCell {
        ConsoleMessageCell {
            memory,
            allocation,
            offset,
            pointer,
        }
    }
    fn handle(&self) -> i32 {
        read_i32(&self.memory.borrow(), self.allocation, self.offset)
    }
    fn set_handle(&self, value: i32) {
        write_i32(
            &mut self.memory.borrow_mut(),
            self.allocation,
            self.offset,
            value,
        );
    }
    fn time(&self) -> f32 {
        read_f32(&self.memory.borrow(), self.allocation, self.offset + 4)
    }
    fn set_time(&self, value: f32) {
        write_f32(
            &mut self.memory.borrow_mut(),
            self.allocation,
            self.offset + 4,
            value,
        );
    }
    fn type_(&self) -> i32 {
        read_i32(&self.memory.borrow(), self.allocation, self.offset + 8)
    }
    fn set_type(&self, value: i32) {
        write_i32(
            &mut self.memory.borrow_mut(),
            self.allocation,
            self.offset + 8,
            value,
        );
    }
    fn message(&self) -> String {
        read_message(
            &self.memory.borrow().bytes(self.allocation)[self.offset + 12..self.offset + 268],
        )
    }
    fn set_message(&self, value: &str) {
        copy_chat_text(
            &mut self.memory.borrow_mut(),
            self.allocation,
            self.offset + 12,
            value,
            CHAT_MESSAGE_SIZE,
        );
    }
    fn link(&self, offset: usize) -> u32 {
        read_u32(&self.memory.borrow(), self.allocation, self.offset + offset)
    }
    fn set_link(&self, offset: usize, value: u32) {
        write_u32(
            &mut self.memory.borrow_mut(),
            self.allocation,
            self.offset + offset,
            value,
        );
    }
    fn snapshot(&self) -> ConsoleChatMessage {
        ConsoleChatMessage {
            handle: self.handle(),
            time: self.time(),
            type_: self.type_(),
            message: self.message(),
        }
    }
}

fn read_i32(memory: &BotMemory, allocation: BotMemoryAllocation, offset: usize) -> i32 {
    i32::from_le_bytes(
        memory.bytes(allocation)[offset..offset + 4]
            .try_into()
            .unwrap(),
    )
}

fn write_i32(memory: &mut BotMemory, allocation: BotMemoryAllocation, offset: usize, value: i32) {
    memory.bytes_mut(allocation)[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
}

fn read_u32(memory: &BotMemory, allocation: BotMemoryAllocation, offset: usize) -> u32 {
    u32::from_le_bytes(
        memory.bytes(allocation)[offset..offset + 4]
            .try_into()
            .unwrap(),
    )
}

fn write_u32(memory: &mut BotMemory, allocation: BotMemoryAllocation, offset: usize, value: u32) {
    memory.bytes_mut(allocation)[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
}

fn read_f32(memory: &BotMemory, allocation: BotMemoryAllocation, offset: usize) -> f32 {
    f32::from_le_bytes(
        memory.bytes(allocation)[offset..offset + 4]
            .try_into()
            .unwrap(),
    )
}

fn write_f32(memory: &mut BotMemory, allocation: BotMemoryAllocation, offset: usize, value: f32) {
    memory.bytes_mut(allocation)[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
}

fn copy_chat_text(
    memory: &mut BotMemory,
    allocation: BotMemoryAllocation,
    offset: usize,
    text: &str,
    count: usize,
) {
    {
        let bytes = memory.bytes_mut(allocation);
        let destination = &mut bytes[offset..offset + count];
        let copied = text.len().min(count);
        destination[..copied].copy_from_slice(&text.as_bytes()[..copied]);
        for slot in &mut destination[copied..] {
            *slot = 0;
        }
    }
}

fn write_message(
    memory: &mut BotMemory,
    allocation: BotMemoryAllocation,
    offset: usize,
    size: usize,
    text: &str,
) {
    if text.len() >= size {
        panic!("expanded chat exceeds the source 256-byte buffer");
    }
    let bytes = memory.bytes_mut(allocation);
    bytes[offset..offset + text.len()].copy_from_slice(text.as_bytes());
    bytes[offset + text.len()] = 0;
}

// ---------------------------------------------------------------------------
// BotChatLibrary
// ---------------------------------------------------------------------------

pub struct BotChatLibrary<'a> {
    sources: Rc<RefCell<BotScriptSources>>,
    host: Rc<dyn BotChatHost>,
    options: BotChatOptions<'a>,
    memory: SharedMemory,
    cache: Vec<Option<CachedChat>>,
    setup_revision: i64,
    states: Vec<Option<ChatState>>,
    issues: RefCell<Vec<ChatDiagnostic>>,
    synonyms: Vec<SynonymGroup>,
    randoms: Vec<RandomChatList>,
    synonyms_allocation: Option<BotMemoryAllocation>,
    randoms_allocation: Option<BotMemoryAllocation>,
    matches: Option<ChatMatchTemplate>,
    replies: Option<ChatReply>,
    console_heap: Option<BotMemoryAllocation>,
    last_data_allocation: Option<BotMemoryAllocation>,
    free_console_messages: Option<u32>,
    console_cells: HashMap<u32, ConsoleMessageCell>,
    initial_chats: HashMap<u32, ChatInitial>,
}

impl<'a> BotChatLibrary<'a> {
    pub fn new(
        sources: Rc<RefCell<BotScriptSources>>,
        host: Rc<dyn BotChatHost>,
        options: BotChatOptions<'a>,
    ) -> BotChatLibrary<'a> {
        BotChatLibrary {
            sources,
            host,
            options,
            memory: Rc::new(RefCell::new(BotMemory::new(BotMemoryOptions {
                host: None,
                debug: None,
            }))),
            cache: (0..64).map(|_| None).collect(),
            setup_revision: 0,
            states: (0..65).map(|_| None).collect(),
            issues: RefCell::new(Vec::new()),
            synonyms: Vec::new(),
            randoms: Vec::new(),
            synonyms_allocation: None,
            randoms_allocation: None,
            matches: None,
            replies: None,
            console_heap: None,
            last_data_allocation: None,
            free_console_messages: None,
            console_cells: HashMap::new(),
            initial_chats: HashMap::new(),
        }
    }

    pub fn diagnostics(&self) -> Vec<ChatDiagnostic> {
        self.issues.borrow().clone()
    }

    pub fn configuration_counts(&self) -> ChatConfigurationCounts {
        let mut matches = 0;
        let mut current = self.matches.clone();
        while let Some(template) = current {
            matches += 1;
            current = template.next();
        }
        let mut replies = 0;
        let mut current = self.replies.clone();
        while let Some(reply) = current {
            replies += 1;
            current = reply.next();
        }
        ChatConfigurationCounts {
            synonyms: self.synonyms.len(),
            random_lists: self.randoms.len(),
            matches,
            replies,
        }
    }

    fn report(
        &self,
        severity: &str,
        code: &str,
        message: &str,
        source: &str,
        location: Option<(String, i32, i32)>,
    ) {
        let issue = ChatDiagnostic {
            severity: severity.to_string(),
            code: code.to_string(),
            source: source.to_string(),
            message: message.to_string(),
            location,
        };
        let mut issues = self.issues.borrow_mut();
        if issues.len() >= MAXIMUM_CHAT_ISSUES {
            issues.remove(0);
        }
        issues.push(issue.clone());
        drop(issues);
        self.host.report(&issue);
    }

    fn time(&self) -> f64 {
        let time = f(self.host.time());
        if !time.is_finite() {
            panic!("chat time must be finite float32");
        }
        time
    }

    fn state_index(&self, handle: usize) -> Option<usize> {
        if handle == 0 || handle > 64 {
            return None;
        }
        Some(handle)
    }

    fn require_state(&mut self, handle: usize) -> bool {
        match self.state_index(handle) {
            None => {
                self.report(
                    "fatal",
                    "invalid-handle",
                    &format!("chat state handle {handle} out of range"),
                    "",
                    None,
                );
                false
            }
            Some(index) => {
                if self.states[index].is_none() {
                    self.report(
                        "fatal",
                        "invalid-handle",
                        &format!("invalid chat state {handle}"),
                        "",
                        None,
                    );
                    false
                } else {
                    true
                }
            }
        }
    }

    pub fn allocate(&mut self) -> usize {
        for handle in 1..=64usize {
            if self.states[handle].is_none() {
                let allocation = self
                    .memory
                    .borrow_mut()
                    .allocate(CHAT_STATE_BYTES, BlockKind::Heap, true, None)
                    .expect("chat state allocation");
                self.states[handle] = Some(ChatState::new(Rc::clone(&self.memory), allocation));
                return handle;
            }
        }
        0
    }

    pub fn free(&mut self, handle: usize) {
        if !self.require_state(handle) {
            return;
        }
        let index = self.state_index(handle).expect("handle");
        let reload = self
            .options
            .reload_characters
            .as_ref()
            .map(|flag| flag())
            .unwrap_or(false);
        if reload {
            self.free_chat_file(handle);
        }
        while let Some(message) = self.first_console(handle) {
            if message.handle == 0 {
                break;
            }
            self.remove_console_message(handle, message.handle);
        }
        let allocation = self.states[index].as_ref().expect("state").allocation;
        self.memory
            .borrow_mut()
            .free(Some(allocation))
            .expect("chat state allocation");
        if let Some(state) = self.states[index].as_mut() {
            state.revision += 1;
        }
        self.states[index] = None;
    }

    pub fn free_chat_file(&mut self, handle: usize) {
        if !self.require_state(handle) {
            return;
        }
        let index = self.state_index(handle).expect("handle");
        let word = self.states[index]
            .as_ref()
            .expect("state")
            .console_word(312);
        if word != 0 {
            let chat = self.initial_chats.remove(&word);
            if let Some(chat) = chat {
                self.memory
                    .borrow_mut()
                    .free(Some(chat_allocation(&chat)))
                    .expect("initial chat");
            }
        }
        self.states[index]
            .as_ref()
            .expect("state")
            .set_console_word(312, 0);
        if let Some(state) = self.states[index].as_mut() {
            state.revision += 1;
        }
    }

    pub fn num_console_messages(&mut self, handle: usize) -> i32 {
        match self
            .state_index(handle)
            .and_then(|index| self.states[index].as_ref())
        {
            Some(state) => state.num_console_messages(),
            None => 0,
        }
    }

    pub fn next_console_message(&mut self, handle: usize) -> Option<ConsoleChatMessage> {
        self.first_console_snapshot(handle)
    }

    fn first_console(&mut self, handle: usize) -> Option<ConsoleMessageCellView> {
        if !self.require_state(handle) {
            return None;
        }
        let index = self.state_index(handle).expect("handle");
        let word = self.states[index]
            .as_ref()
            .expect("state")
            .console_word(300);
        if word == 0 {
            return None;
        }
        let cell = self.console_cells.get(&word)?;
        Some(ConsoleMessageCellView {
            pointer: word,
            handle: cell.handle(),
            next: cell.link(272),
            prev: cell.link(268),
        })
    }

    fn first_console_snapshot(&mut self, handle: usize) -> Option<ConsoleChatMessage> {
        match self
            .state_index(handle)
            .and_then(|index| self.states[index].as_ref())
        {
            None => None,
            Some(_) => {
                let index = self.state_index(handle).expect("handle");
                let word = self.states[index]
                    .as_ref()
                    .expect("state")
                    .console_word(300);
                if word == 0 {
                    return None;
                }
                let cell = self.console_cells.get(&word)?;
                Some(cell.snapshot())
            }
        }
    }

    pub fn remove_console_message(&mut self, handle: usize, message_handle: i32) {
        if !self.require_state(handle) {
            return;
        }
        let index = self.state_index(handle).expect("handle");
        let mut cursor = self.states[index]
            .as_ref()
            .expect("state")
            .console_word(300);
        while cursor != 0 {
            let next = self
                .console_cells
                .get(&cursor)
                .expect("console cell")
                .link(272);
            let previous = self
                .console_cells
                .get(&cursor)
                .expect("console cell")
                .link(268);
            let found = self
                .console_cells
                .get(&cursor)
                .expect("console cell")
                .handle()
                == message_handle;
            if found {
                if next != 0 {
                    self.console_cells
                        .get_mut(&next)
                        .expect("console cell")
                        .set_link(268, previous);
                } else {
                    self.states[index]
                        .as_ref()
                        .expect("state")
                        .set_console_word(304, previous);
                }
                if previous != 0 {
                    self.console_cells
                        .get_mut(&previous)
                        .expect("console cell")
                        .set_link(272, next);
                } else {
                    self.states[index]
                        .as_ref()
                        .expect("state")
                        .set_console_word(300, next);
                }
                self.release_console_cell(cursor);
                let count = self.states[index]
                    .as_ref()
                    .expect("state")
                    .num_console_messages();
                self.states[index]
                    .as_ref()
                    .expect("state")
                    .set_num_console_messages(count - 1);
                break;
            }
            cursor = next;
        }
    }

    fn release_console_cell(&mut self, pointer: u32) {
        if let Some(previous_free) = self.free_console_messages {
            self.console_cells
                .get_mut(&previous_free)
                .expect("console cell")
                .set_link(268, pointer);
        }
        let cell = self.console_cells.get_mut(&pointer).expect("console cell");
        cell.set_link(268, 0);
        cell.set_link(272, self.free_console_messages.unwrap_or(0));
        self.free_console_messages = Some(pointer);
    }

    pub fn queue_console_message(&mut self, handle: usize, type_: i32, input: &ChatTextSource<'_>) {
        if !self.require_state(handle) {
            return;
        }
        let index = self.state_index(handle).expect("handle");
        let Some(free) = self.free_console_messages else {
            self.report(
                "error",
                "message-heap-full",
                "empty console message heap",
                "",
                None,
            );
            return;
        };
        self.free_console_messages = {
            let next = self
                .console_cells
                .get(&free)
                .expect("console cell")
                .link(272);
            if next != 0 {
                self.console_cells
                    .get_mut(&next)
                    .expect("console cell")
                    .set_link(268, 0);
            }
            if next == 0 {
                None
            } else {
                Some(next)
            }
        };
        let mut state_handle = self.states[index].as_ref().expect("state").handle() + 1;
        if state_handle <= 0 || state_handle > 8192 {
            state_handle = 1;
        }
        self.states[index]
            .as_ref()
            .expect("state")
            .set_handle(state_handle);
        let time = self.time();
        let cell = self.console_cells.get_mut(&free).expect("console cell");
        cell.set_handle(state_handle);
        cell.set_time(time as f32);
        cell.set_type(type_);
        cell.set_message(&bounded_chat_text(input, CHAT_MESSAGE_SIZE));
        cell.set_link(272, 0);
        let previous = self.states[index]
            .as_ref()
            .expect("state")
            .console_word(304);
        if previous != 0 {
            self.console_cells
                .get_mut(&previous)
                .expect("console cell")
                .set_link(272, free);
            self.console_cells
                .get_mut(&free)
                .expect("console cell")
                .set_link(268, previous);
            self.states[index]
                .as_ref()
                .expect("state")
                .set_console_word(304, free);
        } else {
            self.states[index]
                .as_ref()
                .expect("state")
                .set_console_word(304, free);
            self.states[index]
                .as_ref()
                .expect("state")
                .set_console_word(300, free);
            self.console_cells
                .get_mut(&free)
                .expect("console cell")
                .set_link(268, 0);
        }
        let count = self.states[index]
            .as_ref()
            .expect("state")
            .num_console_messages();
        self.states[index]
            .as_ref()
            .expect("state")
            .set_num_console_messages(count + 1);
    }

    pub fn set_name(&mut self, handle: usize, name: &ChatTextSource<'_>, client: Option<i32>) {
        if !self.require_state(handle) {
            return;
        }
        let index = self.state_index(handle).expect("handle");
        if let Some(client) = client {
            self.states[index]
                .as_ref()
                .expect("state")
                .set_client(client);
        }
        self.states[index].as_ref().expect("state").set_name("");
        let bounded = bounded_chat_text(name, 32);
        self.states[index]
            .as_ref()
            .expect("state")
            .set_name(&bounded[..bounded.len().min(31)]);
    }

    pub fn set_gender(&mut self, handle: usize, gender: i32) {
        if !self.require_state(handle) {
            return;
        }
        let index = self.state_index(handle).expect("handle");
        self.states[index]
            .as_ref()
            .expect("state")
            .set_gender(if gender == 1 || gender == 2 {
                gender
            } else {
                0
            });
    }

    pub fn chat_length(&mut self, handle: usize) -> usize {
        match self
            .state_index(handle)
            .and_then(|index| self.states[index].as_ref())
        {
            None => 0,
            Some(state) => read_message(&state.message_bytes()).len(),
        }
    }

    pub fn get_chat_message(&mut self, handle: usize, size: usize) -> String {
        let mut result = String::new();
        if !self.require_state(handle) {
            return result;
        }
        let index = self.state_index(handle).expect("handle");
        let state = self.states[index].as_ref().expect("state");
        let mut bytes = state.message_bytes();
        let cleaned = remove_tildes(&read_message(&bytes));
        bytes[..cleaned.len()].copy_from_slice(cleaned.as_bytes());
        bytes[cleaned.len()] = 0;
        state.set_message_bytes(&bytes);
        let text = read_message(&bytes);
        if size < 1 {
            panic!("chat output size must be positive");
        }
        result = text[..text.len().min(size - 1)].to_string();
        let mut bytes = state.message_bytes();
        bytes[0] = 0;
        state.set_message_bytes(&bytes);
        result
    }

    pub fn enter_chat(
        &mut self,
        handle: usize,
        client_to: i32,
        send_to: i32,
        source_client: Option<usize>,
    ) {
        if !self.require_state(handle) {
            return;
        }
        let index = self.state_index(handle).expect("handle");
        let message = {
            let state = self.states[index].as_ref().expect("state");
            let mut bytes = state.message_bytes();
            if read_message(&bytes).is_empty() {
                return;
            }
            let cleaned = remove_tildes(&read_message(&bytes));
            bytes[..cleaned.len()].copy_from_slice(cleaned.as_bytes());
            bytes[cleaned.len()] = 0;
            state.set_message_bytes(&bytes);
            read_message(&bytes)
        };
        if self
            .options
            .test_initial_chats
            .as_ref()
            .map(|flag| flag())
            .unwrap_or(false)
        {
            self.report("info", "test-output", &message, "", None);
        } else {
            let command = if send_to == CHAT_DESTINATION_TEAM {
                format!("say_team {message}")
            } else if send_to == CHAT_DESTINATION_TELL {
                format!("tell {client_to} {message}")
            } else {
                format!("say {message}")
            };
            let client = match source_client {
                Some(client) => client,
                None => {
                    let state = self.states[index].as_ref().expect("state");
                    state.client() as usize
                }
            };
            finish_calls(self.host.client_command(client, &command));
        }
        let state = self.states[index].as_ref().expect("state");
        let mut bytes = state.message_bytes();
        bytes[0] = 0;
        state.set_message_bytes(&bytes);
    }

    fn open_reader(
        &mut self,
        path: &str,
    ) -> Option<
        ScriptSourceReader<'static, crate::behavior::library::script_sources::BotScriptResolver>,
    > {
        let source = self.sources.borrow_mut().resolve_root(path)?;
        let options = PreprocessorOptions::new();
        Some(
            self.sources
                .borrow()
                .open_reader(source, options)
                .expect("chat config reader"),
        )
    }

    fn build_parser<'p>(
        &self,
        reader: &'p mut ScriptSourceReader<
            'static,
            crate::behavior::library::script_sources::BotScriptResolver,
        >,
        path: &str,
        storage: &ChatDataMemory,
    ) -> ChatDataParser<'p, crate::behavior::library::script_sources::BotScriptResolver> {
        fn ignore_diagnostic(_issue: &ScriptDiagnostic) {}
        let graph = crate::behavior::library::chat_data::ChatGraphMemory::with_shared(Rc::clone(
            &self.memory,
        ));
        ChatDataParser::with_memory(
            reader,
            path,
            Some(&ignore_diagnostic),
            storage.clone(),
            graph,
        )
    }

    pub fn setup(&mut self) {
        self.setup_revision += 1;
        let start = self
            .options
            .debug_milliseconds
            .as_ref()
            .map(|clock| clock());
        let synonym_file = self
            .options
            .synonym_file
            .as_deref()
            .unwrap_or("syn.c")
            .to_string();
        let groups = self.load_data(&synonym_file, &mut |parser| parser.synonyms(), true);
        if let Some(groups) = groups {
            self.synonyms = groups;
            self.synonyms_allocation = if self.synonyms.is_empty() {
                None
            } else {
                self.last_data_allocation
            };
        }
        let random_file = self
            .options
            .random_file
            .as_deref()
            .unwrap_or("rnd.c")
            .to_string();
        let lists = self.load_data(&random_file, &mut |parser| parser.randoms(), true);
        if let Some(lists) = lists {
            self.randoms = lists;
            self.randoms_allocation = if self.randoms.is_empty() {
                None
            } else {
                self.last_data_allocation
            };
        }
        let match_file = self
            .options
            .match_file
            .as_deref()
            .unwrap_or("match.c")
            .to_string();
        if let Some(head) =
            self.load_data(&match_file, &mut |parser| parser.match_templates(), false)
        {
            self.matches = head;
        }
        let no_chat = self
            .options
            .no_chat
            .as_ref()
            .map(|flag| flag())
            .unwrap_or(false);
        if !no_chat {
            let reply_file = self
                .options
                .reply_file
                .as_deref()
                .unwrap_or("rchat.c")
                .to_string();
            if let Some(head) =
                self.load_data(&reply_file, &mut |parser| parser.reply_chats(), false)
            {
                self.replies = head;
                let developer = self
                    .options
                    .developer
                    .as_ref()
                    .map(|flag| flag())
                    .unwrap_or(false);
                if developer {
                    self.check_integrity(&self.all_reply_messages());
                }
                if self.replies.is_none() {
                    self.report("info", "empty-replies", "no rchats", "", None);
                }
            }
        }
        if let Some(heap) = self.console_heap.take() {
            self.memory
                .borrow_mut()
                .free(Some(heap))
                .expect("console heap");
        }
        let max_messages = self.options.max_messages.unwrap_or(1024.0);
        let count = max_messages.trunc() as i64;
        if !(2..=0x7fffffff).contains(&count) {
            panic!("InitConsoleMessageHeap: max_messages must truncate to at least 2 within the source int32 range");
        }
        let heap = self
            .memory
            .borrow_mut()
            .allocate(
                count as usize * CONSOLE_MESSAGE_BYTES,
                BlockKind::Hunk,
                true,
                None,
            )
            .expect("console message heap");
        self.console_heap = Some(heap);
        let mut previous: Option<u32> = None;
        let mut first: Option<u32> = None;
        for index in 0..count as usize {
            let pointer = (self.console_cells.len() + 1) as u32;
            let cell = ConsoleMessageCell::new(
                Rc::clone(&self.memory),
                heap,
                index * CONSOLE_MESSAGE_BYTES,
                pointer,
            );
            cell.set_link(268, previous.unwrap_or(0));
            match previous {
                None => first = Some(pointer),
                Some(prior) => {
                    self.console_cells
                        .get_mut(&prior)
                        .expect("console cell")
                        .set_link(272, pointer);
                }
            }
            previous = Some(pointer);
            self.console_cells.insert(pointer, cell);
        }
        self.free_console_messages = first;
        if let (Some(start), Some(clock)) = (start, self.options.debug_milliseconds.as_ref()) {
            let elapsed = (clock() - start) as i64;
            self.report(
                "info",
                "loaded",
                &format!("setup chat AI {elapsed} msec"),
                "",
                None,
            );
        }
    }

    pub fn load_chat_file(
        &mut self,
        handle: usize,
        path: &ChatTextSource<'_>,
        name: &ChatTextSource<'_>,
    ) -> bool {
        if !self.require_state(handle) {
            return false;
        }
        let index = self.state_index(handle).expect("handle");
        self.free_chat_file(handle);
        let revision = self.states[index].as_ref().expect("state").revision;
        let reload = self
            .options
            .reload_characters
            .as_ref()
            .map(|flag| flag())
            .unwrap_or(false);
        let mut available = 0usize;
        if !reload {
            available = usize::MAX;
            for cached_index in 0..64 {
                match self.cache.get(cached_index) {
                    Some(Some(cached)) => {
                        if !chat_text_equals(&cached.path(), Some(path), true) {
                            continue;
                        }
                        if chat_text_equals(&cached.name(), Some(name), true) {
                            let word = self.cache[cached_index]
                                .as_ref()
                                .expect("cache")
                                .chat_word();
                            self.states[index]
                                .as_ref()
                                .expect("state")
                                .set_console_word(312, word);
                            return true;
                        }
                    }
                    _ => {
                        if available == usize::MAX {
                            available = cached_index;
                        }
                    }
                }
            }
            if available == usize::MAX {
                let chat_name = chat_text(name);
                let filename = chat_text(path);
                self.report(
                    "fatal",
                    "cache-full",
                    &format!(
                        "ichatdata table full; couldn't load chat {chat_name} from {filename}"
                    ),
                    &filename,
                    None,
                );
                return false;
            }
        }
        let start = self
            .options
            .debug_milliseconds
            .as_ref()
            .map(|clock| clock());
        let mut chat: Option<ChatInitial> = None;
        let mut size = 0usize;
        for pass in 0..2 {
            let storage = ChatDataMemory::new();
            let allocation = if pass > 0 && size > 0 {
                Some(
                    self.memory
                        .borrow_mut()
                        .allocate(size, BlockKind::Heap, true, None)
                        .expect("initial chat allocation"),
                )
            } else {
                None
            };
            let chat_path = chat_text(path);
            let mut reader = match self.open_reader(&chat_path) {
                Some(reader) => reader,
                None => {
                    let filename = chat_path;
                    self.report(
                        "error",
                        "load-error",
                        &format!("counldn't load {filename}"),
                        &filename,
                        None,
                    );
                    let chat_name = chat_text(name);
                    self.report(
                        "fatal",
                        "load-error",
                        &format!("couldn't load chat {chat_name} from {filename}"),
                        &filename,
                        None,
                    );
                    self.states[index]
                        .as_ref()
                        .expect("state")
                        .set_console_word(312, 0);
                    return false;
                }
            };
            let mut parser = self.build_parser(&mut reader, &chat_path, &storage);
            let parsed = match &allocation {
                Some(allocation) => {
                    let chat_root = ChatInitial::with_pointer(
                        Rc::clone(&self.memory),
                        *allocation,
                        (self.initial_chats.len() + 1) as u32,
                    );
                    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        parser.initial_stored(name, pass != 0, &chat_root)
                    }));
                    match result {
                        Ok(result) => match result {
                            Ok(()) => Some(chat_root),
                            Err(message) => {
                                if let Some(not_found) = message.strip_prefix("couldn't find chat ")
                                {
                                    let filename = chat_text(path);
                                    self.report(
                                        "error",
                                        "load-error",
                                        &format!("couldn't find chat {not_found} in {filename}"),
                                        &filename,
                                        None,
                                    );
                                }
                                parser.dispose();
                                let chat_name = chat_text(name);
                                let filename = chat_text(path);
                                self.report(
                                    "fatal",
                                    "load-error",
                                    &format!("couldn't load chat {chat_name} from {filename}"),
                                    &filename,
                                    None,
                                );
                                self.states[index]
                                    .as_ref()
                                    .expect("state")
                                    .set_console_word(312, 0);
                                return false;
                            }
                        },
                        Err(caught) => {
                            let failed = parser.last_failure().is_some();
                            parser.dispose();
                            if failed {
                                let chat_name = chat_text(name);
                                let filename = chat_text(path);
                                self.report(
                                    "fatal",
                                    "load-error",
                                    &format!("couldn't load chat {chat_name} from {filename}"),
                                    &filename,
                                    None,
                                );
                                self.states[index]
                                    .as_ref()
                                    .expect("state")
                                    .set_console_word(312, 0);
                                return false;
                            }
                            std::panic::resume_unwind(caught);
                        }
                    }
                }
                None => {
                    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        parser.initial(name, pass != 0)
                    }));
                    match result {
                        Ok(result) => match result {
                            Ok(_) => None,
                            Err(message) => {
                                if let Some(not_found) = message.strip_prefix("couldn't find chat ")
                                {
                                    let filename = chat_text(path);
                                    self.report(
                                        "error",
                                        "load-error",
                                        &format!("couldn't find chat {not_found} in {filename}"),
                                        &filename,
                                        None,
                                    );
                                }
                                parser.dispose();
                                let chat_name = chat_text(name);
                                let filename = chat_text(path);
                                self.report(
                                    "fatal",
                                    "load-error",
                                    &format!("couldn't load chat {chat_name} from {filename}"),
                                    &filename,
                                    None,
                                );
                                self.states[index]
                                    .as_ref()
                                    .expect("state")
                                    .set_console_word(312, 0);
                                return false;
                            }
                        },
                        Err(caught) => {
                            let failed = parser.last_failure().is_some();
                            parser.dispose();
                            if failed {
                                let chat_name = chat_text(name);
                                let filename = chat_text(path);
                                self.report(
                                    "fatal",
                                    "load-error",
                                    &format!("couldn't load chat {chat_name} from {filename}"),
                                    &filename,
                                    None,
                                );
                                self.states[index]
                                    .as_ref()
                                    .expect("state")
                                    .set_console_word(312, 0);
                                return false;
                            }
                            std::panic::resume_unwind(caught);
                        }
                    }
                }
            };
            parser.dispose();
            size = storage.byte_length();
            chat = parsed;
        }
        let Some(chat) = chat else {
            let chat_name = chat_text(name);
            let filename = chat_text(path);
            self.report(
                "fatal",
                "load-error",
                &format!("couldn't load chat {chat_name} from {filename}"),
                &filename,
                None,
            );
            self.states[index]
                .as_ref()
                .expect("state")
                .set_console_word(312, 0);
            return false;
        };
        let chat_name = chat_text(name);
        let filename = chat_text(path);
        self.report(
            "info",
            "loaded",
            &format!("loaded {chat_name} from {filename}"),
            &filename,
            None,
        );
        let developer = self
            .options
            .developer
            .as_ref()
            .map(|flag| flag())
            .unwrap_or(false);
        if developer {
            self.check_integrity(&chat.all_messages());
        }
        if let (Some(start), Some(clock)) = (start, self.options.debug_milliseconds.as_ref()) {
            let elapsed = (clock() - start) as i64;
            self.report(
                "info",
                "loaded",
                &format!("initial chats loaded in {elapsed} msec"),
                "",
                None,
            );
        }
        if let Some(state) = self.states[index].as_ref() {
            if state.revision != revision {
                return false;
            }
        }
        self.initial_chats.insert(chat.pointer(), chat.clone());
        self.states[index]
            .as_ref()
            .expect("state")
            .set_console_word(312, chat.pointer());
        if !reload {
            let cached = CachedChat::new(
                Rc::clone(&self.memory),
                self.memory
                    .borrow_mut()
                    .allocate(CHAT_CACHE_BYTES, BlockKind::Heap, true, None)
                    .expect("chat cache"),
            );
            self.cache[available] = Some(cached);
            self.cache[available]
                .as_ref()
                .expect("cache")
                .set_chat_word(chat.pointer());
            let cached_name = bounded_chat_text(name, 63);
            self.cache[available]
                .as_ref()
                .expect("cache")
                .set_name(&cached_name);
            let cached_path = bounded_chat_text(path, 63);
            self.cache[available]
                .as_ref()
                .expect("cache")
                .set_path(&cached_path);
        }
        true
    }

    fn load_data<T>(
        &mut self,
        path: &str,
        parse: &mut dyn for<'p> FnMut(
            &mut ChatDataParser<'p, crate::behavior::library::script_sources::BotScriptResolver>,
        ) -> T,
        two_pass: bool,
    ) -> Option<T> {
        let passes = if two_pass { 2 } else { 1 };
        let mut value: Option<T> = None;
        let mut size = 0usize;
        for pass in 0..passes {
            let allocation = if pass > 0 && size > 0 {
                Some(
                    self.memory
                        .borrow_mut()
                        .allocate(size, BlockKind::Hunk, true, None)
                        .expect("chat data allocation"),
                )
            } else {
                None
            };
            let storage = ChatDataMemory::new();
            let mut reader = match self.open_reader(path) {
                Some(reader) => reader,
                None => {
                    self.report(
                        "error",
                        "load-error",
                        &format!("counldn't load {path}"),
                        path,
                        None,
                    );
                    return None;
                }
            };
            let mut parser = self.build_parser(&mut reader, path, &storage);
            let parsed =
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| parse(&mut parser)));
            let failed = parser.last_failure().is_some();
            size = storage.byte_length();
            self.last_data_allocation = allocation;
            match parsed {
                Ok(parsed_value) => {
                    parser.dispose();
                    value = Some(parsed_value);
                }
                Err(caught) => {
                    if failed {
                        parser.free_graphs();
                        parser.dispose();
                        self.suppress_graphs();
                        return None;
                    }
                    std::panic::resume_unwind(caught);
                }
            }
        }
        self.report("info", "loaded", &format!("loaded {path}"), path, None);
        value
    }

    fn suppress_graphs(&mut self) {
        self.matches = None;
        self.replies = None;
    }

    fn check_integrity(&self, messages: &[crate::behavior::library::chat_data::ChatMessage]) {
        let mut strings: Vec<BotMemoryAllocation> = Vec::new();
        let mut head: usize = 0;
        let string_at = |pointer: usize, strings: &[BotMemoryAllocation]| -> BotMemoryAllocation {
            match strings.get(pointer - 1) {
                Some(allocation) => *allocation,
                None => panic!("invalid chat integrity string pointer"),
            }
        };
        for message in messages {
            let mut pointer = 0usize;
            let text = message.text.clone();
            while pointer < text.len() {
                let character = text.as_bytes()[pointer] as char;
                pointer += 1;
                if character != CHAT_ESCAPE {
                    continue;
                }
                let kind = text.as_bytes()[pointer] as char;
                if kind != 'v' && kind != 'r' {
                    self.report(
                        "fatal",
                        "integrity-error",
                        &format!(
                            "BotCheckChatMessageIntegrety: message \"{text}\" invalid escape char"
                        ),
                        "",
                        None,
                    );
                    continue;
                }
                pointer += 1;
                let start = pointer;
                while pointer < text.len() && (text.as_bytes()[pointer] as char) != CHAT_ESCAPE {
                    pointer += 1;
                }
                let name = &text[start..pointer];
                if pointer < text.len() {
                    pointer += 1;
                }
                if kind != 'r' {
                    continue;
                }
                if self.random_string(name).is_some() {
                    continue;
                }
                let res = {
                    let mut pointer = head;
                    let mut known = false;
                    while pointer != 0 {
                        let node = string_at(pointer, &strings);
                        let (next, stored) = {
                            let bytes = self.memory.borrow().bytes(node).to_vec();
                            let next = u32::from_le_bytes(bytes[4..8].try_into().unwrap()) as usize;
                            let stored =
                                u32::from_le_bytes(bytes[0..4].try_into().unwrap()) as usize;
                            (next, stored)
                        };
                        let text = read_message(
                            &self.memory.borrow().bytes(string_at(stored, &strings))[8..],
                        );
                        if text == name {
                            known = true;
                            break;
                        }
                        pointer = next;
                    }
                    known
                };
                if res {
                    continue;
                }
                if let Some(write) = self.options.log_write.as_ref() {
                    write(&format!("{name} = {{\"${name}\"}} //MISSING RANDOM\r\n"));
                }
                let allocation = self
                    .memory
                    .borrow_mut()
                    .allocate(8 + name.len() + 1, BlockKind::Heap, true, None)
                    .expect("chat integrity string");
                strings.push(allocation);
                {
                    let mut memory = self.memory.borrow_mut();
                    let bytes = memory.bytes_mut(allocation);
                    bytes[0..4].copy_from_slice(&(strings.len() as u32).to_le_bytes());
                    bytes[8..8 + name.len()].copy_from_slice(name.as_bytes());
                    bytes[8 + name.len()] = 0;
                    bytes[4..8].copy_from_slice(&(head as u32).to_le_bytes());
                }
                head = strings.len();
                self.report(
                    "warning",
                    "missing-random",
                    &format!("missing random string {name}"),
                    "",
                    None,
                );
            }
        }
        let mut pointer = head;
        while pointer != 0 {
            let allocation = string_at(pointer, &strings);
            pointer = {
                let memory = self.memory.borrow();
                u32::from_le_bytes(memory.bytes(allocation)[4..8].try_into().unwrap()) as usize
            };
            self.memory
                .borrow_mut()
                .free(Some(allocation))
                .expect("integrity string");
        }
    }

    pub fn num_initial_chats(&mut self, handle: usize, name: Option<&ChatTextSource<'_>>) -> i32 {
        if !self.require_state(handle) {
            return 0;
        }
        let index = self.state_index(handle).expect("handle");
        let word = self.states[index]
            .as_ref()
            .expect("state")
            .console_word(312);
        if word == 0 {
            return 0;
        }
        let Some(chat) = self.initial_chats.get(&word) else {
            return 0;
        };
        let mut current = chat.first_type();
        while let Some(type_) = current {
            if !chat_text_equals(&type_.name(), name, false) || name.is_none() {
                current = type_.next();
                continue;
            }
            if self
                .options
                .test_initial_chats
                .as_ref()
                .map(|flag| flag())
                .unwrap_or(false)
            {
                let requested = name.map(|source| chat_text(source)).unwrap_or_default();
                self.report(
                    "info",
                    "test-output",
                    &format!("{} has {} chat lines", requested, type_.num_messages()),
                    "",
                    None,
                );
                self.report("info", "test-output", "-------------------", "", None);
            }
            return type_.num_messages();
        }
        0
    }

    pub fn initial_chat(
        &mut self,
        handle: usize,
        name: Option<&ChatTextSource<'_>>,
        context: u32,
        variables: [Option<ChatTextSource<'_>>; 8],
    ) {
        if !self.require_state(handle) {
            return;
        }
        let index = self.state_index(handle).expect("handle");
        let word = self.states[index]
            .as_ref()
            .expect("state")
            .console_word(312);
        if word == 0 {
            return;
        }
        let mut chat = self.initial_chats.get(&word).expect("chat").clone();
        let mut current = chat.first_type();
        let mut found: Option<crate::behavior::library::chat_data::ChatInitialType> = None;
        while let Some(type_) = current {
            if !chat_text_equals(&type_.name(), name, false) {
                current = type_.next();
                continue;
            }
            found = Some(type_);
            break;
        }
        let Some(type_) = found else {
            self.missing_initial_chat(name);
            return;
        };
        let time = self.time();
        let mut eligible = 0usize;
        for message in type_.messages() {
            if message.time() <= time as f32 {
                eligible += 1;
            }
        }
        let mut selected: Option<usize> = None;
        if eligible == 0 {
            let mut begin = true;
            let mut best_time = 0.0f32;
            for (slot, message) in type_.messages().iter().enumerate() {
                if begin || message.time() < best_time {
                    selected = Some(slot);
                    best_time = message.time();
                    begin = false;
                }
            }
        } else {
            let mut adapter = RandomAdapter(self.host.as_ref());
            let mut index = f(source_unit_random(&mut adapter) * eligible as f64).trunc() as i64;
            for (slot, message) in type_.messages().iter().enumerate() {
                if message.time() > self.time() as f32 {
                    continue;
                }
                index -= 1;
                if index < 0 {
                    selected = Some(slot);
                    break;
                }
            }
        }
        let Some(slot) = selected else {
            self.missing_initial_chat(name);
            return;
        };
        let messages = type_.messages();
        if eligible > 0 {
            messages[slot].set_time((self.time() + 20.0) as f32);
        }
        let text = messages[slot].text();
        let mut raw = RawMatch {
            text: String::new(),
            variables: raw_captures(),
        };
        self.append_variables(&mut raw, &variables);
        self.construct(handle, &text, context, &raw, 0, false);
        let _ = &mut chat;
    }

    fn missing_initial_chat(&self, name: Option<&ChatTextSource<'_>>) {
        if self.options.debug_milliseconds.is_none() {
            return;
        }
        let Some(name) = name else {
            panic!("BotInitialChat: DEBUG print reads a null source type string");
        };
        self.report(
            "info",
            "test-output",
            &format!("no chat messages of type {}", chat_text(name)),
            "",
            None,
        );
    }

    fn reply_key(
        &mut self,
        key: &ChatReplyKey,
        handle: usize,
        input: &ChatTextSource<'_>,
        match_: &mut RawMatch,
    ) -> bool {
        let index = self.state_index(handle).expect("handle");
        let state = self.states[index].as_ref().expect("state");
        if (key.flags() & 4) != 0 {
            return string_contains(Some(&chat_text(input)), Some(&state.name()), false) >= 0;
        }
        if (key.flags() & 32) != 0 {
            return string_contains(Some(&key.text()), Some(&state.name()), false) >= 0;
        }
        if (key.flags() & 64) != 0 {
            return state.gender() == CHAT_FEMALE;
        }
        if (key.flags() & 128) != 0 {
            return state.gender() == CHAT_MALE;
        }
        if (key.flags() & 256) != 0 {
            return state.gender() == CHAT_GENDERLESS;
        }
        if (key.flags() & 16) != 0 {
            return strings_match(key.match_(), match_);
        }
        if (key.flags() & 8) != 0 {
            return word_index(&chat_text(input), &key.text(), 0) >= 0;
        }
        false
    }

    pub fn reply_chat(
        &mut self,
        handle: usize,
        input: &ChatTextSource<'_>,
        message_context: u32,
        variable_context: u32,
        variables: [Option<ChatTextSource<'_>>; 8],
    ) -> bool {
        if !self.require_state(handle) {
            return false;
        }
        let message = message_text(&chat_text(input));
        let mut matched = RawMatch {
            text: message.clone(),
            variables: raw_captures(),
        };
        let mut best: Option<(ChatMessage, ChatReply, RawMatch, usize)> = None;
        let mut priority = -1;
        let mut reply_option = self.replies.clone();
        while let Some(reply) = reply_option {
            let mut found = false;
            let mut key = reply.keys();
            while let Some(current) = key {
                let value = self.reply_key(
                    &current,
                    handle,
                    &ChatTextSource::Text(&message),
                    &mut matched,
                );
                let prefix = current.flags() & 3;
                key = current.next();
                if prefix == 1 {
                    if !value {
                        found = false;
                        break;
                    }
                } else if prefix == 2 {
                    if value {
                        found = false;
                        break;
                    }
                } else if value {
                    found = true;
                }
            }
            if !found || reply.priority() <= priority as f32 {
                reply_option = reply.next();
                continue;
            }
            let eligible = reply
                .messages()
                .iter()
                .filter(|line| line.time() <= self.time() as f32)
                .count();
            let mut adapter = RandomAdapter(self.host.as_ref());
            let mut selected = (source_unit_random(&mut adapter) * eligible as f64).trunc() as i64;
            for (slot, line) in reply.messages().iter().enumerate() {
                selected -= 1;
                if selected < 0 {
                    best = Some((
                        ChatMessage {
                            text: line.text(),
                            time: 0.0,
                        },
                        reply.clone(),
                        RawMatch {
                            text: matched.text.clone(),
                            variables: matched.variables,
                        },
                        slot,
                    ));
                    priority = reply.priority().trunc() as i32;
                    break;
                }
            }
            reply_option = reply.next();
        }
        let Some((message, reply, best_match, slot)) = best else {
            return false;
        };
        let mut target = best_match;
        self.append_variables(&mut target, &variables);
        if self
            .options
            .test_reply_chats
            .as_ref()
            .map(|flag| flag())
            .unwrap_or(false)
        {
            for line in reply.messages() {
                self.construct(
                    handle,
                    &line.text(),
                    message_context,
                    &target,
                    variable_context,
                    true,
                );
                let state = self.states[self.state_index(handle).expect("handle")]
                    .as_ref()
                    .expect("state");
                let text = remove_tildes(&read_message(&state.message_bytes()));
                state.message_write_message(0, &text);
                self.report(
                    "info",
                    "test-output",
                    &remove_tildes(&read_message(&state.message_bytes())),
                    "",
                    None,
                );
            }
        } else {
            let messages = reply.messages();
            messages[slot].set_time((self.time() + 20.0) as f32);
            self.construct(
                handle,
                &message.text,
                message_context,
                &target,
                variable_context,
                true,
            );
        }
        true
    }

    fn find_match_into(&self, input: &ChatTextSource<'_>, context: u32) -> Option<RawMatch> {
        let text = bounded_chat_text(input, CHAT_MESSAGE_SIZE - 1);
        let mut trimmed = text.clone();
        while trimmed.as_bytes().last() == Some(&10) {
            trimmed.pop();
        }
        let mut match_ = RawMatch {
            text: trimmed,
            variables: raw_captures(),
        };
        let mut template = self.matches.clone();
        while let Some(current) = template {
            if (current.context() & context) == 0 {
                template = current.next();
                continue;
            }
            for variable in match_.variables.iter_mut() {
                *variable = RawCapture {
                    offset: -1,
                    length: 0,
                };
            }
            if strings_match(current.first(), &mut match_) {
                return Some(match_);
            }
            template = current.next();
        }
        None
    }

    pub fn find_match(&mut self, input: &str, context: u32) -> Option<ChatMatch> {
        let match_ = self.find_match_into(&ChatTextSource::Text(input), context)?;
        let mut converted: ChatCaptures = [
            ChatCapture::Absent,
            ChatCapture::Absent,
            ChatCapture::Absent,
            ChatCapture::Absent,
            ChatCapture::Absent,
            ChatCapture::Absent,
            ChatCapture::Absent,
            ChatCapture::Absent,
        ];
        for (index, capture) in match_.variables.iter().enumerate() {
            if capture.offset >= 0 {
                converted[index] = ChatCapture::Present {
                    offset: capture.offset,
                    length: capture.length,
                };
            }
        }
        let mut template = self.matches.clone();
        while let Some(current) = template {
            if (current.context() & context) == 0 {
                template = current.next();
                continue;
            }
            let mut probe = RawMatch {
                text: match_.text.clone(),
                variables: raw_captures(),
            };
            for variable in probe.variables.iter_mut() {
                *variable = RawCapture {
                    offset: -1,
                    length: 0,
                };
            }
            if strings_match(current.first(), &mut probe) {
                return Some(ChatMatch {
                    text: match_.text,
                    type_: current.type_(),
                    subtype: current.subtype(),
                    variables: converted,
                });
            }
            template = current.next();
        }
        None
    }

    pub fn match_variable(&self, match_: &ChatMatch, index: usize, size: usize) -> String {
        if index >= 8 {
            self.report(
                "fatal",
                "invalid-variable",
                "BotMatchVariable: variable out of range",
                "",
                None,
            );
            return String::new();
        }
        let capture = match_.variables[index];
        let (offset, length) = match capture {
            ChatCapture::Absent => (-1, 0),
            ChatCapture::Present { offset, length } => (offset, length),
        };
        if offset < 0 {
            return String::new();
        }
        let mut size = size;
        if length as usize <= size {
            size = length as usize + 1;
        }
        if size < 1 {
            panic!("invalid match variable buffer size");
        }
        let from = offset as usize;
        let to = (from + size - 1).min(match_.text.len());
        byte_cstring(&match_.text[from..to])
    }

    pub fn replace_synonyms(&self, input: &str, context: u32) -> String {
        let mut text = byte_cstring(input);
        for group in &self.synonyms {
            if (group.context & context) == 0 {
                continue;
            }
            if group.entries.is_empty() {
                continue;
            }
            let replacement = group.entries[0].text.clone();
            for entry in group.entries.iter().skip(1) {
                text = replace_words(&text, &entry.text, &replacement);
            }
        }
        text
    }

    pub fn replace_synonyms_in_place(&self, bytes: &mut [u8], context: u32) {
        for group in &self.synonyms {
            if (group.context & context) == 0 {
                continue;
            }
            if group.entries.is_empty() {
                continue;
            }
            let replacement = group.entries[0].text.clone();
            for entry in group.entries.iter().skip(1) {
                let current = read_message(bytes);
                let replaced = replace_words(&current, &entry.text, &replacement);
                if replaced.len() >= bytes.len() {
                    panic!("expanded chat exceeds the source 256-byte buffer");
                }
                bytes[..replaced.len()].copy_from_slice(replaced.as_bytes());
                bytes[replaced.len()] = 0;
            }
        }
    }

    fn replace_weighted_synonyms(&self, input: &str, context: u32) -> String {
        let mut text = byte_cstring(input);
        for group in &self.synonyms {
            if (group.context & context) == 0 {
                continue;
            }
            let mut adapter = RandomAdapter(self.host.as_ref());
            let weight = f(source_unit_random(&mut adapter) * group.total_weight as f64);
            if weight == 0.0 {
                continue;
            }
            let mut current = 0.0f32;
            let mut found: Option<String> = None;
            for entry in &group.entries {
                current = f(current as f64 + entry.weight as f64) as f32;
                if weight < current as f64 {
                    found = Some(entry.text.clone());
                    break;
                }
            }
            let Some(replacement) = found else {
                continue;
            };
            for entry in &group.entries {
                if entry.text != replacement {
                    text = replace_words(&text, &entry.text, &replacement);
                }
            }
        }
        text
    }

    fn replace_reply_synonyms(&self, input: &str, context: u32) -> String {
        let mut text = byte_cstring(input);
        let mut pointer = 0usize;
        while pointer < text.len() {
            while pointer < text.len() && (text.as_bytes()[pointer] as i8) <= 32 {
                pointer += 1;
            }
            if pointer >= text.len() {
                break;
            }
            let mut replaced = false;
            for group in &self.synonyms {
                if (group.context & context) == 0 {
                    continue;
                }
                if group.entries.is_empty() {
                    continue;
                }
                let replacement = group.entries[0].text.clone();
                for synonym in group.entries.iter().skip(1) {
                    if word_index(&text, &synonym.text, pointer) != pointer as i32 {
                        continue;
                    }
                    if word_index(&text, &replacement, pointer) == pointer as i32 {
                        continue;
                    }
                    text = format!(
                        "{}{replacement}{}",
                        &text[..pointer],
                        &text[pointer + synonym.text.len()..]
                    );
                    replaced = true;
                    break;
                }
                if replaced {
                    break;
                }
            }
            while pointer < text.len() && (text.as_bytes()[pointer] as i8) > 32 {
                pointer += 1;
            }
        }
        text
    }

    fn random_string(&self, name: &str) -> Option<String> {
        for list in &self.randoms {
            if list.name != name {
                continue;
            }
            if list.messages.is_empty() {
                return None;
            }
            let mut adapter = RandomAdapter(self.host.as_ref());
            let index =
                (source_unit_random(&mut adapter) * list.messages.len() as f64).trunc() as usize;
            return Some(list.messages[index.min(list.messages.len() - 1)].clone());
        }
        None
    }

    fn append_variables(&self, match_: &mut RawMatch, variables: &[Option<ChatTextSource<'_>>; 8]) {
        for (index, input) in variables.iter().enumerate() {
            let Some(input) = input else {
                continue;
            };
            let text = chat_text(input);
            let variable = &mut match_.variables[index];
            variable.offset = (match_.text.len() as i8) as i32;
            variable.length = text.len() as i32;
            match_.text = message_text(&format!("{}{}", match_.text, text));
        }
    }

    fn expand(
        &self,
        handle: usize,
        source: &str,
        message_context: u32,
        match_: &RawMatch,
        variable_context: u32,
        reply: bool,
    ) -> bool {
        let Some(index) = self.state_index(handle) else {
            return false;
        };
        let state = self.states[index].as_ref().expect("state");
        let mut pointer = 0usize;
        let mut length = 0usize;
        let mut expanded = false;
        let characters: Vec<char> = source.chars().collect();
        while pointer < characters.len() {
            if characters[pointer] != CHAT_ESCAPE {
                if length >= CHAT_MESSAGE_SIZE - 1 {
                    self.report(
                        "error",
                        "expansion-error",
                        "expanded message exceeds the source buffer",
                        "",
                        None,
                    );
                    return false;
                }
                state.message_write(length, characters[pointer] as u8);
                length += 1;
                pointer += 1;
                continue;
            }
            pointer += 1;
            if pointer >= characters.len() {
                break;
            }
            let kind = characters[pointer];
            if kind != 'v' && kind != 'r' {
                self.report(
                    "fatal",
                    "expansion-error",
                    &format!("BotConstructChat: message \"{source}\" invalid escape char"),
                    "",
                    None,
                );
                continue;
            }
            pointer += 1;
            let start = pointer;
            while pointer < characters.len() && characters[pointer] != CHAT_ESCAPE {
                pointer += 1;
            }
            let key: String = characters[start..pointer].iter().collect();
            if pointer < characters.len() {
                pointer += 1;
            }
            let value = if kind == 'v' {
                match key.parse::<usize>() {
                    Ok(variable) if variable < 8 => {
                        let capture = match_.variables[variable];
                        if capture.offset < 0 {
                            continue;
                        }
                        if (capture.offset as usize) >= match_.text.len()
                            || ((capture.offset as usize) + capture.length as usize)
                                > match_.text.len()
                        {
                            self.report(
                                "error",
                                "expansion-error",
                                &format!("message variable {key} outside 0..7"),
                                "",
                                None,
                            );
                            return false;
                        }
                        let text = match_.text
                            [capture.offset as usize..(capture.offset + capture.length) as usize]
                            .to_string();
                        if reply {
                            self.replace_reply_synonyms(&text, variable_context)
                        } else {
                            self.replace_synonyms(&text, variable_context)
                        }
                    }
                    _ => {
                        self.report(
                            "error",
                            "expansion-error",
                            &format!("message variable {key} outside 0..7"),
                            "",
                            None,
                        );
                        return false;
                    }
                }
            } else {
                match self.random_string(&key) {
                    Some(random) => {
                        expanded = true;
                        random
                    }
                    None => {
                        self.report(
                            "error",
                            "expansion-error",
                            &format!("BotConstructChat: unknown random string {key}"),
                            "",
                            None,
                        );
                        return false;
                    }
                }
            };
            if length + value.len() >= CHAT_MESSAGE_SIZE {
                let full = if kind == 'v' {
                    source.to_string()
                } else {
                    format!("\"{source}\"")
                };
                self.report(
                    "error",
                    "expansion-error",
                    &format!("BotConstructChat: message {full} too long"),
                    "",
                    None,
                );
                return false;
            }
            state.message_write_message(length, &value);
            length += value.len();
        }
        {
            let mut bytes = state.message_bytes();
            bytes[length] = 0;
            state.set_message_bytes(&bytes);
        }
        let current = read_message(&state.message_bytes());
        let weighted = self.replace_weighted_synonyms(&current, message_context);
        if weighted.len() >= CHAT_MESSAGE_SIZE {
            self.report(
                "error",
                "expansion-error",
                "weighted message exceeds the source buffer",
                "",
                None,
            );
            return false;
        }
        state.message_write_message(0, &weighted);
        expanded
    }

    fn construct(
        &self,
        handle: usize,
        text: &str,
        message_context: u32,
        match_: &RawMatch,
        variable_context: u32,
        reply: bool,
    ) {
        let mut source = text.to_string();
        for _ in 0..10 {
            if !self.expand(
                handle,
                &source,
                message_context,
                match_,
                variable_context,
                reply,
            ) {
                return;
            }
            let state = self.states[self.state_index(handle).expect("handle")]
                .as_ref()
                .expect("state");
            source = read_message(&state.message_bytes());
        }
        self.report(
            "warning",
            "expansion-limit",
            "too many expansions in chat message",
            "",
            None,
        );
        let state = self.states[self.state_index(handle).expect("handle")]
            .as_ref()
            .expect("state");
        let current = read_message(&state.message_bytes());
        self.report("warning", "expansion-limit", &current, "", None);
    }

    pub fn write_chat_message(&mut self, handle: usize, write: &dyn Fn(&str)) {
        if !self.require_state(handle) {
            return;
        }
        let index = self.state_index(handle).expect("handle");
        let state = self.states[index].as_ref().expect("state");
        let cleaned = remove_tildes(&read_message(&state.message_bytes()));
        state.message_write_message(0, &cleaned);
        write(&read_message(&state.message_bytes()));
        let mut bytes = state.message_bytes();
        bytes[0] = 0;
        state.set_message_bytes(&bytes);
    }

    fn all_reply_messages(&self) -> Vec<ChatMessage> {
        let mut messages = Vec::new();
        let mut reply_option = self.replies.clone();
        while let Some(reply) = reply_option {
            for message in reply.messages() {
                messages.push(ChatMessage {
                    text: message.text(),
                    time: message.time(),
                });
            }
            reply_option = reply.next();
        }
        messages
    }

    pub fn dump_initial_chat(
        &mut self,
        handle: usize,
    ) -> Option<crate::behavior::library::chat_data::InitialChat> {
        if !self.require_state(handle) {
            return None;
        }
        let index = self.state_index(handle).expect("handle");
        let word = self.states[index]
            .as_ref()
            .expect("state")
            .console_word(312);
        if word == 0 {
            return None;
        }
        Some(self.initial_chats.get(&word).expect("chat").snapshot())
    }

    pub fn dump_synonym_list(&self) {
        let Some(write) = self.options.log_write.as_ref() else {
            return;
        };
        for group in &self.synonyms {
            write(&format!("{} : [", group.context as i32));
            for (index, synonym) in group.entries.iter().enumerate() {
                write(&format!(
                    "(\"{}\", {})",
                    synonym.text,
                    chat_fixed(synonym.weight as f64, 2)
                ));
                if index + 1 < group.entries.len() {
                    write(", ");
                }
            }
            write("]\n");
        }
    }

    pub fn dump_random_string_list(&self) {
        let Some(write) = self.options.log_write.as_ref() else {
            return;
        };
        for list in &self.randoms {
            write(&format!("{} = {{", list.name));
            for (index, message) in list.messages.iter().enumerate() {
                write(&format!("\"{message}\""));
                if index + 1 < list.messages.len() {
                    write(", ");
                } else {
                    write("}\n");
                }
            }
        }
    }

    pub fn dump_match_templates(&self) {
        let Some(write) = self.options.log_write.as_ref() else {
            return;
        };
        let mut template = self.matches.clone();
        while let Some(current) = template {
            write("{ ");
            let mut piece = current.first();
            while let Some(item) = piece {
                if item.type_() == 2 {
                    let mut value = item.first_string();
                    while let Some(entry) = value {
                        write(&format!("\"{}\"", entry.text()));
                        if entry.next().is_some() {
                            write("|");
                        }
                        value = entry.next();
                    }
                } else if item.type_() == 1 {
                    write(&item.variable().to_string());
                }
                if item.next().is_some() {
                    write(", ");
                }
                piece = item.next();
            }
            write(&format!(
                " = ({}, {});}}\n",
                current.type_(),
                current.subtype()
            ));
            template = current.next();
        }
    }

    pub fn dump_reply_chat(&self) {
        let Some(write) = self.options.log_write.as_ref() else {
            return;
        };
        write("BotDumpReplyChat:\n");
        let mut reply_option = self.replies.clone();
        while let Some(reply) = reply_option {
            self.write_reply_chat_keys(&reply, &**write);
            for message in reply.messages() {
                write(&format!("\t\"{}\";\n", message.text()));
            }
            write("}\n");
            reply_option = reply.next();
        }
    }

    fn write_reply_chat_keys(&self, reply: &ChatReply, write: &dyn Fn(&str)) {
        write("[");
        let mut key = reply.keys();
        while let Some(current) = key {
            if (current.flags() & 1) != 0 {
                write("&");
            } else if (current.flags() & 2) != 0 {
                write("!");
            }
            if (current.flags() & 4) != 0 {
                write("name");
            } else if (current.flags() & 64) != 0 {
                write("female");
            } else if (current.flags() & 128) != 0 {
                write("male");
            } else if (current.flags() & 256) != 0 {
                write("it");
            } else if (current.flags() & 16) != 0 {
                write("(");
                let mut piece = current.match_();
                while let Some(item) = piece {
                    if item.type_() == 2 {
                        match item.first_string() {
                            Some(entry) => write(&format!("\"{}\"", entry.text())),
                            None => panic!("reply match string has no first alternative"),
                        }
                    } else {
                        write(&item.variable().to_string());
                    }
                    if item.next().is_some() {
                        write(", ");
                    }
                    piece = item.next();
                }
                write(")");
            } else if (current.flags() & 8) != 0 {
                write(&format!("\"{}\"", current.text()));
            }
            if current.next().is_some() {
                write(", ");
            } else {
                write(&format!("] = {}\n", chat_fixed(reply.priority() as f64, 0)));
            }
            key = current.next();
        }
        write("{\n");
    }

    pub fn log_initial_chat(&mut self, handle: usize) {
        if !self.require_state(handle) {
            return;
        }
        let Some(write) = self.options.log_write.as_ref() else {
            return;
        };
        let index = self.state_index(handle).expect("handle");
        let word = self.states[index]
            .as_ref()
            .expect("state")
            .console_word(312);
        if word == 0 {
            return;
        }
        let chat = self.initial_chats.get(&word).expect("chat").clone();
        write("{");
        let mut current = chat.first_type();
        while let Some(type_) = current {
            write(&format!(" type \"{}\"", type_.name()));
            write(" {");
            write(&format!("  numchatmessages = {}", type_.num_messages()));
            for message in type_.messages() {
                write(&format!("  \"{}\"", message.text()));
            }
            write(" }");
            current = type_.next();
        }
        write("}");
    }

    pub fn dispose_resources(&mut self) {
        self.setup_revision = 0;
        for state in self.states.iter_mut().flatten() {
            state.revision += 1;
        }
        self.states = (0..65).map(|_| None).collect();
        self.free_console_messages = None;
        self.console_heap = None;
        self.console_cells.clear();
        self.initial_chats.clear();
        self.synonyms_allocation = None;
        self.randoms_allocation = None;
        self.synonyms.clear();
        self.randoms.clear();
        self.matches = None;
        self.replies = None;
    }

    pub fn reset(&mut self) {
        let mut reply_option = self.replies.clone();
        while let Some(reply) = reply_option {
            for message in reply.messages() {
                message.set_time(0.0);
            }
            reply_option = reply.next();
        }
    }

    pub fn checkpoint(&self, capture: &BotMemoryCapture) -> serde_json::Value {
        let mut states = Vec::new();
        for state in self.states.iter() {
            match state {
                None => states.push(serde_json::Value::Null),
                Some(state) => states.push(serde_json::json!({
                    "allocation": capture.reference(state.allocation).expect("state ref"),
                    "revision": state.revision,
                })),
            }
        }
        let mut cache = Vec::new();
        for cached in self.cache.iter() {
            match cached {
                None => cache.push(serde_json::Value::Null),
                Some(cached) => cache.push(serde_json::json!(capture
                    .reference(cached.allocation)
                    .expect("cache ref"))),
            }
        }
        serde_json::json!({
            "revision": self.setup_revision,
            "issues": self.issues.borrow().iter().map(|issue| serde_json::json!({
                "severity": issue.severity,
                "code": issue.code,
                "source": issue.source,
                "message": issue.message,
                "location": match &issue.location {
                    None => serde_json::Value::Null,
                    Some((path, line, column)) => serde_json::json!({"path": path, "line": line, "column": column}),
                },
            })).collect::<Vec<_>>(),
            "cache": cache,
            "states": states,
            "synonyms": self.synonyms.iter().map(|group| group.entries.iter().map(|entry| entry.text.len() as i64).collect::<Vec<_>>()).collect::<Vec<_>>(),
            "randoms": self.randoms.iter().map(|list| serde_json::json!({
                "nameBytes": list.name.len() as i64,
                "messageBytes": list.messages.iter().rev().map(|message| message.len() as i64).collect::<Vec<_>>(),
            })).collect::<Vec<_>>(),
            "synonymsAllocation": match self.synonyms_allocation {
                None => serde_json::Value::Null,
                Some(allocation) => serde_json::json!(capture.reference(allocation).expect("synonyms ref")),
            },
            "randomsAllocation": match self.randoms_allocation {
                None => serde_json::Value::Null,
                Some(allocation) => serde_json::json!(capture.reference(allocation).expect("randoms ref")),
            },
            "matches": match &self.matches {
                None => serde_json::Value::Null,
                Some(template) => crate::behavior::library::chat_data::match_template_checkpoint(template, capture),
            },
            "replies": match &self.replies {
                None => serde_json::Value::Null,
                Some(reply) => crate::behavior::library::chat_data::reply_checkpoint(reply, capture),
            },
            "consoleMessageHeap": match self.console_heap {
                None => serde_json::Value::Null,
                Some(allocation) => serde_json::json!(capture.reference(allocation).expect("console heap ref")),
            },
            "freeConsoleMessages": self.free_console_messages,
            "consoleMessageCells": self.console_cells.iter().map(|(pointer, cell)| serde_json::json!({
                "pointer": pointer,
                "allocation": capture.reference(cell.allocation).expect("console cell ref"),
                "offset": cell.offset as i64,
            })).collect::<Vec<_>>(),
            "initialChats": self.initial_chats.values().map(|chat| chat.checkpoint(capture)).collect::<Vec<_>>(),
        })
    }

    pub fn restore(
        &mut self,
        value: &serde_json::Value,
        restore: &BotMemoryRestore,
    ) -> Result<(), String> {
        let reader = SaveReader::with_path(value, "bot.chat");
        let revision = reader
            .field("revision")
            .and_then(|field| field.integer(0))
            .map_err(|error| error.to_string())?;
        let issues_field = reader.field("issues").map_err(|error| error.to_string())?;
        let issues = issues_field
            .list(|entry| {
                let severity = entry
                    .field("severity")?
                    .choice(&["info", "warning", "error", "fatal"])?;
                let code = entry.field("code")?.choice(&[
                    "loaded",
                    "empty-replies",
                    "load-error",
                    "parse-warning",
                    "invalid-handle",
                    "invalid-variable",
                    "message-heap-full",
                    "cache-full",
                    "expansion-error",
                    "expansion-limit",
                    "test-output",
                    "print-fragment",
                    "missing-random",
                    "integrity-error",
                ])?;
                let source = entry.field("source")?.string()?;
                let message = entry.field("message")?.string()?;
                let location = entry.field("location")?.nullable(|site| {
                    let line = site.field("line")?.integer(0)?;
                    let column = site.field("column")?.integer(0)?;
                    Ok((site.field("path")?.string()?, line as i32, column as i32))
                })?;
                Ok(ChatDiagnostic {
                    severity,
                    code,
                    source,
                    message,
                    location,
                })
            })
            .map_err(|error| error.to_string())?;
        let cache_field = reader.field("cache").map_err(|error| error.to_string())?;
        let cache = cache_field
            .list(|entry| entry.nullable(|saved| saved.integer(0)))
            .map_err(|error| error.to_string())?;
        let states_field = reader.field("states").map_err(|error| error.to_string())?;
        let states = states_field
            .list(|entry| {
                entry.nullable(|state| {
                    Ok((
                        state.field("allocation")?.integer(0)?,
                        state.field("revision")?.integer(0)?,
                    ))
                })
            })
            .map_err(|error| error.to_string())?;
        let synonyms_field = reader
            .field("synonyms")
            .map_err(|error| error.to_string())?;
        let synonyms = synonyms_field
            .list(|entry| entry.list(|length| length.integer(0)))
            .map_err(|error| error.to_string())?;
        let randoms_field = reader.field("randoms").map_err(|error| error.to_string())?;
        let randoms = randoms_field
            .list(|entry| {
                Ok((
                    entry.field("nameBytes")?.integer(0)?,
                    entry
                        .field("messageBytes")?
                        .list(|length| length.integer(0))?,
                ))
            })
            .map_err(|error| error.to_string())?;
        let synonyms_allocation_ref = reader
            .field("synonymsAllocation")
            .and_then(|field| field.nullable(|entry| entry.integer(0)))
            .map_err(|error| error.to_string())?;
        let randoms_allocation_ref = reader
            .field("randomsAllocation")
            .and_then(|field| field.nullable(|entry| entry.integer(0)))
            .map_err(|error| error.to_string())?;
        let matches_value = reader
            .field("matches")
            .map_err(|error| error.to_string())?
            .raw()
            .cloned()
            .unwrap_or(serde_json::Value::Null);
        let replies_value = reader
            .field("replies")
            .map_err(|error| error.to_string())?
            .raw()
            .cloned()
            .unwrap_or(serde_json::Value::Null);
        let heap_ref = reader
            .field("consoleMessageHeap")
            .and_then(|field| field.nullable(|entry| entry.integer(0)))
            .map_err(|error| error.to_string())?;
        let free_console_messages = reader
            .field("freeConsoleMessages")
            .and_then(|field| field.integer(0))
            .map_err(|error| error.to_string())?;
        let cells_field = reader
            .field("consoleMessageCells")
            .map_err(|error| error.to_string())?;
        let cells = cells_field
            .list(|entry| {
                Ok((
                    entry.field("pointer")?.integer(1)?,
                    entry.field("allocation")?.integer(0)?,
                    entry.field("offset")?.integer(0)?,
                ))
            })
            .map_err(|error| error.to_string())?;
        let chats_field = reader
            .field("initialChats")
            .map_err(|error| error.to_string())?;
        let chats = chats_field
            .list(|entry| Ok(entry.raw().cloned().unwrap_or(serde_json::Value::Null)))
            .map_err(|error| error.to_string())?;
        if self.states.iter().any(|state| state.is_some())
            || !self.initial_chats.is_empty()
            || !self.console_cells.is_empty()
            || states.len() != self.states.len()
            || states.first() != Some(&None)
            || revision < 0
        {
            return Err("Invalid bot chat restoration".to_string());
        }
        for saved in &chats {
            let chat = ChatInitial::restore(saved, Rc::clone(&self.memory), restore)?;
            if self.initial_chats.contains_key(&chat.pointer()) {
                return Err("Duplicate saved initial chat pointer".to_string());
            }
            self.initial_chats.insert(chat.pointer(), chat);
        }
        for (pointer, allocation_ref, offset) in &cells {
            let allocation = restore.allocation(*allocation_ref as usize)?;
            if *pointer < 1
                || self.console_cells.contains_key(&(*pointer as u32))
                || *offset < 0
                || *offset as usize + CONSOLE_MESSAGE_BYTES
                    > self.memory.borrow().bytes(allocation).len()
            {
                return Err("Invalid saved chat console cell".to_string());
            }
            self.console_cells.insert(
                *pointer as u32,
                ConsoleMessageCell::new(
                    Rc::clone(&self.memory),
                    allocation,
                    *offset as usize,
                    *pointer as u32,
                ),
            );
        }
        let console_cell = |pointer: i64| -> Result<Option<u32>, String> {
            if pointer == 0 {
                return Ok(None);
            }
            if !(1..=0x7fffffff).contains(&pointer) {
                return Err("Saved chat console pointer is missing".to_string());
            }
            if self.console_cells.contains_key(&(pointer as u32)) {
                Ok(Some(pointer as u32))
            } else {
                Err("Saved chat console pointer is missing".to_string())
            }
        };
        self.free_console_messages = console_cell(free_console_messages)?;
        let visit = |first: Option<u32>| -> Result<usize, String> {
            let mut seen = std::collections::HashSet::new();
            let mut cell = first;
            while let Some(pointer) = cell {
                if !seen.insert(pointer) {
                    return Err("Saved chat console list cycles".to_string());
                }
                cell = self
                    .console_cells
                    .get(&pointer)
                    .map(|item| item.link(272))
                    .filter(|next| *next != 0);
            }
            Ok(seen.len())
        };
        visit(self.free_console_messages)?;
        for (index, saved) in states.iter().enumerate() {
            let Some((allocation_ref, saved_revision)) = saved else {
                continue;
            };
            let allocation = restore.allocation(*allocation_ref as usize)?;
            if self.memory.borrow().bytes(allocation).len() != CHAT_STATE_BYTES
                || *saved_revision < 0
            {
                return Err("Invalid saved chat state allocation".to_string());
            }
            let mut state = ChatState::new(Rc::clone(&self.memory), allocation);
            state.revision = *saved_revision;
            let first = state.console_word(300);
            let visited = visit(if first == 0 { None } else { Some(first) })?;
            if visited as i32 != state.num_console_messages() {
                return Err("Saved chat console count mismatch".to_string());
            }
            self.states[index] = Some(state);
        }
        self.setup_revision = revision;
        for (index, saved) in cache.iter().enumerate() {
            let Some(reference) = saved else {
                continue;
            };
            let allocation = restore.allocation(*reference as usize)?;
            if self.memory.borrow().bytes(allocation).len() != CHAT_CACHE_BYTES {
                return Err("Saved chat cache allocation size mismatch".to_string());
            }
            self.cache[index] = Some(CachedChat::new(Rc::clone(&self.memory), allocation));
        }
        self.synonyms_allocation = match synonyms_allocation_ref {
            Some(reference) => Some(restore.allocation(reference as usize)?),
            None => None,
        };
        self.randoms_allocation = match randoms_allocation_ref {
            Some(reference) => Some(restore.allocation(reference as usize)?),
            None => None,
        };
        self.synonyms = restore_synonyms(&self.memory, self.synonyms_allocation, &synonyms)?;
        self.randoms = restore_randoms(&self.memory, self.randoms_allocation, &randoms)?;
        self.matches = if matches_value.is_null() {
            None
        } else {
            Some(ChatMatchTemplate::restore_graph_shared(
                &matches_value,
                Rc::clone(&self.memory),
                restore,
            )?)
        };
        self.replies = if replies_value.is_null() {
            None
        } else {
            Some(ChatReply::restore_graph_shared(
                &replies_value,
                Rc::clone(&self.memory),
                restore,
            )?)
        };
        self.console_heap = match heap_ref {
            Some(reference) => Some(restore.allocation(reference as usize)?),
            None => None,
        };
        self.issues.borrow_mut().extend(issues);
        Ok(())
    }

    pub fn memory_capture(&self) -> Result<BotMemoryCapture, String> {
        self.memory.borrow().checkpoint()
    }

    pub fn memory_restore(
        &mut self,
        image: &BotMemoryCheckpoint,
    ) -> Result<BotMemoryRestore, String> {
        self.memory.borrow_mut().restore(image)
    }

    pub fn shutdown(&mut self) {
        self.setup_revision += 1;
        if let Some(matches) = self.matches.take() {
            matches.free();
        }
        if let Some(replies) = self.replies.take() {
            replies.free();
        }
        if let Some(heap) = self.console_heap.take() {
            self.memory
                .borrow_mut()
                .free(Some(heap))
                .expect("console heap");
        }
        if let Some(allocation) = self.synonyms_allocation.take() {
            self.memory
                .borrow_mut()
                .free(Some(allocation))
                .expect("synonyms");
        }
        if let Some(allocation) = self.randoms_allocation.take() {
            self.memory
                .borrow_mut()
                .free(Some(allocation))
                .expect("randoms");
        }
        self.initial_chats.clear();
        self.synonyms.clear();
        self.randoms.clear();
        for cached in self.cache.iter_mut().flatten() {
            self.memory
                .borrow_mut()
                .free(Some(cached.allocation))
                .expect("chat cache");
        }
        self.cache = (0..64).map(|_| None).collect();
    }
}

fn restore_synonyms(
    memory: &SharedMemory,
    allocation: Option<BotMemoryAllocation>,
    layout: &[Vec<i64>],
) -> Result<Vec<SynonymGroup>, String> {
    let Some(allocation) = allocation else {
        if layout.is_empty() {
            return Ok(Vec::new());
        }
        return Err("Saved synonyms require their allocation".to_string());
    };
    let bytes = memory.borrow().bytes(allocation).to_vec();
    let mut cursor = 0usize;
    let mut groups = Vec::new();
    for lengths in layout {
        if cursor + 16 > bytes.len() {
            return Err("Saved synonym record exceeds its allocation".to_string());
        }
        let record = cursor;
        let context = u32::from_le_bytes(bytes[record..record + 4].try_into().unwrap());
        let total_weight =
            f(f32::from_le_bytes(bytes[record + 4..record + 8].try_into().unwrap()) as f64) as f32;
        cursor += 16;
        if lengths.len() < 2 {
            return Err("Saved synonym group requires two entries".to_string());
        }
        let mut entries = Vec::new();
        for length in lengths {
            if *length < 0 || cursor + 12 + *length as usize + 1 > bytes.len() {
                return Err("Saved synonym entry exceeds its allocation".to_string());
            }
            let entry = cursor;
            let weight = f32::from_le_bytes(bytes[entry + 4..entry + 8].try_into().unwrap());
            let text_offset = entry + 12;
            let text = read_message(&bytes[text_offset..text_offset + *length as usize + 1]);
            if text.len() != *length as usize {
                return Err("Saved synonym text is unterminated".to_string());
            }
            entries.push(Synonym { text, weight });
            cursor += 12 + *length as usize + 1;
        }
        groups.push(SynonymGroup {
            context,
            entries,
            total_weight,
        });
    }
    if cursor != bytes.len() {
        return Err("Saved synonym layout does not fill its allocation".to_string());
    }
    Ok(groups)
}

fn restore_randoms(
    memory: &SharedMemory,
    allocation: Option<BotMemoryAllocation>,
    layout: &[(i64, Vec<i64>)],
) -> Result<Vec<RandomChatList>, String> {
    let Some(allocation) = allocation else {
        if layout.is_empty() {
            return Ok(Vec::new());
        }
        return Err("Saved random chats require their allocation".to_string());
    };
    let bytes = memory.borrow().bytes(allocation).to_vec();
    let mut cursor = 0usize;
    let mut lists = Vec::new();
    for (name_bytes, message_bytes) in layout {
        if *name_bytes < 0 || cursor + 16 + *name_bytes as usize + 1 > bytes.len() {
            return Err("Saved random chat record exceeds its allocation".to_string());
        }
        let record = cursor;
        cursor += 16;
        let name = read_message(&bytes[cursor..cursor + *name_bytes as usize + 1]);
        if name.len() != *name_bytes as usize {
            return Err("Saved random chat name is unterminated".to_string());
        }
        cursor += *name_bytes as usize + 1;
        let mut messages = Vec::new();
        for length in message_bytes {
            if *length < 0 || cursor + 8 + *length as usize + 1 > bytes.len() {
                return Err("Saved random chat message exceeds its allocation".to_string());
            }
            cursor += 8;
            let text = read_message(&bytes[cursor..cursor + *length as usize + 1]);
            if text.len() != *length as usize {
                return Err("Saved random chat message is unterminated".to_string());
            }
            messages.push(text);
            cursor += *length as usize + 1;
        }
        messages.reverse();
        let count = i32::from_le_bytes(bytes[record + 4..record + 8].try_into().unwrap());
        if count as usize != messages.len() {
            return Err("Saved random chat message count mismatch".to_string());
        }
        lists.push(RandomChatList { name, messages });
    }
    if cursor != bytes.len() {
        return Err("Saved random chat layout does not fill its allocation".to_string());
    }
    Ok(lists)
}

#[allow(dead_code)]
struct ConsoleMessageCellView {
    pointer: u32,
    handle: i32,
    next: u32,
    #[allow(dead_code)]
    prev: u32,
}

fn chat_allocation(chat: &ChatInitial) -> BotMemoryAllocation {
    chat.allocation()
}

fn strings_match(pieces: Option<ChatMatchPiece>, target: &mut RawMatch) -> bool {
    let mut last_variable = -1i32;
    let mut pointer = 0usize;
    let mut piece = pieces;
    while let Some(current) = piece {
        if current.type_() == 1 {
            target.variables[current.variable() as usize].offset = (pointer as i8) as i32;
            last_variable = current.variable();
            piece = current.next();
            continue;
        }
        if current.type_() != 2 {
            piece = current.next();
            continue;
        }
        let mut next_pointer = None;
        let mut value = current.first_string();
        while let Some(item) = value {
            let alternative = item.text();
            if alternative.is_empty() {
                next_pointer = Some(pointer);
                break;
            }
            let index = string_contains(Some(&target.text[pointer..]), Some(&alternative), false);
            if index < 0 {
                value = item.next();
                continue;
            }
            if last_variable >= 0 {
                let variable = &mut target.variables[last_variable as usize];
                variable.length = (pointer as i32 + index) - variable.offset;
                last_variable = -1;
                next_pointer = Some(pointer + index as usize + alternative.len());
                break;
            }
            if index == 0 {
                next_pointer = Some(pointer + alternative.len());
                break;
            }
            value = item.next();
        }
        match next_pointer {
            Some(next) => pointer = next,
            None => return false,
        }
        piece = current.next();
    }
    if last_variable < 0 {
        return pointer == target.text.len();
    }
    let variable = &mut target.variables[last_variable as usize];
    if variable.offset < 0 {
        return true;
    }
    variable.length = target.text.len() as i32 - variable.offset;
    true
}
