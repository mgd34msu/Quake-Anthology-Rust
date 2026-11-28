// SPDX-License-Identifier: GPL-2.0-or-later
//! Bot character profiles translated from id Software's
//! `be_ai_char.c` and `game/chars.h`.
//! Port of `bots/behavior/library/character.ts`.
//!
//! A profile is a staged allocation window: filename (64 bytes),
//! a float skill, then 81 typed records (type byte + union word).
//! String words are managed pointer identities into one shared
//! string arena; their target bytes own the text.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use crate::behavior::library::memory::{
    BlockKind, BotMemory, BotMemoryAllocation, BotMemoryCapture, BotMemoryCheckpoint,
    BotMemoryRestore,
};
use crate::behavior::library::script_sources::BotScriptReader;
use crate::behavior::library::SharedOrBorrowed;
use crate::legacy_script::lexer::{NUMBER_FLOAT, NUMBER_INTEGER};
use crate::legacy_script::preprocessor::{
    IncludeRequest, IncludeResolver, PreprocessorOptions, ScriptSourceReader,
};
use crate::legacy_script::token_memory::{ScriptToken, ScriptTokenRecord};
use quake_persistence::save_value::SaveReader;

pub const MAX_CHARACTERISTICS: usize = 80;
pub const MAX_CHARACTER_HANDLES: usize = 64;
const MAX_QPATH: usize = 64;
const CHARACTERISTIC_BYTES: usize = 8;
const CHARACTERISTICS_OFFSET: usize = MAX_QPATH + 4;
const STORED_CHARACTERISTICS: usize = MAX_CHARACTERISTICS + 1;
const PROFILE_BYTES: usize = CHARACTERISTICS_OFFSET + STORED_CHARACTERISTICS * CHARACTERISTIC_BYTES;
const DEFAULT_CHARACTER: &str = "bots/default_c.c";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Characteristic {
    Name = 0,
    Gender = 1,
    AttackSkill = 2,
    WeaponWeights = 3,
    ViewFactor = 4,
    ViewMaxChange = 5,
    ReactionTime = 6,
    AimAccuracy = 7,
    AimAccuracyMachinegun = 8,
    AimAccuracyShotgun = 9,
    AimAccuracyRocketLauncher = 10,
    AimAccuracyGrenadeLauncher = 11,
    AimAccuracyLightning = 12,
    AimAccuracyPlasmaGun = 13,
    AimAccuracyRailgun = 14,
    AimAccuracyBfg10k = 15,
    AimSkill = 16,
    AimSkillRocketLauncher = 17,
    AimSkillGrenadeLauncher = 18,
    AimSkillPlasmaGun = 19,
    AimSkillBfg10k = 20,
    ChatFile = 21,
    ChatName = 22,
    ChatCpm = 23,
    ChatInsult = 24,
    ChatMisc = 25,
    ChatStartEndLevel = 26,
    ChatEnterExitGame = 27,
    ChatKill = 28,
    ChatDeath = 29,
    ChatEnemySuicide = 30,
    ChatHitTalking = 31,
    ChatHitNoDeath = 32,
    ChatHitNoKill = 33,
    ChatRandom = 34,
    ChatReply = 35,
    Croucher = 36,
    Jumper = 37,
    WeaponJumping = 38,
    GrappleUser = 39,
    ItemWeights = 40,
    Aggression = 41,
    SelfPreservation = 42,
    Vengefulness = 43,
    Camper = 44,
    EasyFragger = 45,
    Alertness = 46,
    FireThrottle = 47,
    Walker = 48,
}

pub type CharacterDiagnosticCode = &'static str;

#[derive(Clone, Debug, PartialEq)]
pub struct SourceLocation {
    pub path: String,
    pub line: i32,
    pub column: i32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CharacterDiagnostic {
    pub severity: String,
    pub code: String,
    pub source: String,
    pub message: String,
    pub location: Option<SourceLocation>,
}

impl CharacterDiagnostic {
    fn new(severity: &str, code: &str, source: &str, message: String) -> CharacterDiagnostic {
        CharacterDiagnostic {
            severity: severity.to_string(),
            code: code.to_string(),
            source: source.to_string(),
            message,
            location: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct CharacterError {
    pub diagnostic: CharacterDiagnostic,
}

impl std::fmt::Display for CharacterError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "{}", self.diagnostic.message)
    }
}

impl std::error::Error for CharacterError {}

/// Dump sink (restructured BotLog surface used by `BotDumpCharacter`).
pub trait CharacterLog {
    fn write(&self, text: &str);
    fn file_pointer_present(&self) -> bool;
}

impl CharacterLog for Rc<RefCell<Vec<String>>> {
    fn write(&self, text: &str) {
        self.borrow_mut().push(text.to_string());
    }

    fn file_pointer_present(&self) -> bool {
        true
    }
}

pub struct BotCharacterLibraryOptions<'a> {
    pub memory: Option<BotMemory<'static>>,
    pub log: Option<SharedOrBorrowed<'a, dyn CharacterLog + 'a>>,
    pub reload_characters: Option<SharedOrBorrowed<'a, dyn Fn() -> bool + 'a>>,
    pub report: Option<SharedOrBorrowed<'a, dyn Fn(&CharacterDiagnostic) + 'a>>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum CharacteristicValue {
    Integer(i32),
    Float(f32),
    StringPtr(u32),
}

enum LoadAttempt {
    Loaded(BotMemoryAllocation),
    MissingSource,
    MissingSkill,
    ParseError,
}

fn f(value: f64) -> f64 {
    value as f32 as f64
}

fn f32_value(value: f64) -> f32 {
    value as f32
}

fn i32_value(value: f64) -> i32 {
    value as i32
}

/// Source `%f` text for a skill or similar float.
pub fn character_float_text(value: f64) -> String {
    if !value.is_finite() {
        return if value.is_nan() {
            "nan".to_string()
        } else if value < 0.0 {
            "-inf".to_string()
        } else {
            "inf".to_string()
        };
    }
    let negative = value < 0.0 || value.is_sign_negative();
    let absolute = value.abs();
    if absolute >= 1e21 {
        return format!("{}{:.0}.000000", if negative { "-" } else { "" }, absolute);
    }
    let scaled = absolute * 1_000_000.0;
    let whole = scaled.floor();
    if (whole).abs() < (real::MAX_SAFE_INTEGER as f64) && scaled - whole == 0.5 {
        let rounded = if (whole as i64) % 2 == 0 {
            whole
        } else {
            whole + 1.0
        };
        return format!(
            "{}{:.6}",
            if negative { "-" } else { "" },
            rounded / 1_000_000.0
        );
    }
    format!("{}{:.6}", if negative { "-" } else { "" }, absolute)
}

mod real {
    pub const MAX_SAFE_INTEGER: u64 = 9007199254740991;
}

struct CharacterStrings {
    allocations: HashMap<u32, BotMemoryAllocation>,
    next_pointer: u64,
}

fn read_string(bytes: &[u8]) -> String {
    terminated(bytes).iter().map(|byte| *byte as char).collect()
}

fn terminated(bytes: &[u8]) -> &[u8] {
    match bytes.iter().position(|byte| *byte == 0) {
        Some(index) => &bytes[..index],
        None => bytes,
    }
}

fn encode_string(text: &str) -> Vec<u8> {
    let visible = match text.find('\0') {
        Some(index) => &text[..index],
        None => text,
    };
    let mut bytes = Vec::with_capacity(visible.len());
    for character in visible.chars() {
        let value = character as u32;
        if value > 255 {
            panic!("character strings require source bytes");
        }
        bytes.push(value as u8);
    }
    bytes
}

fn get_i32(memory: &BotMemory, allocation: BotMemoryAllocation, offset: usize) -> i32 {
    let bytes = memory.bytes(allocation);
    i32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap())
}

fn set_i32(memory: &mut BotMemory, allocation: BotMemoryAllocation, offset: usize, value: i32) {
    memory.bytes_mut(allocation)[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
}

fn get_f32(memory: &BotMemory, allocation: BotMemoryAllocation, offset: usize) -> f32 {
    let bytes = memory.bytes(allocation);
    f32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap())
}

fn set_f32(memory: &mut BotMemory, allocation: BotMemoryAllocation, offset: usize, value: f32) {
    memory.bytes_mut(allocation)[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
}

fn get_u32(memory: &BotMemory, allocation: BotMemoryAllocation, offset: usize) -> u32 {
    let bytes = memory.bytes(allocation);
    u32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap())
}

fn set_u32(memory: &mut BotMemory, allocation: BotMemoryAllocation, offset: usize, value: u32) {
    memory.bytes_mut(allocation)[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
}

fn profile_offset(index: usize) -> usize {
    CHARACTERISTICS_OFFSET + index * CHARACTERISTIC_BYTES
}

struct ResolveClosure<'r> {
    resolve: &'r (dyn Fn(&IncludeRequest) -> Option<crate::legacy_script::preprocessor::ScriptSource>
             + 'r),
}

impl IncludeResolver for ResolveClosure<'_> {
    fn resolve(
        &self,
        request: &IncludeRequest,
    ) -> Option<crate::legacy_script::preprocessor::ScriptSource> {
        (self.resolve)(request)
    }
}

pub struct BotCharacterLibrary<'a> {
    reader: Rc<RefCell<dyn BotScriptReader>>,
    profiles: Vec<Option<BotMemoryAllocation>>,
    reported: Vec<CharacterDiagnostic>,
    reload_characters: Option<SharedOrBorrowed<'a, dyn Fn() -> bool + 'a>>,
    report_diagnostic: Option<SharedOrBorrowed<'a, dyn Fn(&CharacterDiagnostic) + 'a>>,
    log: Option<SharedOrBorrowed<'a, dyn CharacterLog + 'a>>,
    generation: i64,
    memory: BotMemory<'static>,
    strings: CharacterStrings,
}

impl<'a> BotCharacterLibrary<'a> {
    pub fn new(
        reader: Rc<RefCell<dyn BotScriptReader>>,
        options: BotCharacterLibraryOptions<'a>,
    ) -> BotCharacterLibrary<'a> {
        BotCharacterLibrary {
            reader,
            profiles: vec![None; MAX_CHARACTER_HANDLES + 1],
            reported: Vec::new(),
            reload_characters: options.reload_characters,
            report_diagnostic: options.report,
            log: options.log,
            generation: 0,
            memory: options.memory.unwrap_or_else(|| {
                BotMemory::new(crate::behavior::library::memory::BotMemoryOptions {
                    host: None,
                    debug: None,
                })
            }),
            strings: CharacterStrings {
                allocations: HashMap::new(),
                next_pointer: 1,
            },
        }
    }

    pub fn diagnostics(&self) -> Vec<CharacterDiagnostic> {
        self.reported.clone()
    }

    fn reload_characters(&self) -> bool {
        match self.reload_characters.as_ref() {
            Some(flag) => flag(),
            None => false,
        }
    }

    fn record(&mut self, issue: CharacterDiagnostic) {
        self.reported.push(issue.clone());
        if let Some(report) = self.report_diagnostic.as_ref() {
            report(&issue);
        }
    }

    fn emit(&mut self, severity: &str, code: &str, source: &str, message: String) {
        self.record(CharacterDiagnostic::new(severity, code, source, message));
    }

    fn skill_of(&self, allocation: BotMemoryAllocation) -> f32 {
        get_f32(&self.memory, allocation, MAX_QPATH)
    }

    fn set_skill(&mut self, allocation: BotMemoryAllocation, skill: f32) {
        set_f32(&mut self.memory, allocation, MAX_QPATH, skill);
    }

    fn filename_of(&self, allocation: BotMemoryAllocation) -> String {
        read_string(&self.memory.bytes(allocation)[..MAX_QPATH])
    }

    fn set_filename(&mut self, allocation: BotMemoryAllocation, value: &str) {
        let bytes = encode_string(value);
        let storage = self.memory.bytes_mut(allocation);
        storage[..bytes.len()].copy_from_slice(&bytes);
        storage[bytes.len()] = 0;
    }

    fn value(&self, allocation: BotMemoryAllocation, index: usize) -> Option<CharacteristicValue> {
        let offset = profile_offset(index);
        match self.memory.bytes(allocation)[offset] {
            0 => None,
            1 => Some(CharacteristicValue::Integer(get_i32(
                &self.memory,
                allocation,
                offset + 4,
            ))),
            2 => Some(CharacteristicValue::Float(get_f32(
                &self.memory,
                allocation,
                offset + 4,
            ))),
            3 => Some(CharacteristicValue::StringPtr(get_u32(
                &self.memory,
                allocation,
                offset + 4,
            ))),
            _ => panic!("Invalid bot characteristic type byte"),
        }
    }

    fn string_target(&self, pointer: u32) -> String {
        let Some(allocation) = self.strings.allocations.get(&pointer) else {
            panic!("Invalid bot characteristic string pointer");
        };
        read_string(self.memory.bytes(*allocation))
    }

    fn set_value(
        &mut self,
        allocation: BotMemoryAllocation,
        index: usize,
        value: &CharacteristicValue,
        _type_before_allocation: bool,
    ) {
        let offset = profile_offset(index);
        match value {
            CharacteristicValue::Integer(inner) => {
                set_i32(&mut self.memory, allocation, offset + 4, *inner);
                self.memory.bytes_mut(allocation)[offset] = 1;
            }
            CharacteristicValue::Float(inner) => {
                set_f32(&mut self.memory, allocation, offset + 4, *inner);
                self.memory.bytes_mut(allocation)[offset] = 2;
            }
            CharacteristicValue::StringPtr(_) => unreachable!(),
        }
    }

    fn set_string_value(
        &mut self,
        allocation: BotMemoryAllocation,
        index: usize,
        text: &str,
        type_before_allocation: bool,
    ) {
        let offset = profile_offset(index);
        if type_before_allocation {
            self.memory.bytes_mut(allocation)[offset] = 3;
        }
        let bytes = encode_string(text);
        let target = self
            .memory
            .allocate(bytes.len() + 1, BlockKind::Heap, false, None)
            .expect("character string");
        let pointer = self.strings.next_pointer;
        self.strings.next_pointer += 1;
        if pointer > 0xffff_ffff {
            panic!("Bot character string pointer space exhausted");
        }
        let pointer = pointer as u32;
        self.strings.allocations.insert(pointer, target);
        set_u32(&mut self.memory, allocation, offset + 4, pointer);
        let storage = self.memory.bytes_mut(target);
        storage[..bytes.len()].copy_from_slice(&bytes);
        storage[bytes.len()] = 0;
        self.memory.bytes_mut(allocation)[offset] = 3;
    }

    fn free_profile(&mut self, allocation: BotMemoryAllocation) {
        // The source loader accepts 80, but its string-free loop stops at 79.
        for index in 0..MAX_CHARACTERISTICS {
            let offset = profile_offset(index);
            if self.memory.bytes(allocation)[offset] != 3 {
                continue;
            }
            let pointer = get_u32(&self.memory, allocation, offset + 4);
            if pointer == 0 {
                continue;
            }
            let target = self
                .strings
                .allocations
                .remove(&pointer)
                .expect("Invalid bot characteristic string pointer");
            let _ = self.memory.free(Some(target));
        }
        let _ = self.memory.free(Some(allocation));
    }

    pub fn load(&mut self, character_file: &str, skill: f64) -> Result<usize, CharacterError> {
        let desired_skill = f32_value(skill).clamp(1.0, 5.0);
        if !desired_skill.is_finite() {
            let issue = CharacterDiagnostic::new(
                "error",
                "invalid-input",
                &self.validate_filename(character_file),
                "character skill must be finite".to_string(),
            );
            self.record(issue.clone());
            return Err(CharacterError { diagnostic: issue });
        }
        self.load_transaction(character_file, desired_skill)
    }

    fn load_transaction(
        &mut self,
        character_file: &str,
        desired_skill: f32,
    ) -> Result<usize, CharacterError> {
        if desired_skill == 1.0 || desired_skill == 4.0 || desired_skill == 5.0 {
            return self.load_skill(character_file, desired_skill);
        }
        let cached = self.find_cached(character_file, desired_skill);
        if cached != 0 {
            let filename = self.validate_filename(character_file);
            self.emit(
                "info",
                "loaded",
                &filename,
                format!(
                    "loaded cached skill {} from {}",
                    character_float_text(desired_skill as f64),
                    filename
                ),
            );
            return Ok(cached);
        }
        let (first_skill, second_skill) = if desired_skill < 4.0 {
            (
                self.load_skill(character_file, 1.0)?,
                self.load_skill(character_file, 4.0)?,
            )
        } else {
            (
                self.load_skill(character_file, 4.0)?,
                self.load_skill(character_file, 5.0)?,
            )
        };
        if first_skill == 0 {
            return Ok(0);
        }
        if second_skill == 0 {
            return Ok(first_skill);
        }
        let handle = self.interpolate(first_skill, second_skill, desired_skill);
        if handle != 0 {
            self.dump_character(handle);
        }
        Ok(handle)
    }

    /// BotDumpCharacter.
    pub fn dump_character(&mut self, handle: usize) {
        let Some(allocation) = self.profile(handle) else {
            return;
        };
        let filename = self.filename_of(allocation);
        if let Some(log) = self.log.clone() {
            log.write(&filename);
            if log.file_pointer_present() {
                self.emit(
                    "warning",
                    "unsupported-log-format",
                    &filename,
                    "BotDumpCharacter: omitted undefined skill log format (%d receives a promoted float)".to_string(),
                );
            }
            log.write("{\n");
        }
        for index in 0..MAX_CHARACTERISTICS {
            let Some(value) = self.value(allocation, index) else {
                continue;
            };
            let text = match value {
                CharacteristicValue::Float(inner) => character_float_text(inner as f64),
                CharacteristicValue::Integer(inner) => inner.to_string(),
                CharacteristicValue::StringPtr(pointer) => self.string_target(pointer),
            };
            if let Some(log) = self.log.clone() {
                log.write(&format!(" {:>4} {}\n", index, text));
            }
        }
        if let Some(log) = self.log.clone() {
            log.write("}\n");
        }
    }

    pub fn free(&mut self, handle: usize) {
        if !self.reload_characters() {
            return;
        }
        let Some(allocation) = self.profile(handle) else {
            return;
        };
        self.free_profile(allocation);
        self.profiles[handle] = None;
    }

    pub fn memory_capture(&self) -> Result<BotMemoryCapture, String> {
        self.memory.checkpoint()
    }

    pub fn memory_restore(
        &mut self,
        image: &BotMemoryCheckpoint,
    ) -> Result<BotMemoryRestore, String> {
        self.memory.restore(image)
    }

    pub fn shutdown(&mut self) {
        self.generation += 1;
        for handle in 1..=MAX_CHARACTER_HANDLES {
            if let Some(allocation) = self.profiles[handle] {
                self.free_profile(allocation);
                self.profiles[handle] = None;
            }
        }
    }

    pub fn float(&mut self, handle: usize, index: usize) -> f64 {
        let Some(value) = self.value_checked(handle, index) else {
            return 0.0;
        };
        match value {
            CharacteristicValue::Integer(inner) => f(inner as f64),
            CharacteristicValue::Float(inner) => inner as f64,
            CharacteristicValue::StringPtr(_) => {
                let source = self.profile_source(handle);
                self.emit(
                    "error",
                    "wrong-type",
                    &source,
                    format!("characteristic {index} is not a float"),
                );
                0.0
            }
        }
    }

    pub fn bounded_float(
        &mut self,
        handle: usize,
        index: usize,
        minimum: f64,
        maximum: f64,
    ) -> f64 {
        if self.profile(handle).is_none() {
            return 0.0;
        }
        let min = f32_value(minimum);
        let max = f32_value(maximum);
        if min > max {
            let source = self.profile_source(handle);
            self.emit(
                "error",
                "invalid-bounds",
                &source,
                format!(
                    "cannot bound characteristic {index} between {} and {}",
                    character_float_text(min as f64),
                    character_float_text(max as f64)
                ),
            );
            return 0.0;
        }
        let value = self.float(handle, index);
        if value < min as f64 {
            min as f64
        } else if value > max as f64 {
            max as f64
        } else {
            value
        }
    }

    pub fn integer(&mut self, handle: usize, index: usize) -> i32 {
        let Some(value) = self.value_checked(handle, index) else {
            return 0;
        };
        match value {
            CharacteristicValue::Integer(inner) => inner,
            CharacteristicValue::Float(inner) => i32_value(inner.trunc() as f64),
            CharacteristicValue::StringPtr(_) => {
                let source = self.profile_source(handle);
                self.emit(
                    "error",
                    "wrong-type",
                    &source,
                    format!("characteristic {index} is not a integer"),
                );
                0
            }
        }
    }

    pub fn bounded_integer(
        &mut self,
        handle: usize,
        index: usize,
        minimum: f64,
        maximum: f64,
    ) -> i32 {
        if self.profile(handle).is_none() {
            return 0;
        }
        if minimum.fract() != 0.0 || maximum.fract() != 0.0 {
            let source = self.profile_source(handle);
            self.emit(
                "error",
                "invalid-bounds",
                &source,
                "integer characteristic bounds must be integers".to_string(),
            );
            return 0;
        }
        let min = i32_value(minimum);
        let max = i32_value(maximum);
        if min > max {
            let source = self.profile_source(handle);
            self.emit(
                "error",
                "invalid-bounds",
                &source,
                format!("cannot bound characteristic {index} between {min} and {max}"),
            );
            return 0;
        }
        let value = self.integer(handle, index);
        if value < min {
            min
        } else if value > max {
            max
        } else {
            value
        }
    }

    pub fn string(&mut self, handle: usize, index: usize) -> String {
        let mut text = String::new();
        self.write_string(handle, index, |value| {
            text = value.to_string();
        });
        text
    }

    pub fn write_string<F: FnOnce(&str)>(&mut self, handle: usize, index: usize, write: F) {
        let Some(value) = self.value_checked(handle, index) else {
            return;
        };
        match value {
            CharacteristicValue::StringPtr(pointer) => {
                let text = self.string_target(pointer);
                write(&text);
            }
            _ => {
                let source = self.profile_source(handle);
                self.emit(
                    "error",
                    "wrong-type",
                    &source,
                    format!("characteristic {index} is not a string"),
                );
            }
        }
    }

    fn validate_filename(&self, character_file: &str) -> String {
        read_string(&encode_string(character_file))
    }

    fn load_skill(&mut self, character_file: &str, skill: f32) -> Result<usize, CharacterError> {
        let default_handle = self.load_cached(DEFAULT_CHARACTER, skill, false)?;
        let reload = self.reload_characters();
        let handle = self.load_cached(character_file, skill, reload)?;
        if default_handle != 0 && handle != 0 {
            let profile = self.profiles[handle].unwrap();
            let default_profile = self.profiles[default_handle].unwrap();
            self.with_defaults(profile, default_profile);
        }
        Ok(handle)
    }

    fn load_cached(
        &mut self,
        character_file: &str,
        skill: f32,
        reload: bool,
    ) -> Result<usize, CharacterError> {
        let free = self.free_handle();
        if free == 0 {
            return Ok(0);
        }
        if !reload {
            let cached = self.find_cached(character_file, skill);
            if cached != 0 {
                let filename = self.validate_filename(character_file);
                self.emit(
                    "info",
                    "loaded",
                    &filename,
                    format!(
                        "loaded cached skill {} from {}",
                        character_float_text(skill as f64),
                        filename
                    ),
                );
                return Ok(cached);
            }
        }
        let integer_skill = (skill + 0.5).trunc() as i32;
        let attempt = self.load_from_file(character_file, integer_skill)?;
        if let LoadAttempt::Loaded(allocation) = attempt {
            return Ok(self.store(
                allocation,
                free,
                "loaded",
                character_file,
                &format!("loaded skill {integer_skill}"),
            ));
        }
        let missing_filename = self.validate_filename(character_file);
        self.emit(
            "warning",
            "missing-skill",
            &missing_filename,
            format!("couldn't find skill {integer_skill} in {missing_filename}"),
        );
        if !reload {
            let cached_default = self.find_cached(DEFAULT_CHARACTER, skill);
            if cached_default != 0 {
                let filename = self.validate_filename(character_file);
                self.emit(
                    "info",
                    "fallback",
                    &filename,
                    format!("loaded cached default skill {integer_skill} from {filename}"),
                );
                return Ok(cached_default);
            }
        }
        let attempt = self.load_from_file(DEFAULT_CHARACTER, integer_skill)?;
        if let LoadAttempt::Loaded(allocation) = attempt {
            return Ok(self.store(
                allocation,
                free,
                "fallback",
                character_file,
                &format!("loaded default skill {integer_skill}"),
            ));
        }
        if !reload {
            let cached_any = self.find_cached(character_file, -1.0);
            if cached_any != 0 {
                let allocation = self.profiles[cached_any].unwrap();
                let filename = self.validate_filename(character_file);
                self.emit(
                    "info",
                    "fallback",
                    &filename,
                    format!(
                        "loaded cached skill {} from {}",
                        character_float_text(self.skill_of(allocation) as f64),
                        filename
                    ),
                );
                return Ok(cached_any);
            }
        }
        let attempt = self.load_from_file(character_file, -1)?;
        if let LoadAttempt::Loaded(allocation) = attempt {
            let skill_text = character_float_text(self.skill_of(allocation) as f64);
            return Ok(self.store(
                allocation,
                free,
                "fallback",
                character_file,
                &format!("loaded skill {skill_text}"),
            ));
        }
        if !reload {
            let cached_default_any = self.find_cached(DEFAULT_CHARACTER, -1.0);
            if cached_default_any != 0 {
                let allocation = self.profiles[cached_default_any].unwrap();
                let filename = self.validate_filename(character_file);
                self.emit(
                    "info",
                    "fallback",
                    &filename,
                    format!(
                        "loaded cached default skill {} from {}",
                        character_float_text(self.skill_of(allocation) as f64),
                        filename
                    ),
                );
                return Ok(cached_default_any);
            }
        }
        let attempt = self.load_from_file(DEFAULT_CHARACTER, -1)?;
        if let LoadAttempt::Loaded(allocation) = attempt {
            let skill_text = character_float_text(self.skill_of(allocation) as f64);
            return Ok(self.store(
                allocation,
                free,
                "fallback",
                character_file,
                &format!("loaded default skill {skill_text}"),
            ));
        }
        let filename = self.validate_filename(character_file);
        self.emit(
            "warning",
            "fallback",
            &filename,
            format!("couldn't load any skill from {filename}"),
        );
        Ok(0)
    }

    fn load_from_file(
        &mut self,
        character_file: &str,
        desired_skill: i32,
    ) -> Result<LoadAttempt, CharacterError> {
        let filename = self.validate_filename(character_file);
        let source = self.reader.borrow_mut().resolve_root(&filename);
        let Some(source) = source else {
            let current_filename = self.validate_filename(character_file);
            self.emit(
                "error",
                "missing-source",
                &current_filename,
                format!("counldn't load {current_filename}"),
            );
            return Ok(LoadAttempt::MissingSource);
        };
        let stored_filename = self.validate_filename(character_file);
        let reader_cell = Rc::clone(&self.reader);
        let resolve_impl = |request: &IncludeRequest| reader_cell.borrow().resolve(request);
        let bridge = ResolveClosure {
            resolve: &resolve_impl,
        };
        let row = reader_cell.borrow();
        let globals = row.globals();
        let mut reader = match ScriptSourceReader::open_with_globals(
            source,
            bridge,
            PreprocessorOptions::new(),
            Some(globals),
        ) {
            Ok(reader) => reader,
            Err(failure) => {
                return Err(CharacterError {
                    diagnostic: CharacterDiagnostic::new(
                        "error",
                        "parse-error",
                        &filename,
                        failure,
                    ),
                })
            }
        };
        let allocation = self
            .memory
            .allocate(PROFILE_BYTES, BlockKind::Heap, true, None)
            .expect("character profile");
        if encode_string(&stored_filename).len() >= MAX_QPATH {
            let issue = CharacterDiagnostic::new(
                "error",
                "invalid-input",
                &stored_filename,
                "character filename copy exceeds MAX_QPATH destination".to_string(),
            );
            self.record(issue.clone());
            return Err(CharacterError { diagnostic: issue });
        }
        self.set_filename(allocation, &stored_filename);
        let result = self.parse_tokens(&filename, allocation, desired_skill, &mut reader);
        reader.dispose();
        match result {
            LoadAttempt::Loaded(_) => Ok(result),
            _ => {
                self.free_profile(allocation);
                Ok(match result {
                    LoadAttempt::Loaded(_) => unreachable!(),
                    LoadAttempt::MissingSource => LoadAttempt::MissingSource,
                    LoadAttempt::MissingSkill => LoadAttempt::MissingSkill,
                    LoadAttempt::ParseError => LoadAttempt::ParseError,
                })
            }
        }
    }

    fn parse_error(
        &mut self,
        reader: &ScriptSourceReader<'static, ResolveClosure<'_>>,
        filename: &str,
        message: &str,
        token: Option<&ScriptTokenRecord>,
    ) -> LoadAttempt {
        let location = SourceLocation {
            path: reader.current_script_filename(),
            line: reader.position().1,
            column: token.map(|record| record.location_column).unwrap_or(1),
        };
        let mut issue =
            CharacterDiagnostic::new("error", "parse-error", filename, message.to_string());
        issue.location = Some(location);
        self.record(issue);
        LoadAttempt::ParseError
    }

    fn parse_tokens(
        &mut self,
        filename: &str,
        allocation: BotMemoryAllocation,
        desired_skill: i32,
        reader: &mut ScriptSourceReader<'static, ResolveClosure<'_>>,
    ) -> LoadAttempt {
        let next = |reader: &mut ScriptSourceReader<'static, ResolveClosure<'_>>| -> Option<ScriptTokenRecord> {
            match reader.next() {
                Ok(next) => next,
                Err(failure) => {
                    if reader.is_source_failure(&failure) {
                        None
                    } else {
                        panic!("{}", failure.diagnostic.message);
                    }
                }
            }
        };
        loop {
            let Some(definition) = next(reader) else {
                return LoadAttempt::MissingSkill;
            };
            let is_skill =
                matches!(&definition.token, ScriptToken::Name { value, .. } if value == "skill");
            if !is_skill {
                let text = token_text(&definition);
                return self.parse_error(
                    reader,
                    filename,
                    &format!("unknown definition {text}\n"),
                    Some(&definition),
                );
            }
            let Some(skill_token) = next(reader) else {
                return self.parse_error(reader, filename, "couldn't read expected token", None);
            };
            if kind_of(&skill_token) != 3 {
                return self.parse_error(
                    reader,
                    filename,
                    &format!("expected a number, found {}", token_text(&skill_token)),
                    Some(&skill_token),
                );
            }
            let skill_value = number_parts(&skill_token).1;
            let Some(open) = next(reader) else {
                return self.parse_error(reader, filename, "couldn't find expected {", None);
            };
            if !is_punctuation(&open, 46) {
                return self.parse_error(
                    reader,
                    filename,
                    &format!("expected {{, found {}", token_text(&open)),
                    Some(&open),
                );
            }
            if desired_skill < 0 || skill_value == desired_skill {
                self.set_skill(allocation, skill_value as f32);
                loop {
                    let Some(index_token) = next(reader) else {
                        self.parse_error(reader, filename, "couldn't read expected token", None);
                        return LoadAttempt::Loaded(allocation);
                    };
                    if is_punctuation(&index_token, 47) {
                        return LoadAttempt::Loaded(allocation);
                    }
                    if kind_of(&index_token) != 3
                        || number_parts(&index_token).0 & NUMBER_INTEGER == 0
                    {
                        return self.parse_error(
                            reader,
                            filename,
                            &format!(
                                "expected integer index, found {}\n",
                                token_text(&index_token)
                            ),
                            Some(&index_token),
                        );
                    }
                    let index = number_parts(&index_token).1;
                    if index < 0 || index > MAX_CHARACTERISTICS as i32 {
                        return self.parse_error(
                            reader,
                            filename,
                            &format!(
                                "characteristic index out of range [0, {}]\n",
                                MAX_CHARACTERISTICS
                            ),
                            Some(&index_token),
                        );
                    }
                    let index = index as usize;
                    if self.value(allocation, index).is_some() {
                        return self.parse_error(
                            reader,
                            filename,
                            &format!("characteristic {index} already initialized\n"),
                            Some(&index_token),
                        );
                    }
                    let Some(value_token) = next(reader) else {
                        return self.parse_error(
                            reader,
                            filename,
                            "couldn't read expected token",
                            None,
                        );
                    };
                    match &value_token.token {
                        ScriptToken::Number {
                            flags,
                            integer_value,
                            float_value,
                            ..
                        } => {
                            if flags & NUMBER_FLOAT != 0 {
                                let value = f32_value(*float_value);
                                if !value.is_finite() {
                                    return self.parse_error(
                                        reader,
                                        filename,
                                        "non-finite characteristic float",
                                        Some(&value_token),
                                    );
                                }
                                self.set_value(
                                    allocation,
                                    index,
                                    &CharacteristicValue::Float(value),
                                    false,
                                );
                            } else {
                                self.set_value(
                                    allocation,
                                    index,
                                    &CharacteristicValue::Integer(i32_value(
                                        *integer_value as i32 as f64,
                                    )),
                                    false,
                                );
                            }
                        }
                        ScriptToken::String { value, .. } | ScriptToken::Literal { value, .. } => {
                            self.set_string_value(allocation, index, value, false);
                        }
                        _ => {
                            return self.parse_error(
                                reader,
                                filename,
                                &format!(
                                    "expected integer, float or string, found {}\n",
                                    token_text(&value_token)
                                ),
                                Some(&value_token),
                            );
                        }
                    }
                }
            }
            let mut depth = 1;
            while depth > 0 {
                let Some(token) = next(reader) else {
                    return self.parse_error(
                        reader,
                        filename,
                        "couldn't read expected token",
                        None,
                    );
                };
                if is_punctuation(&token, 46) {
                    depth += 1;
                } else if is_punctuation(&token, 47) {
                    depth -= 1;
                }
            }
        }
    }

    fn with_defaults(&mut self, profile: BotMemoryAllocation, defaults: BotMemoryAllocation) {
        for index in 0..MAX_CHARACTERISTICS {
            if self.value(profile, index).is_some() {
                continue;
            }
            let Some(value) = self.value(defaults, index) else {
                continue;
            };
            match value {
                CharacteristicValue::Integer(inner) => {
                    self.set_value(profile, index, &CharacteristicValue::Integer(inner), true)
                }
                CharacteristicValue::Float(inner) => {
                    self.set_value(profile, index, &CharacteristicValue::Float(inner), true)
                }
                CharacteristicValue::StringPtr(pointer) => {
                    let text = self.string_target(pointer);
                    self.set_string_value(profile, index, &text, true);
                }
            }
        }
    }

    fn interpolate(
        &mut self,
        first_handle: usize,
        second_handle: usize,
        desired_skill: f32,
    ) -> usize {
        let Some(first) = self.profiles.get(first_handle).copied().flatten() else {
            return 0;
        };
        let Some(second) = self.profiles.get(second_handle).copied().flatten() else {
            return 0;
        };
        let handle = self.free_handle();
        if handle == 0 {
            return 0;
        }
        let allocation = self
            .memory
            .allocate(PROFILE_BYTES, BlockKind::Heap, true, None)
            .expect("character profile");
        self.set_skill(allocation, desired_skill);
        let filename = self.filename_of(first);
        self.set_filename(allocation, &filename);
        self.profiles[handle] = Some(allocation);
        let scale = f32_value(
            f32_value(desired_skill as f64 - self.skill_of(first) as f64) as f64
                / f32_value(self.skill_of(second) as f64 - self.skill_of(first) as f64) as f64,
        );
        for index in 0..MAX_CHARACTERISTICS {
            let lower = self.value(first, index);
            let upper = self.value(second, index);
            if let (
                Some(CharacteristicValue::Float(lower_value)),
                Some(CharacteristicValue::Float(upper_value)),
            ) = (lower, upper)
            {
                let delta = f32_value(upper_value as f64 - lower_value as f64);
                let interpolated =
                    f32_value(lower_value as f64 + f32_value(delta as f64 * scale as f64) as f64);
                self.set_value(
                    allocation,
                    index,
                    &CharacteristicValue::Float(interpolated),
                    false,
                );
            } else {
                match lower {
                    Some(CharacteristicValue::Integer(inner)) => {
                        self.set_value(
                            allocation,
                            index,
                            &CharacteristicValue::Integer(inner),
                            true,
                        );
                    }
                    Some(CharacteristicValue::StringPtr(pointer)) => {
                        let text = self.string_target(pointer);
                        self.set_string_value(allocation, index, &text, true);
                    }
                    _ => {}
                }
            }
        }
        handle
    }

    fn find_cached(&mut self, character_file: &str, skill: f32) -> usize {
        for handle in 1..=MAX_CHARACTER_HANDLES {
            let Some(allocation) = self.profiles[handle] else {
                continue;
            };
            let filename = self.validate_filename(character_file);
            if self.filename_of(allocation) == filename
                && (skill < 0.0 || (self.skill_of(allocation) - skill).abs() < 0.01)
            {
                return handle;
            }
        }
        0
    }

    fn free_handle(&self) -> usize {
        for handle in 1..=MAX_CHARACTER_HANDLES {
            if self.profiles[handle].is_none() {
                return handle;
            }
        }
        0
    }

    fn store(
        &mut self,
        allocation: BotMemoryAllocation,
        handle: usize,
        code: &str,
        character_file: &str,
        message: &str,
    ) -> usize {
        self.profiles[handle] = Some(allocation);
        let filename = self.validate_filename(character_file);
        self.emit(
            "info",
            code,
            &filename,
            format!("{message} from {filename}"),
        );
        handle
    }

    fn profile(&mut self, handle: usize) -> Option<BotMemoryAllocation> {
        if handle == 0 || handle > MAX_CHARACTER_HANDLES {
            self.emit(
                "fatal",
                "invalid-handle",
                "<character-library>",
                format!("character handle {handle} out of range"),
            );
            return None;
        }
        let Some(allocation) = self.profiles.get(handle).copied().flatten() else {
            self.emit(
                "fatal",
                "invalid-handle",
                "<character-library>",
                format!("invalid character {handle}"),
            );
            return None;
        };
        Some(allocation)
    }

    fn value_checked(&mut self, handle: usize, index: usize) -> Option<CharacteristicValue> {
        let allocation = self.profile(handle)?;
        if index >= MAX_CHARACTERISTICS {
            let filename = self.filename_of(allocation);
            self.emit(
                "error",
                "invalid-index",
                &filename,
                format!("characteristic {index} does not exist"),
            );
            return None;
        }
        let value = self.value(allocation, index);
        if value.is_none() {
            let filename = self.filename_of(allocation);
            self.emit(
                "error",
                "uninitialized",
                &filename,
                format!("characteristic {index} is not initialized"),
            );
        }
        value
    }

    fn profile_source(&self, handle: usize) -> String {
        self.profiles
            .get(handle)
            .copied()
            .flatten()
            .map(|allocation| self.filename_of(allocation))
            .unwrap_or_else(|| "<character-library>".to_string())
    }

    pub fn checkpoint(&self, memory: &BotMemoryCapture) -> serde_json::Value {
        let mut strings = Vec::new();
        for (pointer, allocation) in self.strings.allocations.iter() {
            strings.push(serde_json::json!({
                "pointer": pointer,
                "allocation": memory.reference(*allocation).expect("string ref"),
            }));
        }
        let profiles: Vec<_> = self
            .profiles
            .iter()
            .map(|profile| match profile {
                None => serde_json::Value::Null,
                Some(allocation) => {
                    serde_json::json!(memory.reference(*allocation).expect("profile ref"))
                }
            })
            .collect();
        serde_json::json!({
            "generation": self.generation,
            "reported": serde_json::Value::Array(
                self.reported
                    .iter()
                    .map(|issue| {
                        serde_json::json!({
                            "severity": issue.severity,
                            "code": issue.code,
                            "source": issue.source,
                            "message": issue.message,
                            "location": match &issue.location {
                                None => serde_json::Value::Null,
                                Some(location) => serde_json::json!({
                                    "path": location.path,
                                    "line": location.line,
                                    "column": location.column,
                                }),
                            },
                        })
                    })
                    .collect(),
            ),
            "nextPointer": self.strings.next_pointer,
            "strings": strings,
            "profiles": profiles,
        })
    }

    pub fn restore(
        &mut self,
        value: &serde_json::Value,
        restore: &BotMemoryRestore,
    ) -> Result<(), String> {
        if self.profiles.iter().any(|profile| profile.is_some())
            || !self.strings.allocations.is_empty()
        {
            return Err("Invalid bot character restoration".to_string());
        }
        let reader = SaveReader::with_path(value, "bot.characters");
        let generation = reader
            .field("generation")
            .and_then(|field| field.integer(0))
            .map_err(|e| e.to_string())?;
        let next_pointer = reader
            .field("nextPointer")
            .and_then(|field| field.integer(1))
            .map_err(|e| e.to_string())?;
        let reported = reader
            .field("reported")
            .map_err(|e| e.to_string())?
            .list(|entry| {
                let severity = entry
                    .field("severity")?
                    .choice(&["info", "warning", "error", "fatal"])?;
                let code = entry.field("code")?.choice(&[
                    "loaded",
                    "missing-source",
                    "missing-skill",
                    "fallback",
                    "parse-error",
                    "invalid-input",
                    "invalid-handle",
                    "invalid-index",
                    "uninitialized",
                    "wrong-type",
                    "invalid-bounds",
                    "unsupported-log-format",
                ])?;
                let source = entry.field("source")?.string()?;
                let message = entry.field("message")?.string()?;
                let location = entry.field("location")?.nullable(|site| {
                    Ok(SourceLocation {
                        path: site.field("path")?.string()?,
                        line: site.field("line")?.integer(i64::MIN)? as i32,
                        column: site.field("column")?.integer(i64::MIN)? as i32,
                    })
                })?;
                let mut issue = CharacterDiagnostic::new(&severity, &code, &source, message);
                issue.location = location;
                Ok(issue)
            })
            .map_err(|e| e.to_string())?;
        let strings_field = reader.field("strings").map_err(|e| e.to_string())?;
        let entries = strings_field
            .list(|entry| {
                let pointer = entry.field("pointer")?.integer(1)?;
                let allocation = entry.field("allocation")?.integer(0)?;
                Ok((pointer, allocation))
            })
            .map_err(|e| e.to_string())?;
        let profiles_field = reader.field("profiles").map_err(|e| e.to_string())?;
        let profiles = profiles_field
            .list(|cell| cell.nullable(|entry| entry.integer(0)))
            .map_err(|e| e.to_string())?;
        if profiles.len() != MAX_CHARACTER_HANDLES + 1
            || profiles.first() != Some(&None)
            || generation < 0
            || !(1..=0x100000000).contains(&next_pointer)
        {
            return Err("Invalid bot character restoration".to_string());
        }
        for (pointer, allocation_ref) in entries {
            if pointer < 1
                || pointer >= next_pointer
                || pointer > 0xffff_ffff
                || self.strings.allocations.contains_key(&(pointer as u32))
            {
                return Err("Invalid saved bot character string pointer".to_string());
            }
            let allocation = restore.allocation(allocation_ref as usize)?;
            if !self.memory.bytes(allocation).contains(&0) {
                return Err("Saved bot character string is unterminated".to_string());
            }
            self.strings.allocations.insert(pointer as u32, allocation);
        }
        for (index, reference) in profiles.iter().enumerate() {
            let Some(reference) = reference else {
                continue;
            };
            let allocation = restore.allocation(*reference as usize)?;
            if self.memory.bytes(allocation).len() != PROFILE_BYTES {
                return Err("Saved bot character allocation size mismatch".to_string());
            }
            for characteristic in 0..STORED_CHARACTERISTICS {
                let _ = self.value(allocation, characteristic);
            }
            self.profiles[index] = Some(allocation);
        }
        self.strings.next_pointer = next_pointer as u64;
        self.generation = generation;
        self.reported.extend(reported);
        Ok(())
    }
}

fn token_text(record: &ScriptTokenRecord) -> String {
    match &record.token {
        ScriptToken::Primitive { text, .. } => text.clone(),
        ScriptToken::String { text, .. } => text.clone(),
        ScriptToken::Literal { text, .. } => text.clone(),
        ScriptToken::Number { text, .. } => text.clone(),
        ScriptToken::Name { text, .. } => text.clone(),
        ScriptToken::Punctuation { text, .. } => text.clone(),
    }
}

fn kind_of(record: &ScriptTokenRecord) -> u8 {
    match &record.token {
        ScriptToken::Primitive { kind, .. } => *kind,
        ScriptToken::String { kind, .. } => *kind,
        ScriptToken::Literal { kind, .. } => *kind,
        ScriptToken::Number { kind, .. } => *kind,
        ScriptToken::Name { kind, .. } => *kind,
        ScriptToken::Punctuation { kind, .. } => *kind,
    }
}

fn number_parts(record: &ScriptTokenRecord) -> (i32, i32, f64) {
    match &record.token {
        ScriptToken::Number {
            flags,
            integer_value,
            float_value,
            ..
        } => (*flags, *integer_value as i32, *float_value),
        _ => (0, 0, 0.0),
    }
}

fn is_punctuation(record: &ScriptTokenRecord, punctuation: i32) -> bool {
    matches!(&record.token, ScriptToken::Punctuation { punctuation: value, .. } if *value == punctuation)
}
