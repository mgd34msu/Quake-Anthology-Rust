// SPDX-License-Identifier: GPL-2.0-or-later
//! Bot goal queues and level items translated from id Software's
//! `code/botlib/be_ai_goal.c` and `code/game/be_ai_goal.h`.
//! Port of `bots/behavior/library/goals.ts`.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use quake_contracts::identity::ActorId;
use quake_contracts::math::{Bounds, Vec3};
use quake_persistence::save_value::SaveReader;

use crate::behavior::library::bsp_entities::{AasBspEntities, BspKey};
use crate::behavior::library::memory::{
    BlockKind, BotMemory, BotMemoryAllocation, BotMemoryCapture, BotMemoryCheckpoint,
    BotMemoryRestore,
};
use crate::behavior::library::script_sources::BotScriptSources;
use crate::behavior::library::structure::{StructureReader, StructureTokenSource};
use crate::behavior::library::weights::{
    BotRandom, ConfigHandle, WeightConfigStore, WeightInventory, WeightLoadFailure,
};
use crate::behavior::library::SharedOrBorrowed;
use crate::legacy_script::lexer::{ScriptDiagnostic, ScriptLanguageError};
use crate::legacy_script::preprocessor::PreprocessorOptions;
use crate::legacy_script::token_memory::{ScriptToken, ScriptTokenRecord};

pub const GOAL_FLAG_ITEM: i32 = 1;
pub const GOAL_FLAG_ROAM: i32 = 2;
pub const GOAL_FLAG_DROPPED: i32 = 4;

pub const GOAL_ERROR_NONE: i32 = 0;
pub const GOAL_ERROR_CANNOT_LOAD_ITEM_WEIGHTS: i32 = 9;
pub const GOAL_ERROR_CANNOT_LOAD_ITEM_CONFIG: i32 = 10;

pub const MAX_GOAL_STATES: usize = 64;
pub const MAX_GOAL_STACK: usize = 8;
pub const MAX_AVOID_GOALS: usize = 256;
pub const SOURCE_GOAL_NUMBER_MIN: i32 = 0x4000_0000;

const ITEM_CONFIG_BYTES: usize = 8;
const ITEM_INFO_BYTES: usize = 236;
const LEVEL_ITEM_BYTES: usize = 60;
const MAP_LOCATION_BYTES: usize = 148;
const CAMP_SPOT_BYTES: usize = 164;
const GOAL_BYTES: usize = 56;
const GOAL_STACK_OFFSET: usize = 16;
const GOAL_STACK_TOP_OFFSET: usize = GOAL_STACK_OFFSET + MAX_GOAL_STACK * GOAL_BYTES;
const AVOID_GOALS_OFFSET: usize = GOAL_STACK_TOP_OFFSET + 4;
const AVOID_TIMES_OFFSET: usize = AVOID_GOALS_OFFSET + MAX_AVOID_GOALS * 4;
const GOAL_STATE_BYTES: usize = AVOID_TIMES_OFFSET + MAX_AVOID_GOALS * 4;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BotGoal {
    pub origin: Vec3,
    pub area: i32,
    pub mins: Vec3,
    pub maxs: Vec3,
    pub entity: i32,
    pub number: i32,
    pub flags: i32,
    pub item_info: i32,
}

impl BotGoal {
    pub fn blank() -> BotGoal {
        BotGoal {
            origin: Vec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            area: 0,
            mins: Vec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            maxs: Vec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            entity: 0,
            number: 0,
            flags: 0,
            item_info: 0,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ItemInfo {
    pub classname: String,
    pub name: String,
    pub model: String,
    pub model_index: i32,
    pub type_: i32,
    pub index: i32,
    pub respawn_time: f64,
    pub mins: Vec3,
    pub maxs: Vec3,
    pub number: i32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct GoalDiagnostic {
    pub severity: String,
    pub message: String,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GoalEntityInfo {
    pub type_: i32,
    pub model_index: i32,
    pub origin: Vec3,
    pub last_visible_origin: Vec3,
    pub last_update_time: f64,
}

pub trait GoalWorldHost {
    fn trace(
        &self,
        start: Vec3,
        end: Vec3,
        bounds: Option<Bounds>,
        pass_entity: i32,
        mask: i32,
    ) -> f64;
    fn point_contents(&self, point: Vec3) -> i32;
    fn next_entity(&self, after: i32) -> i32;
    fn entity_info(&self, entity: i32) -> GoalEntityInfo;
}

pub struct GoalAreaInfo {
    pub contents: i32,
    pub reachable_area_count: i32,
}

pub struct DropToFloorResult {
    pub origin: Vec3,
    pub success: bool,
}

pub struct BestReachableResult {
    pub area: i32,
    pub origin: Vec3,
}

pub enum RouteResult {
    Found(f64),
    Unreachable,
}

pub trait GoalNavigation {
    fn area(&self, number: i32) -> Option<GoalAreaInfo>;
    fn best_reachable_from_jump_pad_area(&self, origin: Vec3, bounds: Bounds) -> i32;
    fn drop_to_floor(&self, origin: Vec3, bounds: Bounds) -> DropToFloorResult;
    fn best_reachable_area(&self, origin: Vec3, bounds: Bounds) -> BestReachableResult;
    fn reachability_area(&self, origin: Vec3, client: i32) -> i32;
    fn route(&self, area: i32, origin: Vec3, goal_area: i32, travel_flags: i32) -> RouteResult;
}

#[derive(Clone, Debug)]
pub struct SourcePickupGoal {
    pub actor: ActorId,
    pub entity: i32,
    pub origin: Vec3,
    pub bounds: Bounds,
    pub name: String,
    pub utility: f64,
}

pub trait SourcePickupGoals {
    fn owns_item_goal(&self, client: i32, entity: i32) -> bool;
    fn candidates(&self, client: i32) -> Vec<SourcePickupGoal>;
    fn inspect(&self, client: i32, actor: &ActorId) -> Option<SourcePickupGoal>;
}

#[derive(Clone)]
pub struct GoalWorld {
    pub source_pickups: Option<Rc<dyn SourcePickupGoals>>,
    pub bsp_entities: Rc<AasBspEntities>,
    pub navigation: Option<Rc<dyn GoalNavigation>>,
    pub host: Rc<dyn GoalWorldHost>,
    pub point_area: Rc<dyn Fn(Vec3) -> i32>,
}

fn f(value: f64) -> f64 {
    value as f32 as f64
}

fn vec3(x: f32, y: f32, z: f32) -> Vec3 {
    Vec3 { x, y, z }
}

fn add3(a: Vec3, b: Vec3) -> Vec3 {
    vec3(a.x + b.x, a.y + b.y, a.z + b.z)
}

fn sub3(a: Vec3, b: Vec3) -> Vec3 {
    vec3(a.x - b.x, a.y - b.y, a.z - b.z)
}

fn scale3(a: Vec3, scale: f32) -> Vec3 {
    vec3(a.x * scale, a.y * scale, a.z * scale)
}

fn length3(a: Vec3) -> f32 {
    (a.x * a.x + a.y * a.y + a.z * a.z).sqrt()
}

fn same_vector(a: Vec3, b: Vec3) -> bool {
    a.x == b.x && a.y == b.y && a.z == b.z
}

fn finite_float(value: f64, name: &str) -> f64 {
    let result = f(value);
    if !result.is_finite() {
        panic!("{name} must be finite float32");
    }
    result
}

pub fn is_source_goal_number(number: i32) -> bool {
    number >= SOURCE_GOAL_NUMBER_MIN
}

fn get_i32(memory: &BotMemory, allocation: BotMemoryAllocation, offset: usize) -> i32 {
    let bytes = memory.bytes(allocation);
    i32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap())
}

fn get_u32(memory: &BotMemory, allocation: BotMemoryAllocation, offset: usize) -> u32 {
    let bytes = memory.bytes(allocation);
    u32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap())
}

fn set_i32(memory: &mut BotMemory, allocation: BotMemoryAllocation, offset: usize, value: i32) {
    memory.bytes_mut(allocation)[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
}

fn set_u32(memory: &mut BotMemory, allocation: BotMemoryAllocation, offset: usize, value: u32) {
    memory.bytes_mut(allocation)[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
}

fn get_f32(memory: &BotMemory, allocation: BotMemoryAllocation, offset: usize) -> f32 {
    let bytes = memory.bytes(allocation);
    f32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap())
}

fn set_f32(memory: &mut BotMemory, allocation: BotMemoryAllocation, offset: usize, value: f32) {
    memory.bytes_mut(allocation)[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
}

fn get_vec3(memory: &BotMemory, allocation: BotMemoryAllocation, offset: usize) -> Vec3 {
    vec3(
        get_f32(memory, allocation, offset),
        get_f32(memory, allocation, offset + 4),
        get_f32(memory, allocation, offset + 8),
    )
}

fn set_vec3(memory: &mut BotMemory, allocation: BotMemoryAllocation, offset: usize, value: Vec3) {
    set_f32(memory, allocation, offset, value.x);
    set_f32(memory, allocation, offset + 4, value.y);
    set_f32(memory, allocation, offset + 8, value.z);
}

fn get_text(
    memory: &BotMemory,
    allocation: BotMemoryAllocation,
    offset: usize,
    length: usize,
) -> String {
    let bytes = memory.bytes(allocation);
    let mut text = String::new();
    for index in 0..length {
        let byte = bytes[offset + index];
        if byte == 0 {
            break;
        }
        text.push(byte as char);
    }
    text
}

fn set_text(
    memory: &mut BotMemory,
    allocation: BotMemoryAllocation,
    offset: usize,
    length: usize,
    value: &str,
) {
    let bytes = memory.bytes_mut(allocation);
    for slot in &mut bytes[offset..offset + length] {
        *slot = 0;
    }
    for (index, character) in value.chars().enumerate() {
        if index + 1 >= length {
            break;
        }
        let code = character as u32;
        if code == 0 {
            break;
        }
        if code > 255 {
            panic!("item configuration strings require source bytes");
        }
        bytes[offset + index] = code as u8;
    }
}

fn set_bytes(memory: &mut BotMemory, allocation: BotMemoryAllocation, offset: usize, value: &[u8]) {
    memory.bytes_mut(allocation)[offset..offset + value.len()].copy_from_slice(value);
}

/// Item configuration (32-bit itemconfig_t + iteminfo_t cells).
pub struct ItemConfig {
    pub path: String,
    allocation: BotMemoryAllocation,
    memory: Rc<RefCell<BotMemory<'static>>>,
    diagnostics: Vec<ScriptDiagnostic>,
}

impl ItemConfig {
    pub fn allocation(&self) -> BotMemoryAllocation {
        self.allocation
    }

    pub fn diagnostics(&self) -> Vec<ScriptDiagnostic> {
        self.diagnostics.clone()
    }

    pub fn count(&self) -> i32 {
        get_i32(&self.memory.borrow(), self.allocation, 0)
    }

    pub fn item(&self, index: usize) -> ItemInfo {
        self.item_at(ITEM_CONFIG_BYTES + index * ITEM_INFO_BYTES)
    }

    fn item_at(&self, offset: usize) -> ItemInfo {
        let memory = self.memory.borrow();
        ItemInfo {
            classname: get_text(&memory, self.allocation, offset, 32),
            name: get_text(&memory, self.allocation, offset + 32, 80),
            model: get_text(&memory, self.allocation, offset + 112, 80),
            model_index: get_i32(&memory, self.allocation, offset + 192),
            type_: get_i32(&memory, self.allocation, offset + 196),
            index: get_i32(&memory, self.allocation, offset + 200),
            respawn_time: get_f32(&memory, self.allocation, offset + 204) as f64,
            mins: get_vec3(&memory, self.allocation, offset + 208),
            maxs: get_vec3(&memory, self.allocation, offset + 220),
            number: get_i32(&memory, self.allocation, offset + 232),
        }
    }

    pub fn items(&self) -> Vec<ItemInfo> {
        let count = self.count();
        if count < 0
            || ITEM_CONFIG_BYTES + count as usize * ITEM_INFO_BYTES
                > self.memory.borrow().bytes(self.allocation).len()
        {
            panic!("item count exceeds its allocation");
        }
        (0..count as usize).map(|index| self.item(index)).collect()
    }

    pub fn free(&mut self) {
        self.memory
            .borrow_mut()
            .free(Some(self.allocation))
            .expect("item config allocation");
    }
}

pub fn bind_item_config(
    memory: Rc<RefCell<BotMemory<'static>>>,
    allocation: BotMemoryAllocation,
    path: String,
    diagnostics: Vec<ScriptDiagnostic>,
) -> ItemConfig {
    if get_i32(&memory.borrow(), allocation, 0) < 0
        || ITEM_CONFIG_BYTES + get_i32(&memory.borrow(), allocation, 0) as usize * ITEM_INFO_BYTES
            > memory.borrow().bytes(allocation).len()
    {
        panic!("Saved item count exceeds allocation");
    }
    ItemConfig {
        path,
        allocation,
        memory,
        diagnostics,
    }
}

#[derive(Debug)]
pub enum ItemFailure {
    Language(ScriptLanguageError),
    Message(String),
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

pub struct ItemConfigTokens<'a, R: crate::legacy_script::preprocessor::IncludeResolver> {
    source: &'a mut crate::legacy_script::preprocessor::ScriptSourceReader<'static, R>,
    unread: Option<ScriptTokenRecord>,
}

impl<'a, R: crate::legacy_script::preprocessor::IncludeResolver> ItemConfigTokens<'a, R> {
    pub fn new(
        source: &'a mut crate::legacy_script::preprocessor::ScriptSourceReader<'static, R>,
    ) -> ItemConfigTokens<'a, R> {
        ItemConfigTokens {
            source,
            unread: None,
        }
    }

    pub fn diagnostics(&self) -> Vec<ScriptDiagnostic> {
        self.source.diagnostics().to_vec()
    }

    pub fn next_token(&mut self) -> Option<ScriptTokenRecord> {
        if let Some(record) = self.unread.take() {
            return Some(record);
        }
        match self.source.next() {
            Ok(next) => next,
            Err(failure) => {
                if self.source.is_source_failure(&failure) {
                    None
                } else {
                    panic!("{}", failure.diagnostic.message);
                }
            }
        }
    }

    pub fn dispose(&mut self) {
        self.source.dispose();
    }
}

impl<'a, R: crate::legacy_script::preprocessor::IncludeResolver> StructureTokenSource
    for ItemConfigTokens<'a, R>
{
    fn next(&mut self) -> Option<ScriptTokenRecord> {
        self.next_token()
    }

    fn unread(&mut self, record: &ScriptTokenRecord) {
        self.unread = Some(record.clone());
    }
}

fn overlay(previous: Vec3, values: &[f64]) -> Vec3 {
    vec3(
        values.first().copied().unwrap_or(previous.x as f64) as f32,
        values.get(1).copied().unwrap_or(previous.y as f64) as f32,
        values.get(2).copied().unwrap_or(previous.z as f64) as f32,
    )
}

fn config_error(
    message: &str,
    path: &str,
    line: i32,
    column: i32,
    diagnostics: Vec<ScriptDiagnostic>,
) -> ItemFailure {
    let diagnostic = ScriptDiagnostic {
        severity: "error".to_string(),
        message: message.to_string(),
        path: path.to_string(),
        line,
        column,
    };
    let mut all = diagnostics;
    all.push(diagnostic.clone());
    ItemFailure::Language(ScriptLanguageError {
        diagnostic,
        diagnostics: all,
    })
}

pub fn load_item_config(
    sources: &mut BotScriptSources,
    path: &str,
    maximum: Option<i64>,
    options: PreprocessorOptions<'_>,
    memory: &Rc<RefCell<BotMemory<'static>>>,
    report: &mut dyn FnMut(&[GoalDiagnostic]) -> bool,
) -> Result<ItemConfig, ItemFailure> {
    let maximum_i64 = maximum.unwrap_or(256);
    if !(0..=0x7fff_ffff).contains(&maximum_i64) {
        panic!("maximum item definitions must be a nonnegative signed 32-bit integer");
    }
    let maximum = maximum_i64 as usize;
    let Some(root) = sources.resolve_root(path) else {
        let _ = report(&[GoalDiagnostic {
            severity: "error".to_string(),
            message: format!("counldn't load {path}\n"),
        }]);
        return Err(config_error(
            &format!("couldn't load {path}"),
            path,
            1,
            1,
            Vec::new(),
        ));
    };
    let canonical = root.path.clone();
    let mut reader = sources
        .open_reader(root, options)
        .map_err(ItemFailure::Message)?;
    let mut seen: Vec<ScriptDiagnostic> = Vec::new();
    let mut report_diagnostics = |diagnostics: &[ScriptDiagnostic]| {
        let mut fresh = Vec::new();
        for diagnostic in diagnostics {
            if !seen.contains(diagnostic) {
                fresh.push(diagnostic.clone());
            }
        }
        seen.extend(fresh.iter().cloned());
        if !fresh.is_empty() {
            let mapped: Vec<GoalDiagnostic> = fresh
                .iter()
                .map(|diagnostic| GoalDiagnostic {
                    severity: diagnostic.severity.clone(),
                    message: format!(
                        "file {}, line {}: {}\n",
                        diagnostic.path, diagnostic.line, diagnostic.message
                    ),
                })
                .collect();
            let _ = report(&mapped);
        }
    };
    report_diagnostics(reader.diagnostics());
    let allocation = {
        let mut guard = memory.borrow_mut();
        let allocation = guard
            .allocate(
                ITEM_CONFIG_BYTES + maximum * ITEM_INFO_BYTES,
                BlockKind::Hunk,
                true,
                None,
            )
            .expect("item config allocation");
        set_u32(&mut guard, allocation, 4, ITEM_CONFIG_BYTES as u32);
        allocation
    };
    let parse_result = parse_items(&mut reader, &canonical, maximum, memory, allocation);
    let mut diagnostics = reader.diagnostics().to_vec();
    if let Err(ItemFailure::Language(failure)) = &parse_result {
        for diagnostic in &failure.diagnostics {
            if !diagnostics.contains(diagnostic) {
                diagnostics.push(diagnostic.clone());
            }
        }
        if !diagnostics.contains(&failure.diagnostic) {
            diagnostics.push(failure.diagnostic.clone());
        }
        report_diagnostics(&diagnostics);
    }
    report_diagnostics(reader.diagnostics());
    reader.dispose();
    match parse_result {
        Ok(count) => {
            if count == 0 {
                let _ = report(&[GoalDiagnostic {
                    severity: "warning".to_string(),
                    message: "no item info loaded\n".to_string(),
                }]);
                diagnostics.push(ScriptDiagnostic {
                    severity: "warning".to_string(),
                    message: "no item info loaded".to_string(),
                    path: canonical.clone(),
                    line: 1,
                    column: 1,
                });
            }
            let _ = report(&[GoalDiagnostic {
                severity: "message".to_string(),
                message: format!("loaded {path}\n"),
            }]);
            Ok(bind_item_config(
                Rc::clone(memory),
                allocation,
                canonical,
                diagnostics,
            ))
        }
        Err(failure) => {
            memory
                .borrow_mut()
                .free(Some(allocation))
                .expect("item config allocation");
            Err(failure)
        }
    }
}

fn parse_items(
    reader: &mut crate::legacy_script::preprocessor::ScriptSourceReader<
        'static,
        crate::behavior::library::script_sources::BotScriptResolver,
    >,
    path: &str,
    maximum: usize,
    memory: &Rc<RefCell<BotMemory<'static>>>,
    allocation: BotMemoryAllocation,
) -> Result<usize, ItemFailure> {
    let mut tokens = ItemConfigTokens::new(reader);
    let mut count = 0usize;
    while let Some(record) = tokens.next_token() {
        let text = token_text(&record.token);
        if text != "iteminfo" {
            return Err(config_error(
                &format!("unknown definition {text}\n"),
                &record.location_path,
                record.location_line,
                record.location_column,
                tokens.diagnostics(),
            ));
        }
        if count >= maximum {
            return Err(config_error(
                &format!("more than {maximum} item info defined\n"),
                &record.location_path,
                record.location_line,
                record.location_column,
                tokens.diagnostics(),
            ));
        }
        let offset = ITEM_CONFIG_BYTES + count * ITEM_INFO_BYTES;
        {
            let mut guard = memory.borrow_mut();
            for slot in &mut guard.bytes_mut(allocation)[offset..offset + ITEM_INFO_BYTES] {
                *slot = 0;
            }
        }
        let classname = {
            let prior = tokens.diagnostics();
            let mut structure_reader = StructureReader::new(
                &mut tokens as &mut dyn StructureTokenSource,
                path.to_string(),
                &prior,
            );
            structure_reader.read_string(31)
        };
        set_text(&mut memory.borrow_mut(), allocation, offset, 32, &classname);
        let prior_diagnostics = tokens.diagnostics();
        let mut structure_reader = StructureReader::new(
            &mut tokens as &mut dyn StructureTokenSource,
            path.to_string(),
            &prior_diagnostics,
        );
        structure_reader.begin();
        while let Some(field) = structure_reader.next_field() {
            match field.name.as_str() {
                "name" => {
                    let value = structure_reader.read_string(79);
                    set_text(
                        &mut memory.borrow_mut(),
                        allocation,
                        offset + 32,
                        80,
                        &value,
                    );
                }
                "model" => {
                    let value = structure_reader.read_string(79);
                    set_text(
                        &mut memory.borrow_mut(),
                        allocation,
                        offset + 112,
                        80,
                        &value,
                    );
                }
                "modelindex" => {
                    let value = structure_reader.read_int();
                    set_i32(&mut memory.borrow_mut(), allocation, offset + 192, value);
                }
                "type" => {
                    let value = structure_reader.read_int();
                    set_i32(&mut memory.borrow_mut(), allocation, offset + 196, value);
                }
                "index" => {
                    let value = structure_reader.read_int();
                    set_i32(&mut memory.borrow_mut(), allocation, offset + 200, value);
                }
                "respawntime" => {
                    let value = structure_reader.read_float();
                    set_f32(
                        &mut memory.borrow_mut(),
                        allocation,
                        offset + 204,
                        value as f32,
                    );
                }
                "mins" => {
                    let values = structure_reader.read_float_array(3);
                    let previous = { get_vec3(&memory.borrow(), allocation, offset + 208) };
                    let merged = overlay(previous, &values);
                    set_vec3(&mut memory.borrow_mut(), allocation, offset + 208, merged);
                }
                "maxs" => {
                    let values = structure_reader.read_float_array(3);
                    let previous = { get_vec3(&memory.borrow(), allocation, offset + 220) };
                    let merged = overlay(previous, &values);
                    set_vec3(&mut memory.borrow_mut(), allocation, offset + 220, merged);
                }
                _ => return Err(ItemFailure::Language(structure_reader.reject_field(&field))),
            }
        }
        set_i32(
            &mut memory.borrow_mut(),
            allocation,
            offset + 232,
            count as i32,
        );
        set_i32(&mut memory.borrow_mut(), allocation, 0, count as i32 + 1);
        count += 1;
    }
    Ok(count)
}

/// Log_Write promotes the stored float to double; %f rounds decimal
/// ties to even. Faithful f32 version of the source BigInt rendering.
pub fn goal_float_text(value: f32, digits: usize) -> String {
    let bits = value.to_bits();
    let exponent = ((bits >> 23) & 0xff) as i64;
    let negative = (bits >> 31) != 0;
    if exponent == 255 {
        return if value.is_nan() {
            "nan".to_string()
        } else if negative {
            "-inf".to_string()
        } else {
            "inf".to_string()
        };
    }
    let mantissa: u128 = (bits & 0x7f_ffff) as u128 | if exponent == 0 { 0 } else { 0x80_0000 };
    let shift: i64 = if exponent == 0 { -149 } else { exponent - 150 };
    let scale: u128 = 10u128.pow(digits as u32);
    let scaled = mantissa * scale;
    let rounded: u128 = if shift >= 0 {
        scaled << (shift as u32)
    } else if -shift >= 128 {
        0
    } else {
        let divisor = 1u128 << ((-shift) as u32);
        let lower = scaled / divisor;
        let remainder = scaled % divisor;
        if remainder * 2 > divisor || (remainder * 2 == divisor && !lower.is_multiple_of(2)) {
            lower + 1
        } else {
            lower
        }
    };
    format!(
        "{}{}.{:0>width$}",
        if negative { "-" } else { "" },
        rounded / scale,
        rounded % scale,
        width = digits
    )
}

fn goal_name_key(text: &str) -> String {
    let end = text.find('\0').unwrap_or(text.len());
    text[..end]
        .chars()
        .take(99999)
        .map(|character| character.to_ascii_uppercase())
        .collect()
}

fn goal_name_matches(query: &GoalNameQuery<'_>, candidate: &str) -> bool {
    match query {
        GoalNameQuery::Text(text) => goal_name_key(text) == goal_name_key(candidate),
        GoalNameQuery::Pred(test) => test(candidate),
    }
}

pub enum GoalNameQuery<'a> {
    Text(&'a str),
    Pred(&'a (dyn Fn(&str) -> bool + 'a)),
}

fn bsp_string(entities: &AasBspEntities, entity: i32, key: &str) -> Option<String> {
    let mut bytes = [0u8; 128];
    if !entities.value(entity, &BspKey::Text(key), &mut bytes) {
        return None;
    }
    let end = bytes
        .iter()
        .position(|&byte| byte == 0)
        .unwrap_or(bytes.len());
    Some(bytes[..end].iter().map(|&byte| byte as char).collect())
}

pub fn touching_goal(origin: Vec3, goal: &BotGoal) -> bool {
    let player_min = vec3(-15.0, -15.0, -24.0);
    let player_max = vec3(15.0, 15.0, 32.0);
    let min = add3(sub3(goal.mins, player_max), goal.origin);
    let max = add3(sub3(goal.maxs, player_min), goal.origin);
    if origin.x < min.x || origin.x > max.x {
        return false;
    }
    if origin.y < min.y || origin.y > max.y {
        return false;
    }
    if origin.z < min.z || origin.z > max.z {
        return false;
    }
    true
}

fn item_bounds(info: &ItemInfo) -> Bounds {
    Bounds {
        min: info.mins,
        max: info.maxs,
    }
}

fn default_avoid_time(info: &ItemInfo) -> f64 {
    f(10.0_f64.max(if info.respawn_time == 0.0 {
        30.0
    } else {
        info.respawn_time
    }))
}

struct GoalReferences {
    next_id: u32,
    configs: HashMap<u32, ConfigHandle>,
    config_ids: HashMap<usize, u32>,
    indexes: HashMap<u32, BotMemoryAllocation>,
}

impl GoalReferences {
    fn new() -> GoalReferences {
        GoalReferences {
            next_id: 1,
            configs: HashMap::new(),
            config_ids: HashMap::new(),
            indexes: HashMap::new(),
        }
    }

    fn next_reference(&mut self) -> u32 {
        if self.next_id == 0 {
            panic!("Goal pointer IDs exhausted");
        }
        let id = self.next_id;
        self.next_id = self.next_id.wrapping_add(1);
        id
    }
}

#[derive(Clone)]
struct GoalState {
    allocation: BotMemoryAllocation,
    memory: Rc<RefCell<BotMemory<'static>>>,
    references: Rc<RefCell<GoalReferences>>,
}

impl GoalState {
    fn new(
        allocation: BotMemoryAllocation,
        memory: Rc<RefCell<BotMemory<'static>>>,
        references: Rc<RefCell<GoalReferences>>,
    ) -> GoalState {
        GoalState {
            allocation,
            memory,
            references,
        }
    }

    fn client(&self) -> i32 {
        get_i32(&self.memory.borrow(), self.allocation, 8)
    }

    fn set_client(&self, value: i32) {
        set_i32(&mut self.memory.borrow_mut(), self.allocation, 8, value);
    }

    fn last_reachability_area(&self) -> i32 {
        get_i32(&self.memory.borrow(), self.allocation, 12)
    }

    fn set_last_reachability_area(&self, value: i32) {
        set_i32(&mut self.memory.borrow_mut(), self.allocation, 12, value);
    }

    fn stack_top(&self) -> i32 {
        get_i32(
            &self.memory.borrow(),
            self.allocation,
            GOAL_STACK_TOP_OFFSET,
        )
    }

    fn set_stack_top(&self, value: i32) {
        set_i32(
            &mut self.memory.borrow_mut(),
            self.allocation,
            GOAL_STACK_TOP_OFFSET,
            value,
        );
    }

    fn weight_config(&self) -> Option<ConfigHandle> {
        let id = get_u32(&self.memory.borrow(), self.allocation, 0);
        if id == 0 {
            return None;
        }
        let references = self.references.borrow();
        Some(
            references
                .configs
                .get(&id)
                .cloned()
                .expect("Invalid goal weight configuration pointer"),
        )
    }

    fn set_weight_config(&self, config: Option<ConfigHandle>) {
        match config {
            None => {
                set_u32(&mut self.memory.borrow_mut(), self.allocation, 0, 0);
            }
            Some(config) => {
                let key = Rc::as_ptr(&config) as usize;
                let id = {
                    let mut references = self.references.borrow_mut();
                    if let Some(id) = references.config_ids.get(&key).copied() {
                        id
                    } else {
                        let id = references.next_reference();
                        references.config_ids.insert(key, id);
                        references.configs.insert(id, config);
                        id
                    }
                };
                set_u32(&mut self.memory.borrow_mut(), self.allocation, 0, id);
            }
        }
    }

    fn weight_indexes(&self) -> Option<BotMemoryAllocation> {
        let id = get_u32(&self.memory.borrow(), self.allocation, 4);
        if id == 0 {
            return None;
        }
        let references = self.references.borrow();
        Some(
            references
                .indexes
                .get(&id)
                .copied()
                .expect("Invalid goal item weight index pointer"),
        )
    }

    fn set_weight_indexes(&self, allocation: Option<BotMemoryAllocation>) {
        let previous = get_u32(&self.memory.borrow(), self.allocation, 4);
        match allocation {
            None => {
                self.references.borrow_mut().indexes.remove(&previous);
                set_u32(&mut self.memory.borrow_mut(), self.allocation, 4, 0);
            }
            Some(allocation) => {
                let id = self.references.borrow_mut().next_reference();
                self.references.borrow_mut().indexes.insert(id, allocation);
                set_u32(&mut self.memory.borrow_mut(), self.allocation, 4, id);
            }
        }
    }

    fn goal_offset(index: i32) -> usize {
        if index < 0 || index >= MAX_GOAL_STACK as i32 {
            panic!("goal stack index exceeds its allocation");
        }
        GOAL_STACK_OFFSET + index as usize * GOAL_BYTES
    }

    fn read_goal(&self, index: i32) -> BotGoal {
        let offset = Self::goal_offset(index);
        let memory = self.memory.borrow();
        BotGoal {
            origin: get_vec3(&memory, self.allocation, offset),
            area: get_i32(&memory, self.allocation, offset + 12),
            mins: get_vec3(&memory, self.allocation, offset + 16),
            maxs: get_vec3(&memory, self.allocation, offset + 28),
            entity: get_i32(&memory, self.allocation, offset + 40),
            number: get_i32(&memory, self.allocation, offset + 44),
            flags: get_i32(&memory, self.allocation, offset + 48),
            item_info: get_i32(&memory, self.allocation, offset + 52),
        }
    }

    fn goal_bytes(&self, index: i32) -> Vec<u8> {
        let offset = Self::goal_offset(index);
        self.memory.borrow().bytes(self.allocation)[offset..offset + GOAL_BYTES].to_vec()
    }

    fn write_goal(&self, index: i32, goal: &BotGoal) {
        let offset = Self::goal_offset(index);
        let mut memory = self.memory.borrow_mut();
        set_vec3(&mut memory, self.allocation, offset, goal.origin);
        set_i32(&mut memory, self.allocation, offset + 12, goal.area);
        set_vec3(&mut memory, self.allocation, offset + 16, goal.mins);
        set_vec3(&mut memory, self.allocation, offset + 28, goal.maxs);
        set_i32(&mut memory, self.allocation, offset + 40, goal.entity);
        set_i32(&mut memory, self.allocation, offset + 44, goal.number);
        set_i32(&mut memory, self.allocation, offset + 48, goal.flags);
        set_i32(&mut memory, self.allocation, offset + 52, goal.item_info);
    }

    fn write_goal_bytes(&self, index: i32, bytes: &[u8]) {
        if bytes.len() < GOAL_BYTES {
            panic!("goal source record requires 56 bytes");
        }
        set_bytes(
            &mut self.memory.borrow_mut(),
            self.allocation,
            Self::goal_offset(index),
            &bytes[..GOAL_BYTES],
        );
    }

    fn clear_stack(&self) {
        let mut memory = self.memory.borrow_mut();
        for slot in
            &mut memory.bytes_mut(self.allocation)[GOAL_STACK_OFFSET..GOAL_STACK_TOP_OFFSET + 4]
        {
            *slot = 0;
        }
    }

    fn avoid_number(&self, index: usize) -> i32 {
        get_i32(
            &self.memory.borrow(),
            self.allocation,
            AVOID_GOALS_OFFSET + index * 4,
        )
    }

    fn set_avoid_number(&self, index: usize, value: i32) {
        set_i32(
            &mut self.memory.borrow_mut(),
            self.allocation,
            AVOID_GOALS_OFFSET + index * 4,
            value,
        );
    }

    fn avoid_expires(&self, index: usize) -> f32 {
        get_f32(
            &self.memory.borrow(),
            self.allocation,
            AVOID_TIMES_OFFSET + index * 4,
        )
    }

    fn set_avoid_expires(&self, index: usize, value: f32) {
        set_f32(
            &mut self.memory.borrow_mut(),
            self.allocation,
            AVOID_TIMES_OFFSET + index * 4,
            value,
        );
    }
}

#[derive(Clone, Copy)]
struct LevelItem {
    allocation: BotMemoryAllocation,
    pointer: u32,
}

impl LevelItem {
    fn offset(&self) -> usize {
        (self.pointer as usize - 1) * LEVEL_ITEM_BYTES
    }

    fn number(&self, memory: &BotMemory) -> i32 {
        get_i32(memory, self.allocation, self.offset())
    }

    fn info_index(&self, memory: &BotMemory) -> i32 {
        get_i32(memory, self.allocation, self.offset() + 4)
    }

    fn flags(&self, memory: &BotMemory) -> i32 {
        get_i32(memory, self.allocation, self.offset() + 8)
    }

    fn weight(&self, memory: &BotMemory) -> f32 {
        get_f32(memory, self.allocation, self.offset() + 12)
    }

    fn origin(&self, memory: &BotMemory) -> Vec3 {
        get_vec3(memory, self.allocation, self.offset() + 16)
    }

    fn goal_area(&self, memory: &BotMemory) -> i32 {
        get_i32(memory, self.allocation, self.offset() + 28)
    }

    fn goal_origin(&self, memory: &BotMemory) -> Vec3 {
        get_vec3(memory, self.allocation, self.offset() + 32)
    }

    fn entity(&self, memory: &BotMemory) -> i32 {
        get_i32(memory, self.allocation, self.offset() + 44)
    }

    fn timeout(&self, memory: &BotMemory) -> f32 {
        get_f32(memory, self.allocation, self.offset() + 48)
    }

    fn prev(&self, memory: &BotMemory) -> u32 {
        get_u32(memory, self.allocation, self.offset() + 52)
    }

    fn next(&self, memory: &BotMemory) -> u32 {
        get_u32(memory, self.allocation, self.offset() + 56)
    }

    fn set_number(&self, memory: &mut BotMemory, value: i32) {
        set_i32(memory, self.allocation, self.offset(), value);
    }

    fn set_info_index(&self, memory: &mut BotMemory, value: i32) {
        set_i32(memory, self.allocation, self.offset() + 4, value);
    }

    fn set_flags(&self, memory: &mut BotMemory, value: i32) {
        set_i32(memory, self.allocation, self.offset() + 8, value);
    }

    fn set_weight(&self, memory: &mut BotMemory, value: f32) {
        set_f32(memory, self.allocation, self.offset() + 12, value);
    }

    fn set_origin(&self, memory: &mut BotMemory, value: Vec3) {
        set_vec3(memory, self.allocation, self.offset() + 16, value);
    }

    fn set_goal_area(&self, memory: &mut BotMemory, value: i32) {
        set_i32(memory, self.allocation, self.offset() + 28, value);
    }

    fn set_goal_origin(&self, memory: &mut BotMemory, value: Vec3) {
        set_vec3(memory, self.allocation, self.offset() + 32, value);
    }

    fn set_entity(&self, memory: &mut BotMemory, value: i32) {
        set_i32(memory, self.allocation, self.offset() + 44, value);
    }

    fn set_timeout(&self, memory: &mut BotMemory, value: f32) {
        set_f32(memory, self.allocation, self.offset() + 48, value);
    }

    fn set_prev(&self, memory: &mut BotMemory, value: u32) {
        set_u32(memory, self.allocation, self.offset() + 52, value);
    }

    fn set_next(&self, memory: &mut BotMemory, value: u32) {
        set_u32(memory, self.allocation, self.offset() + 56, value);
    }

    fn clear(&self, memory: &mut BotMemory) {
        for slot in
            &mut memory.bytes_mut(self.allocation)[self.offset()..self.offset() + LEVEL_ITEM_BYTES]
        {
            *slot = 0;
        }
    }
}

#[derive(Clone, Copy)]
struct MapLocation {
    allocation: BotMemoryAllocation,
    pointer: u32,
    next_offset: usize,
    is_camp: bool,
}

impl MapLocation {
    fn origin(&self, memory: &BotMemory) -> Vec3 {
        get_vec3(memory, self.allocation, 0)
    }

    fn area(&self, memory: &BotMemory) -> i32 {
        get_i32(memory, self.allocation, 12)
    }

    fn name(&self, memory: &BotMemory) -> String {
        get_text(memory, self.allocation, 16, 128)
    }

    fn next(&self, memory: &BotMemory) -> u32 {
        get_u32(memory, self.allocation, self.next_offset)
    }

    fn set_origin(&self, memory: &mut BotMemory, value: Vec3) {
        set_vec3(memory, self.allocation, 0, value);
    }

    fn set_area(&self, memory: &mut BotMemory, value: i32) {
        set_i32(memory, self.allocation, 12, value);
    }

    fn set_next(&self, memory: &mut BotMemory, value: u32) {
        set_u32(memory, self.allocation, self.next_offset, value);
    }

    fn read_name(&self, memory: &mut BotMemory, entities: &AasBspEntities, entity: i32) {
        entities.value(
            entity,
            &BspKey::Text("message"),
            &mut memory.bytes_mut(self.allocation)[16..144],
        );
    }

    #[allow(dead_code)]
    fn range(&self, memory: &BotMemory) -> f32 {
        get_f32(memory, self.allocation, 144)
    }

    fn set_range(&self, memory: &mut BotMemory, value: f32) {
        set_f32(memory, self.allocation, 144, value);
    }

    #[allow(dead_code)]
    fn weight(&self, memory: &BotMemory) -> f32 {
        get_f32(memory, self.allocation, 148)
    }

    fn set_weight(&self, memory: &mut BotMemory, value: f32) {
        set_f32(memory, self.allocation, 148, value);
    }

    #[allow(dead_code)]
    fn wait(&self, memory: &BotMemory) -> f32 {
        get_f32(memory, self.allocation, 152)
    }

    fn set_wait(&self, memory: &mut BotMemory, value: f32) {
        set_f32(memory, self.allocation, 152, value);
    }

    #[allow(dead_code)]
    fn random(&self, memory: &BotMemory) -> f32 {
        get_f32(memory, self.allocation, 156)
    }

    fn set_random(&self, memory: &mut BotMemory, value: f32) {
        set_f32(memory, self.allocation, 156, value);
    }
}

pub struct GoalLibraryOptions<'a> {
    pub debug: bool,
    pub memory: Option<BotMemory<'static>>,
    pub preprocessor: PreprocessorOptions<'a>,
    pub report: Option<SharedOrBorrowed<'a, dyn Fn(&GoalDiagnostic) + 'a>>,
    pub log_write: Option<SharedOrBorrowed<'a, dyn Fn(&str) + 'a>>,
    pub clock: Option<SharedOrBorrowed<'a, dyn Fn() -> f64 + 'a>>,
    pub random: Option<SharedOrBorrowed<'a, dyn Fn() -> i64 + 'a>>,
    pub game_type: Option<SharedOrBorrowed<'a, dyn Fn() -> f64 + 'a>>,
    pub max_item_info: Option<SharedOrBorrowed<'a, dyn Fn() -> f64 + 'a>>,
    pub set_max_item_info: Option<SharedOrBorrowed<'a, dyn Fn(i32) + 'a>>,
    pub max_level_items: Option<SharedOrBorrowed<'a, dyn Fn() -> f64 + 'a>>,
    pub dropped_weight: Option<SharedOrBorrowed<'a, dyn Fn() -> f64 + 'a>>,
    pub developer: Option<SharedOrBorrowed<'a, dyn Fn() -> bool + 'a>>,
}

impl<'a> Default for GoalLibraryOptions<'a> {
    fn default() -> GoalLibraryOptions<'a> {
        GoalLibraryOptions::new()
    }
}

impl<'a> GoalLibraryOptions<'a> {
    pub fn new() -> GoalLibraryOptions<'a> {
        GoalLibraryOptions {
            debug: false,
            memory: None,
            preprocessor: PreprocessorOptions::new(),
            report: None,
            log_write: None,
            clock: None,
            random: None,
            game_type: None,
            max_item_info: None,
            set_max_item_info: None,
            max_level_items: None,
            dropped_weight: None,
            developer: None,
        }
    }
}

struct RandomAdapter<'a>(&'a dyn Fn() -> i64);

impl BotRandom for RandomAdapter<'_> {
    fn next_int(&mut self) -> i64 {
        (self.0)()
    }
}

#[derive(Clone, Debug)]
struct SourceGoalBinding {
    actor: ActorId,
    name: String,
    goal: BotGoal,
}

enum ItemCandidate {
    Native(LevelItem),
    Source { goal: BotGoal, utility: f64 },
}

pub struct BotGoalLibrary<'a> {
    sources: Rc<RefCell<BotScriptSources>>,
    weights: Rc<RefCell<WeightConfigStore>>,
    memory: Rc<RefCell<BotMemory<'static>>>,
    debug: bool,
    preprocessor: PreprocessorOptions<'a>,
    report: Option<SharedOrBorrowed<'a, dyn Fn(&GoalDiagnostic) + 'a>>,
    log_write: Option<SharedOrBorrowed<'a, dyn Fn(&str) + 'a>>,
    clock: Option<SharedOrBorrowed<'a, dyn Fn() -> f64 + 'a>>,
    random: Option<SharedOrBorrowed<'a, dyn Fn() -> i64 + 'a>>,
    game_type: Option<SharedOrBorrowed<'a, dyn Fn() -> f64 + 'a>>,
    max_item_info: Option<SharedOrBorrowed<'a, dyn Fn() -> f64 + 'a>>,
    set_max_item_info: Option<SharedOrBorrowed<'a, dyn Fn(i32) + 'a>>,
    max_level_items: Option<SharedOrBorrowed<'a, dyn Fn() -> f64 + 'a>>,
    dropped_weight: Option<SharedOrBorrowed<'a, dyn Fn() -> f64 + 'a>>,
    developer: Option<SharedOrBorrowed<'a, dyn Fn() -> bool + 'a>>,
    references: Rc<RefCell<GoalReferences>>,
    states: Vec<Option<GoalState>>,
    reported: Vec<GoalDiagnostic>,
    generation: i64,
    setup_revision: i64,
    map_revision: i64,
    config: Option<ItemConfig>,
    configured_game_type: i32,
    world: Option<GoalWorld>,
    source_goals: Vec<(i32, SourceGoalBinding)>,
    source_goals_by_actor: Vec<(String, usize)>,
    next_source_goal: i32,
    level_item_heap: Option<BotMemoryAllocation>,
    map_words: [u8; 20],
    info_entities: HashMap<u32, MapLocation>,
    next_info_pointer: u32,
}

impl<'a> BotGoalLibrary<'a> {
    pub fn new(
        sources: Rc<RefCell<BotScriptSources>>,
        weights: Rc<RefCell<WeightConfigStore>>,
        options: GoalLibraryOptions<'a>,
    ) -> BotGoalLibrary<'a> {
        BotGoalLibrary {
            sources,
            weights,
            memory: Rc::new(RefCell::new(options.memory.unwrap_or_else(|| {
                BotMemory::new(crate::behavior::library::memory::BotMemoryOptions {
                    host: None,
                    debug: None,
                })
            }))),
            debug: options.debug,
            preprocessor: options.preprocessor,
            report: options.report,
            log_write: options.log_write,
            clock: options.clock,
            random: options.random,
            game_type: options.game_type,
            max_item_info: options.max_item_info,
            set_max_item_info: options.set_max_item_info,
            max_level_items: options.max_level_items,
            dropped_weight: options.dropped_weight,
            developer: options.developer,
            references: Rc::new(RefCell::new(GoalReferences::new())),
            states: (0..=MAX_GOAL_STATES).map(|_| None).collect(),
            reported: Vec::new(),
            generation: 0,
            setup_revision: 0,
            map_revision: 0,
            config: None,
            configured_game_type: 0,
            world: None,
            source_goals: Vec::new(),
            source_goals_by_actor: Vec::new(),
            next_source_goal: 0x7fff_ffff,
            level_item_heap: None,
            map_words: [0; 20],
            info_entities: HashMap::new(),
            next_info_pointer: 1,
        }
    }

    pub fn diagnostics(&self) -> Vec<GoalDiagnostic> {
        self.reported.clone()
    }

    pub fn game_type(&self) -> i32 {
        self.configured_game_type
    }

    pub fn item_config(&self) -> Option<&ItemConfig> {
        self.config.as_ref()
    }

    fn report(&mut self, severity: &str, message: &str) {
        let diagnostic = GoalDiagnostic {
            severity: severity.to_string(),
            message: message.to_string(),
        };
        self.reported.push(diagnostic.clone());
        if let Some(report) = self.report.as_ref() {
            report(&diagnostic);
        }
    }

    fn write_log(&self, text: &str) {
        if let Some(write) = self.log_write.as_ref() {
            write(text);
        }
    }

    fn now(&self) -> f64 {
        let clock = self.clock.as_ref().expect("goal library requires a clock");
        finite_float(clock(), "AAS time")
    }

    fn state(&mut self, handle: i32) -> Option<GoalState> {
        if handle <= 0 || handle > MAX_GOAL_STATES as i32 {
            self.report(
                "fatal",
                &format!("goal state handle {handle} out of range\n"),
            );
            return None;
        }
        match self.states[handle as usize].clone() {
            Some(state) => Some(state),
            None => {
                self.report("fatal", &format!("invalid goal state {handle}\n"));
                None
            }
        }
    }

    pub fn setup(&mut self, path: &str) -> i32 {
        self.setup_revision += 1;
        let game_type = finite_float(
            self.game_type
                .as_ref()
                .expect("goal library requires a game type")(),
            "game type",
        )
        .trunc() as i32;
        self.configured_game_type = game_type;
        let mut maximum = finite_float(
            self.max_item_info
                .as_ref()
                .map(|getter| getter())
                .unwrap_or(256.0),
            "max_iteminfo",
        )
        .trunc() as i64;
        if maximum < 0 {
            self.report("error", &format!("max_iteminfo = {maximum}\n"));
            maximum = 256;
            if let Some(set) = self.set_max_item_info.as_ref() {
                set(256);
            }
        }
        let memory = Rc::clone(&self.memory);
        let report_callback = self.report.clone();
        let mut reported = std::mem::take(&mut self.reported);
        let options = self.preprocessor.clone_options();
        let result = load_item_config(
            &mut self.sources.borrow_mut(),
            path,
            Some(maximum),
            options,
            &memory,
            &mut |diagnostics: &[GoalDiagnostic]| {
                for diagnostic in diagnostics {
                    reported.push(diagnostic.clone());
                    if let Some(report) = report_callback.as_ref() {
                        report(diagnostic);
                    }
                }
                true
            },
        );
        self.reported = reported;
        match result {
            Ok(config) => {
                self.config = Some(config);
                GOAL_ERROR_NONE
            }
            Err(_) => {
                self.config = None;
                self.report("fatal", "couldn't load item config\n");
                GOAL_ERROR_CANNOT_LOAD_ITEM_CONFIG
            }
        }
    }

    pub fn alloc_goal_state(&mut self, client: i32) -> i32 {
        for handle in 1..=MAX_GOAL_STATES as i32 {
            if self.states[handle as usize].is_some() {
                continue;
            }
            let allocation = self
                .memory
                .borrow_mut()
                .allocate(GOAL_STATE_BYTES, BlockKind::Heap, true, None)
                .expect("goal state allocation");
            let state = GoalState::new(
                allocation,
                Rc::clone(&self.memory),
                Rc::clone(&self.references),
            );
            state.set_client(client);
            self.states[handle as usize] = Some(state);
            return handle;
        }
        0
    }

    pub fn free_goal_state(&mut self, handle: i32) {
        if handle > 0 && handle <= MAX_GOAL_STATES as i32 && self.states[handle as usize].is_none()
        {
            self.report("fatal", &format!("invalid goal state handle {handle}\n"));
            return;
        }
        let Some(state) = self.state(handle) else {
            return;
        };
        self.release_weights(&state);
        let allocation = state.allocation;
        self.memory
            .borrow_mut()
            .free(Some(allocation))
            .expect("goal state allocation");
        self.states[handle as usize] = None;
    }

    pub fn load_item_weights(&mut self, handle: i32, path: &str) -> i32 {
        self.load_item_weights_lazy(handle, &|| path.to_string())
    }

    pub fn load_item_weights_lazy(&mut self, handle: i32, path: &dyn Fn() -> String) -> i32 {
        let Some(state) = self.state(handle) else {
            return GOAL_ERROR_CANNOT_LOAD_ITEM_WEIGHTS;
        };
        let filename = path();
        let loaded = {
            let mut weights_store = self.weights.borrow_mut();
            let mut sources = self.sources.borrow_mut();
            weights_store.load(&mut *sources, &filename)
        };
        let config = match loaded {
            Ok(config) => config,
            Err(WeightLoadFailure::Config(_)) | Err(WeightLoadFailure::Load(_)) => {
                state.set_weight_config(None);
                self.report("fatal", "couldn't load weights\n");
                return GOAL_ERROR_CANNOT_LOAD_ITEM_WEIGHTS;
            }
            Err(WeightLoadFailure::Source(failure)) => panic!("{}", failure.diagnostic.message),
            Err(WeightLoadFailure::Other(message)) => panic!("{message}"),
        };
        state.set_weight_config(Some(Rc::clone(&config)));
        let Some(item_config) = self.config.as_ref() else {
            return GOAL_ERROR_CANNOT_LOAD_ITEM_WEIGHTS;
        };
        let items = item_config.items();
        let indexes = self
            .memory
            .borrow_mut()
            .allocate(items.len() * 4, BlockKind::Heap, true, None)
            .expect("item weight indexes allocation");
        for (item_index, item) in items.iter().enumerate() {
            let index = config.borrow().find(&item.classname);
            set_i32(
                &mut self.memory.borrow_mut(),
                indexes,
                item_index * 4,
                index,
            );
            if index < 0 {
                self.write_log(&format!(
                    "item info {item_index} \"{}\" has no fuzzy weight\r\n",
                    item.classname
                ));
            }
        }
        state.set_weight_indexes(Some(indexes));
        GOAL_ERROR_NONE
    }

    pub fn free_item_weights(&mut self, handle: i32) {
        if let Some(state) = self.state(handle) {
            self.release_weights(&state);
        }
    }

    fn release_weights(&mut self, state: &GoalState) {
        let config = state.weight_config();
        if let Some(config) = &config {
            self.weights.borrow_mut().free(config);
        }
        if let Some(indexes) = state.weight_indexes() {
            self.memory
                .borrow_mut()
                .free(Some(indexes))
                .expect("item weight indexes allocation");
        }
        state.set_weight_config(None);
        state.set_weight_indexes(None);
        if let Some(config) = &config {
            for other in self.states.iter().flatten() {
                if let Some(other_config) = other.weight_config() {
                    if Rc::ptr_eq(&other_config, config) {
                        return;
                    }
                }
            }
            let key = Rc::as_ptr(config) as usize;
            let mut references = self.references.borrow_mut();
            if let Some(id) = references.config_ids.get(&key).copied() {
                references.configs.remove(&id);
            }
            references.config_ids.remove(&key);
        }
    }

    pub fn interbreed_goal_fuzzy_logic(
        &mut self,
        parent1: i32,
        parent2: i32,
        child: i32,
    ) -> Vec<String> {
        let first = self.state(parent1);
        let second = self.state(parent2);
        let output = self.state(child);
        let (Some(first), Some(second), Some(output)) = (first, second, output) else {
            return Vec::new();
        };
        let first_config = first.weight_config();
        let second_config = second.weight_config();
        let output_config = output.weight_config();
        if first_config.is_none() || second_config.is_none() || output_config.is_none() {
            self.report(
                "fatal",
                "goal fuzzy interbreeding requires loaded item weights",
            );
            return Vec::new();
        }
        let first_config = first_config.expect("first weights");
        let second_config = second_config.expect("second weights");
        let output_config = output_config.expect("output weights");
        let report_callback = self.report.clone();
        let mut reported = std::mem::take(&mut self.reported);
        let result = {
            let first_guard = first_config.borrow();
            let second_guard = second_config.borrow();
            let output_guard = output_config.borrow();
            output_guard.interbreed_from(&first_guard, &second_guard, &mut |message: &str| {
                let diagnostic = GoalDiagnostic {
                    severity: "error".to_string(),
                    message: format!("{message}\n"),
                };
                reported.push(diagnostic.clone());
                if let Some(report) = report_callback.as_ref() {
                    report(&diagnostic);
                }
            })
        };
        self.reported = reported;
        result
    }

    pub fn mutate_goal_fuzzy_logic(&mut self, handle: i32) {
        let Some(state) = self.state(handle) else {
            return;
        };
        let Some(config) = state.weight_config() else {
            self.report("fatal", "goal fuzzy mutation requires loaded item weights");
            return;
        };
        let random = self
            .random
            .as_deref()
            .expect("goal library requires a random source");
        config.borrow().evolve(&mut RandomAdapter(random));
    }

    pub fn save_goal_fuzzy_logic(&mut self, handle: i32) {
        let _ = self.state(handle);
    }

    pub fn push_goal(&mut self, handle: i32, goal: BotGoal) {
        let Some(state) = self.state(handle) else {
            return;
        };
        if state.stack_top() >= MAX_GOAL_STACK as i32 - 1 {
            self.report("error", "goal heap overflow\n");
            self.dump_goal_stack(handle);
            return;
        }
        let top = state.stack_top() + 1;
        state.set_stack_top(top);
        state.write_goal(top, &goal);
    }

    pub fn push_goal_bytes(&mut self, handle: i32, bytes: &[u8]) {
        let Some(state) = self.state(handle) else {
            return;
        };
        if state.stack_top() >= MAX_GOAL_STACK as i32 - 1 {
            self.report("error", "goal heap overflow\n");
            self.dump_goal_stack(handle);
            return;
        }
        let top = state.stack_top() + 1;
        state.set_stack_top(top);
        state.write_goal_bytes(top, bytes);
    }

    pub fn pop_goal(&mut self, handle: i32) {
        if let Some(state) = self.state(handle) {
            if state.stack_top() > 0 {
                state.set_stack_top(state.stack_top() - 1);
            }
        }
    }

    pub fn empty_goal_stack(&mut self, handle: i32) {
        if let Some(state) = self.state(handle) {
            state.set_stack_top(0);
        }
    }

    pub fn get_top_goal(&mut self, handle: i32) -> Option<BotGoal> {
        let state = self.state(handle)?;
        if state.stack_top() == 0 {
            return None;
        }
        Some(state.read_goal(state.stack_top()))
    }

    pub fn get_second_goal(&mut self, handle: i32) -> Option<BotGoal> {
        let state = self.state(handle)?;
        if state.stack_top() <= 1 {
            return None;
        }
        Some(state.read_goal(state.stack_top() - 1))
    }

    pub fn get_top_goal_bytes(&mut self, handle: i32) -> Option<Vec<u8>> {
        let state = self.state(handle)?;
        if state.stack_top() == 0 {
            return None;
        }
        Some(state.goal_bytes(state.stack_top()))
    }

    pub fn get_second_goal_bytes(&mut self, handle: i32) -> Option<Vec<u8>> {
        let state = self.state(handle)?;
        if state.stack_top() <= 1 {
            return None;
        }
        Some(state.goal_bytes(state.stack_top() - 1))
    }

    pub fn dump_goal_stack(&mut self, handle: i32) -> Vec<BotGoal> {
        let Some(state) = self.state(handle) else {
            return Vec::new();
        };
        let mut result = Vec::new();
        for index in 1..=state.stack_top() {
            let goal = state.read_goal(index);
            result.push(goal);
            let name = self.goal_name(goal.number);
            let short: String = name.chars().take(31).collect();
            self.write_log(&format!("{index}: {short}"));
        }
        result
    }

    pub fn reset_avoid_goals(&mut self, handle: i32) {
        if let Some(state) = self.state(handle) {
            for index in 0..MAX_AVOID_GOALS {
                state.set_avoid_number(index, 0);
                state.set_avoid_expires(index, 0.0);
            }
        }
    }

    pub fn reset_goal_state(&mut self, handle: i32) {
        if let Some(state) = self.state(handle) {
            state.clear_stack();
            for index in 0..MAX_AVOID_GOALS {
                state.set_avoid_number(index, 0);
                state.set_avoid_expires(index, 0.0);
            }
        }
    }

    pub fn set_avoid_goal_time(&mut self, handle: i32, number: i32, duration: f64) {
        let Some(state) = self.state(handle) else {
            return;
        };
        let time = f(duration);
        if time < 0.0 {
            if let Some(config) = self.config.as_ref() {
                if let Some(item) = self.find_level_item_by_number(number) {
                    let info = self.level_item_info(config, &item);
                    self.add_avoid(&state, number, default_avoid_time(&info));
                }
            }
            return;
        }
        self.add_avoid(&state, number, time);
    }

    pub fn remove_from_avoid_goals(&mut self, handle: i32, number: i32) {
        let Some(state) = self.state(handle) else {
            return;
        };
        let now = self.now();
        for index in 0..MAX_AVOID_GOALS {
            if state.avoid_number(index) == number && state.avoid_expires(index) as f64 >= now {
                state.set_avoid_expires(index, 0.0);
                return;
            }
        }
    }

    pub fn avoid_goal_time(&mut self, handle: i32, number: i32) -> f64 {
        let Some(state) = self.state(handle) else {
            return 0.0;
        };
        let now = self.now();
        for index in 0..MAX_AVOID_GOALS {
            if state.avoid_number(index) == number && state.avoid_expires(index) as f64 >= now {
                return f(state.avoid_expires(index) as f64 - now);
            }
        }
        0.0
    }

    pub fn dump_avoid_goals(&mut self, handle: i32) -> Vec<(i32, f64)> {
        let Some(state) = self.state(handle) else {
            return Vec::new();
        };
        let mut result = Vec::new();
        for index in 0..MAX_AVOID_GOALS {
            let expires = state.avoid_expires(index) as f64;
            if !matches!(
                expires.partial_cmp(&self.now()),
                Some(std::cmp::Ordering::Greater | std::cmp::Ordering::Equal)
            ) {
                continue;
            }
            let number = state.avoid_number(index);
            let name_chars: String = self.goal_name(number).chars().take(31).collect();
            let remaining = f(expires - self.now());
            result.push((number, remaining));
            self.write_log(&format!(
                "avoid goal {name_chars}, number {number} for {} seconds",
                goal_float_text(remaining as f32, 6)
            ));
        }
        result
    }

    fn add_avoid(&self, state: &GoalState, number: i32, duration: f64) {
        let now = self.now();
        let mut slot = (0..MAX_AVOID_GOALS).find(|index| state.avoid_number(*index) == number);
        if slot.is_none() {
            slot = (0..MAX_AVOID_GOALS).find(|index| (state.avoid_expires(*index) as f64) < now);
        }
        if let Some(index) = slot {
            state.set_avoid_number(index, number);
            state.set_avoid_expires(index, f(now + duration) as f32);
        }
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
        self.generation += 1;
        self.setup_revision += 1;
        if let Some(mut config) = self.config.take() {
            config.free();
        }
        self.world = None;
        self.source_goals.clear();
        if let Some(heap) = self.level_item_heap.take() {
            self.memory
                .borrow_mut()
                .free(Some(heap))
                .expect("level item heap");
        }
        self.set_level_head(0);
        self.set_free_level_head(0);
        self.set_initial_item_count(0);
        self.free_info_entities();
        for handle in 1..=MAX_GOAL_STATES as i32 {
            if self.states[handle as usize].is_some() {
                self.free_goal_state(handle);
            }
        }
    }

    pub fn free_info_entities(&mut self) {
        self.map_revision += 1;
        let mut pointer = self.location_head();
        while pointer != 0 {
            let location = self.info_entity(pointer);
            pointer = location.next(&self.memory.borrow());
            self.memory
                .borrow_mut()
                .free(Some(location.allocation))
                .expect("map info entity");
            self.info_entities.remove(&location.pointer);
        }
        self.set_location_head(0);
        let mut pointer = self.camp_head();
        while pointer != 0 {
            let camp = self.info_entity(pointer);
            pointer = camp.next(&self.memory.borrow());
            self.memory
                .borrow_mut()
                .free(Some(camp.allocation))
                .expect("map info entity");
            self.info_entities.remove(&camp.pointer);
        }
        self.set_camp_head(0);
    }

    pub fn init_info_entities(&mut self, world: &GoalWorld) {
        self.free_info_entities();
        let bsp = Rc::clone(&world.bsp_entities);
        let mut location_count: i64 = 0;
        let mut camp_count: i64 = 0;
        let mut entity = bsp.next_entity(0);
        while entity != 0 {
            let classname = bsp_string(&bsp, entity, "classname");
            let is_location = classname.as_deref() == Some("target_location");
            let is_camp = classname.as_deref() == Some("info_camp");
            if is_location || is_camp {
                if self.next_info_pointer == 0 {
                    panic!("Goal info pointer IDs exhausted");
                }
                if is_location {
                    let allocation = self
                        .memory
                        .borrow_mut()
                        .allocate(MAP_LOCATION_BYTES, BlockKind::Heap, true, None)
                        .expect("map location allocation");
                    let pointer = self.next_info_pointer;
                    self.next_info_pointer = self.next_info_pointer.wrapping_add(1);
                    let location = MapLocation {
                        allocation,
                        pointer,
                        next_offset: 144,
                        is_camp: false,
                    };
                    self.info_entities.insert(pointer, location);
                    let origin = bsp.vector(entity, &BspKey::Text("origin")).value;
                    location.set_origin(&mut self.memory.borrow_mut(), origin);
                    location.read_name(&mut self.memory.borrow_mut(), &bsp, entity);
                    let area = (world.point_area)(origin);
                    location.set_area(&mut self.memory.borrow_mut(), area);
                    location.set_next(&mut self.memory.borrow_mut(), self.location_head());
                    self.set_location_head(location.pointer);
                    location_count += 1;
                } else {
                    let allocation = self
                        .memory
                        .borrow_mut()
                        .allocate(CAMP_SPOT_BYTES, BlockKind::Heap, true, None)
                        .expect("camp spot allocation");
                    let pointer = self.next_info_pointer;
                    self.next_info_pointer = self.next_info_pointer.wrapping_add(1);
                    let camp = MapLocation {
                        allocation,
                        pointer,
                        next_offset: 160,
                        is_camp: true,
                    };
                    self.info_entities.insert(pointer, camp);
                    let origin = bsp.vector(entity, &BspKey::Text("origin")).value;
                    camp.set_origin(&mut self.memory.borrow_mut(), origin);
                    camp.read_name(&mut self.memory.borrow_mut(), &bsp, entity);
                    camp.set_range(
                        &mut self.memory.borrow_mut(),
                        bsp.float(entity, &BspKey::Text("range")).value as f32,
                    );
                    camp.set_weight(
                        &mut self.memory.borrow_mut(),
                        bsp.float(entity, &BspKey::Text("weight")).value as f32,
                    );
                    camp.set_wait(
                        &mut self.memory.borrow_mut(),
                        bsp.float(entity, &BspKey::Text("wait")).value as f32,
                    );
                    camp.set_random(
                        &mut self.memory.borrow_mut(),
                        bsp.float(entity, &BspKey::Text("random")).value as f32,
                    );
                    let area = (world.point_area)(origin);
                    camp.set_area(&mut self.memory.borrow_mut(), area);
                    if area == 0 {
                        self.report(
                            "message",
                            &format!(
                                "camp spot at {} {} {} in solid\n",
                                goal_float_text(origin.x, 1),
                                goal_float_text(origin.y, 1),
                                goal_float_text(origin.z, 1)
                            ),
                        );
                        self.memory
                            .borrow_mut()
                            .free(Some(camp.allocation))
                            .expect("camp spot allocation");
                        self.info_entities.remove(&camp.pointer);
                    } else {
                        camp.set_next(&mut self.memory.borrow_mut(), self.camp_head());
                        self.set_camp_head(camp.pointer);
                        camp_count += 1;
                    }
                }
            }
            entity = bsp.next_entity(entity);
        }
        if self
            .developer
            .as_ref()
            .map(|developer| developer())
            .unwrap_or(false)
        {
            self.report("message", &format!("{location_count} map locations\n"));
            self.report("message", &format!("{camp_count} camp spots\n"));
        }
    }

    /// Same-map restart replaces live observers without reallocating
    /// retained map goals.
    pub fn rebind_world(&mut self, world: GoalWorld) {
        let same = match (&self.world, &world) {
            (Some(current), next) => Rc::ptr_eq(&current.bsp_entities, &next.bsp_entities),
            _ => false,
        };
        if !same || self.states.iter().any(|state| state.is_some()) {
            panic!("Goal world rebinding requires retained map metadata and retired bot states");
        }
        self.map_revision += 1;
        self.world = Some(world);
        self.source_goals.clear();
    }

    fn level_head(&self) -> u32 {
        u32::from_le_bytes(self.map_words[0..4].try_into().unwrap())
    }

    fn set_level_head(&mut self, value: u32) {
        self.map_words[0..4].copy_from_slice(&value.to_le_bytes());
    }

    fn free_level_head(&self) -> u32 {
        u32::from_le_bytes(self.map_words[4..8].try_into().unwrap())
    }

    fn set_free_level_head(&mut self, value: u32) {
        self.map_words[4..8].copy_from_slice(&value.to_le_bytes());
    }

    fn initial_item_count(&self) -> i32 {
        i32::from_le_bytes(self.map_words[8..12].try_into().unwrap())
    }

    fn set_initial_item_count(&mut self, value: i32) {
        self.map_words[8..12].copy_from_slice(&value.to_le_bytes());
    }

    fn location_head(&self) -> u32 {
        u32::from_le_bytes(self.map_words[12..16].try_into().unwrap())
    }

    fn set_location_head(&mut self, value: u32) {
        self.map_words[12..16].copy_from_slice(&value.to_le_bytes());
    }

    fn camp_head(&self) -> u32 {
        u32::from_le_bytes(self.map_words[16..20].try_into().unwrap())
    }

    fn set_camp_head(&mut self, value: u32) {
        self.map_words[16..20].copy_from_slice(&value.to_le_bytes());
    }

    fn level_item(&self, pointer: u32) -> LevelItem {
        let Some(heap) = self.level_item_heap else {
            panic!("Invalid level item pointer");
        };
        if pointer == 0
            || pointer as usize * LEVEL_ITEM_BYTES > self.memory.borrow().bytes(heap).len()
        {
            panic!("Invalid level item pointer");
        }
        LevelItem {
            allocation: heap,
            pointer,
        }
    }

    fn level_items(&self) -> Vec<LevelItem> {
        let mut items = Vec::new();
        let mut pointer = self.level_head();
        while pointer != 0 {
            let item = self.level_item(pointer);
            items.push(item);
            pointer = item.next(&self.memory.borrow());
        }
        items
    }

    fn find_level_item<F>(&self, predicate: F) -> Option<LevelItem>
    where
        F: Fn(&LevelItem, &BotMemory) -> bool,
    {
        self.level_items()
            .into_iter()
            .find(|item| predicate(item, &self.memory.borrow()))
    }

    fn find_level_item_by_number(&self, number: i32) -> Option<LevelItem> {
        self.find_level_item(|item, memory| item.number(memory) == number)
    }

    fn alloc_level_item(&mut self) -> Option<LevelItem> {
        if self.free_level_head() == 0 {
            self.report("fatal", "out of level items\n");
            return None;
        }
        let item = self.level_item(self.free_level_head());
        let next = item.next(&self.memory.borrow());
        self.set_free_level_head(next);
        item.clear(&mut self.memory.borrow_mut());
        Some(item)
    }

    fn free_level_item(&mut self, item: &LevelItem) {
        let next = self.free_level_head();
        item.set_next(&mut self.memory.borrow_mut(), next);
        self.set_free_level_head(item.pointer);
    }

    fn add_level_item(&mut self, item: &LevelItem) {
        if self.level_head() != 0 {
            let head = self.level_item(self.level_head());
            head.set_prev(&mut self.memory.borrow_mut(), item.pointer);
        }
        item.set_prev(&mut self.memory.borrow_mut(), 0);
        item.set_next(&mut self.memory.borrow_mut(), self.level_head());
        self.set_level_head(item.pointer);
    }

    fn remove_level_item(&mut self, item: &LevelItem) {
        if item.prev(&self.memory.borrow()) != 0 {
            let previous = self.level_item(item.prev(&self.memory.borrow()));
            let next = item.next(&self.memory.borrow());
            previous.set_next(&mut self.memory.borrow_mut(), next);
        } else {
            let next = item.next(&self.memory.borrow());
            self.set_level_head(next);
        }
        if item.next(&self.memory.borrow()) != 0 {
            let next_item = self.level_item(item.next(&self.memory.borrow()));
            let prev = item.prev(&self.memory.borrow());
            next_item.set_prev(&mut self.memory.borrow_mut(), prev);
        }
    }

    fn info_entity(&self, pointer: u32) -> MapLocation {
        *self
            .info_entities
            .get(&pointer)
            .expect("Invalid map info entity pointer")
    }

    fn level_item_info(&self, config: &ItemConfig, item: &LevelItem) -> ItemInfo {
        let index = item.info_index(&self.memory.borrow());
        if index < 0 || index as usize >= config.items().len() {
            panic!("level item info index is stale for the current item configuration");
        }
        config.item(index as usize)
    }

    fn item_goal(&self, item: &LevelItem, info: &ItemInfo) -> BotGoal {
        let memory = self.memory.borrow();
        BotGoal {
            origin: item.goal_origin(&memory),
            area: item.goal_area(&memory),
            mins: info.mins,
            maxs: info.maxs,
            entity: item.entity(&memory),
            number: item.number(&memory),
            flags: GOAL_FLAG_ITEM
                | if item.timeout(&memory) != 0.0 {
                    GOAL_FLAG_DROPPED
                } else {
                    0
                }
                | if item.flags(&memory) & 16 != 0 {
                    GOAL_FLAG_ROAM
                } else {
                    0
                },
            item_info: info.number,
        }
    }

    fn info_goal(&self, info: &MapLocation, prior: BotGoal) -> BotGoal {
        let memory = self.memory.borrow();
        BotGoal {
            origin: info.origin(&memory),
            area: info.area(&memory),
            mins: vec3(-8.0, -8.0, -8.0),
            maxs: vec3(8.0, 8.0, 8.0),
            entity: 0,
            number: prior.number,
            flags: prior.flags,
            item_info: prior.item_info,
        }
    }

    fn move_item(&self, item: &LevelItem, origin: Vec3, navigation: &dyn GoalNavigation) {
        if same_vector(item.origin(&self.memory.borrow()), origin) {
            return;
        }
        item.set_origin(&mut self.memory.borrow_mut(), origin);
        let config = self
            .config
            .as_ref()
            .expect("move item requires item config");
        let info = self.level_item_info(config, item);
        let position = navigation.best_reachable_area(origin, item_bounds(&info));
        item.set_goal_origin(&mut self.memory.borrow_mut(), position.origin);
        item.set_goal_area(&mut self.memory.borrow_mut(), position.area);
    }

    fn entity_numbers(host: &dyn GoalWorldHost) -> Vec<i32> {
        let mut entities = Vec::new();
        let mut previous = 0;
        let mut entity = host.next_entity(0);
        while entity != 0 {
            if entity <= previous || entity > 1_000_000 {
                panic!("AAS entity enumeration must increase within the configured entity range");
            }
            entities.push(entity);
            previous = entity;
            entity = host.next_entity(entity);
        }
        entities
    }

    pub fn goal_name(&self, number: i32) -> String {
        if is_source_goal_number(number) {
            return self
                .source_goals
                .iter()
                .find(|(key, _)| *key == number)
                .map(|(_, binding)| binding.name.clone())
                .unwrap_or_default();
        }
        let Some(config) = self.config.as_ref() else {
            return String::new();
        };
        self.find_level_item_by_number(number)
            .map(|item| self.level_item_info(config, &item).name)
            .unwrap_or_default()
    }

    pub fn write_goal_name(
        &self,
        number: i32,
        found: &mut dyn FnMut(&str),
        missing: &mut dyn FnMut(),
    ) {
        if is_source_goal_number(number) {
            match self.source_goals.iter().find(|(key, _)| *key == number) {
                Some((_, binding)) => found(&binding.name),
                None => missing(),
            }
            return;
        }
        let Some(config) = self.config.as_ref() else {
            return;
        };
        match self.find_level_item_by_number(number) {
            Some(item) => {
                let name = self.level_item_info(config, &item).name;
                found(&name);
            }
            None => missing(),
        }
    }

    pub fn get_level_item_goal(
        &mut self,
        index: i32,
        name: &GoalNameQuery<'_>,
        prior: Option<BotGoal>,
    ) -> Option<BotGoal> {
        let prior = prior.unwrap_or_else(BotGoal::blank);
        let config = self.config.as_ref()?;
        let mut pointer = self.level_head();
        if is_source_goal_number(index) {
            return self.next_source_item_goal(Some(index), name, prior);
        }
        if index >= 0 {
            let previous = self.find_level_item_by_number(index)?;
            pointer = previous.next(&self.memory.borrow());
        }
        let mut current = pointer;
        while current != 0 {
            let item = self.level_item(current);
            pointer = item.next(&self.memory.borrow());
            let (flags, info) = {
                let memory = self.memory.borrow();
                let flags = item.flags(&memory);
                let info = self.level_item_info(config, &item);
                (flags, info)
            };
            if self.allowed(flags) && flags & 8 == 0 && goal_name_matches(name, &info.name) {
                let mut goal = self.item_goal(&item, &info);
                goal.item_info = prior.item_info;
                goal.flags = GOAL_FLAG_ITEM
                    | if item.timeout(&self.memory.borrow()) != 0.0 {
                        GOAL_FLAG_DROPPED
                    } else {
                        0
                    };
                return Some(goal);
            }
            current = pointer;
        }
        self.next_source_item_goal(None, name, prior)
    }

    pub fn get_map_location_goal(
        &mut self,
        name: &GoalNameQuery<'_>,
        prior: Option<BotGoal>,
    ) -> Option<BotGoal> {
        let prior = prior.unwrap_or_else(BotGoal::blank);
        let mut pointer = self.location_head();
        while pointer != 0 {
            let location = self.info_entity(pointer);
            let next = location.next(&self.memory.borrow());
            if goal_name_matches(name, &location.name(&self.memory.borrow())) {
                return Some(self.info_goal(&location, prior));
            }
            pointer = next;
        }
        None
    }

    pub fn get_next_camp_spot_goal(
        &mut self,
        index: i32,
        prior: Option<BotGoal>,
    ) -> Option<(i32, BotGoal)> {
        let prior = prior.unwrap_or_else(BotGoal::blank);
        let position = index.max(0);
        let mut remaining = position;
        let mut pointer = self.camp_head();
        while pointer != 0 {
            let camp = self.info_entity(pointer);
            let next = camp.next(&self.memory.borrow());
            remaining -= 1;
            if remaining < 0 {
                return Some((position + 1, self.info_goal(&camp, prior)));
            }
            pointer = next;
        }
        None
    }

    pub fn find_entity_for_level_item(&mut self, number: i32) {
        if self.world.is_none() || self.config.is_none() {
            return;
        }
        let Some(item) = self.find_level_item_by_number(number) else {
            return;
        };
        let host = Rc::clone(&self.world.as_ref().expect("world").host);
        let config = self.config.as_ref().expect("item config");
        let info = self.level_item_info(config, &item);
        for entity in Self::entity_numbers(host.as_ref()) {
            let info_entity = host.entity_info(entity);
            if info_entity.model_index != 0
                && same_vector(info_entity.origin, info_entity.last_visible_origin)
                && info_entity.model_index == info.model_index
                && length3(sub3(item.origin(&self.memory.borrow()), info_entity.origin)) < 30.0
            {
                item.set_entity(&mut self.memory.borrow_mut(), entity);
            }
        }
    }

    pub fn update_entity_items(&mut self) {
        for item in self.level_items() {
            if item.timeout(&self.memory.borrow()) != 0.0
                && (item.timeout(&self.memory.borrow()) as f64) < self.now()
            {
                self.remove_level_item(&item);
                self.free_level_item(&item);
            }
        }
        if self.world.is_none() || self.config.is_none() {
            return;
        }
        let Some(navigation) = self
            .world
            .as_ref()
            .and_then(|world| world.navigation.clone())
        else {
            return;
        };
        let host = Rc::clone(&self.world.as_ref().expect("world").host);
        for entity in Self::entity_numbers(host.as_ref()) {
            let info = host.entity_info(entity);
            if info.type_ != 2
                || info.model_index == 0
                || !same_vector(info.origin, info.last_visible_origin)
            {
                continue;
            }
            if let Some(existing) = self.find_level_item(|item, memory| {
                item.entity(memory) != 0 && item.entity(memory) == entity
            }) {
                let config = self.config.as_ref().expect("item config");
                let existing_info = self.level_item_info(config, &existing);
                if existing_info.model_index == info.model_index {
                    self.move_item(&existing, info.origin, navigation.as_ref());
                    continue;
                }
                self.remove_level_item(&existing);
                self.free_level_item(&existing);
            }
            let unlinked = self.find_level_item(|item, memory| {
                item.entity(memory) == 0
                    && self.allowed(item.flags(memory))
                    && self
                        .level_item_info(self.config.as_ref().expect("item config"), item)
                        .model_index
                        == info.model_index
                    && length3(sub3(item.origin(memory), info.origin)) < 30.0
            });
            if let Some(unlinked) = unlinked {
                unlinked.set_entity(&mut self.memory.borrow_mut(), entity);
                self.move_item(&unlinked, info.origin, navigation.as_ref());
                if self.debug {
                    let config = self.config.as_ref().expect("item config");
                    let info = self.level_item_info(config, &unlinked);
                    self.write_log(&format!("linked item {} to an entity", info.classname));
                }
                continue;
            }
            let config = self.config.as_ref().expect("item config");
            let items = config.items();
            let Some(info_index) = items
                .iter()
                .position(|candidate| candidate.model_index == info.model_index)
            else {
                continue;
            };
            let Some(item) = self.alloc_level_item() else {
                continue;
            };
            item.set_entity(&mut self.memory.borrow_mut(), entity);
            item.set_number(
                &mut self.memory.borrow_mut(),
                self.initial_item_count() + entity,
            );
            item.set_info_index(&mut self.memory.borrow_mut(), info_index as i32);
            item.set_origin(&mut self.memory.borrow_mut(), info.origin);
            let item_info = items[info_index].clone();
            let goal = navigation.best_reachable_area(info.origin, item_bounds(&item_info));
            item.set_goal_area(&mut self.memory.borrow_mut(), goal.area);
            item.set_goal_origin(&mut self.memory.borrow_mut(), goal.origin);
            let Some(settings) = navigation.area(goal.area) else {
                panic!("invalid item goal area {}", goal.area);
            };
            if settings.contents & 128 != 0 {
                self.free_level_item(&item);
                continue;
            }
            item.set_timeout(&mut self.memory.borrow_mut(), f(self.now() + 30.0) as f32);
            self.add_level_item(&item);
        }
    }

    pub fn init_level_items(&mut self, world: Option<GoalWorld>) {
        let world = match world {
            Some(world) => world,
            None => match self.world.clone() {
                Some(world) => world,
                None => panic!("BotInitLevelItems requires a retained goal world"),
            },
        };
        self.world = Some(world.clone());
        self.source_goals.clear();
        self.init_info_entities(&world);
        if let Some(heap) = self.level_item_heap.take() {
            self.memory
                .borrow_mut()
                .free(Some(heap))
                .expect("level item heap");
        }
        let maximum = finite_float(
            self.max_level_items
                .as_ref()
                .map(|getter| getter())
                .unwrap_or(256.0),
            "max_levelitems",
        )
        .trunc() as i64;
        if !(1..=0x7fff_ffff).contains(&maximum) {
            panic!("maximum level items must be a positive signed 32-bit integer");
        }
        let heap = self
            .memory
            .borrow_mut()
            .allocate(
                maximum as usize * LEVEL_ITEM_BYTES,
                BlockKind::Heap,
                true,
                None,
            )
            .expect("level item heap");
        self.level_item_heap = Some(heap);
        for pointer in 1..maximum as u32 {
            let item = self.level_item(pointer);
            item.set_next(&mut self.memory.borrow_mut(), pointer + 1);
        }
        self.set_free_level_head(1);
        self.set_level_head(0);
        self.set_initial_item_count(0);
        let Some(config) = self.config.as_ref() else {
            return;
        };
        let Some(navigation) = world.navigation.clone() else {
            return;
        };
        let bsp = Rc::clone(&world.bsp_entities);
        let host = Rc::clone(&world.host);
        let items = config.items();
        for info in &items {
            if info.model_index != 0 {
                continue;
            }
            self.write_log(&format!("item {} has modelindex 0", info.classname));
        }
        let mut entity = bsp.next_entity(0);
        while entity != 0 {
            let Some(classname) = bsp_string(&bsp, entity, "classname") else {
                entity = bsp.next_entity(entity);
                continue;
            };
            let spawn_flags = bsp.int(entity, &BspKey::Text("spawnflags")).value;
            let Some(info_index) = items
                .iter()
                .position(|candidate| candidate.classname == classname)
            else {
                self.write_log(&format!("entity {classname} unknown item\r\n"));
                entity = bsp.next_entity(entity);
                continue;
            };
            let info = items[info_index].clone();
            let entity_origin = bsp.vector(entity, &BspKey::Text("origin"));
            if !entity_origin.found {
                self.report("error", &format!("item {classname} without origin\n"));
                entity = bsp.next_entity(entity);
                continue;
            }
            let mut origin = entity_origin.value;
            let bounds = item_bounds(&info);
            let mut goal_area = 0;
            if spawn_flags & 1 != 0 {
                let contents = host.point_contents(origin);
                if contents & 32 == 0 {
                    let end = add3(origin, vec3(0.0, 0.0, -32.0));
                    let fraction = host.trace(origin, end, Some(bounds), -1, 1 | 0x10000);
                    if fraction >= 1.0 {
                        goal_area = navigation.best_reachable_from_jump_pad_area(origin, bounds);
                        self.write_log(&format!(
                            "item {} reachable from jumppad area {goal_area}\r\n",
                            info.classname
                        ));
                        if goal_area == 0 {
                            entity = bsp.next_entity(entity);
                            continue;
                        }
                    }
                }
            }
            let Some(item) = self.alloc_level_item() else {
                return;
            };
            let number = self.initial_item_count() + 1;
            item.set_number(&mut self.memory.borrow_mut(), number);
            self.set_initial_item_count(number);
            self.validate_source_goal_range();
            item.set_timeout(&mut self.memory.borrow_mut(), 0.0);
            item.set_entity(&mut self.memory.borrow_mut(), 0);
            let mut flags = 0;
            if bsp.int(entity, &BspKey::Text("notfree")).value != 0 {
                flags |= 1;
            }
            if bsp.int(entity, &BspKey::Text("notteam")).value != 0 {
                flags |= 2;
            }
            if bsp.int(entity, &BspKey::Text("notsingle")).value != 0 {
                flags |= 4;
            }
            if bsp.int(entity, &BspKey::Text("notbot")).value != 0 {
                flags |= 8;
            }
            if classname == "item_botroam" {
                flags |= 16;
                item.set_weight(
                    &mut self.memory.borrow_mut(),
                    bsp.float(entity, &BspKey::Text("weight")).value as f32,
                );
            }
            item.set_flags(&mut self.memory.borrow_mut(), flags);
            if spawn_flags & 1 == 0 {
                let dropped = navigation.drop_to_floor(origin, bounds);
                origin = dropped.origin;
                if !dropped.success {
                    self.report(
                        "message",
                        &format!(
                            "{classname} in solid at ({} {} {})\n",
                            goal_float_text(origin.x, 1),
                            goal_float_text(origin.y, 1),
                            goal_float_text(origin.z, 1)
                        ),
                    );
                }
            }
            item.set_info_index(&mut self.memory.borrow_mut(), info_index as i32);
            item.set_origin(&mut self.memory.borrow_mut(), origin);
            let position = if goal_area == 0 {
                navigation.best_reachable_area(origin, bounds)
            } else {
                BestReachableResult {
                    area: goal_area,
                    origin,
                }
            };
            item.set_goal_area(&mut self.memory.borrow_mut(), position.area);
            item.set_goal_origin(&mut self.memory.borrow_mut(), position.origin);
            if position.area == 0 {
                self.report(
                    "message",
                    &format!(
                        "{classname} not reachable for bots at ({} {} {})\n",
                        goal_float_text(origin.x, 1),
                        goal_float_text(origin.y, 1),
                        goal_float_text(origin.z, 1)
                    ),
                );
            }
            self.add_level_item(&item);
            entity = bsp.next_entity(entity);
        }
        self.report(
            "message",
            &format!("found {} level items\n", self.initial_item_count()),
        );
    }

    pub fn choose_ltg_item(
        &mut self,
        handle: i32,
        origin: Vec3,
        inventory: &WeightInventory<'_>,
        travel_flags: i32,
    ) -> bool {
        self.choose_item(handle, origin, inventory, travel_flags, ChooseChoice::Long)
    }

    pub fn choose_nbg_item(
        &mut self,
        handle: i32,
        origin: Vec3,
        inventory: &WeightInventory<'_>,
        travel_flags: i32,
        long_term_goal: Option<BotGoal>,
        max_time: f64,
    ) -> bool {
        self.choose_item(
            handle,
            origin,
            inventory,
            travel_flags,
            ChooseChoice::Nearby {
                long_term_goal,
                max_time,
            },
        )
    }

    pub fn item_goal_in_vis_but_not_visible(
        &mut self,
        viewer: i32,
        eye: Vec3,
        _view_angles: Vec3,
        goal: BotGoal,
    ) -> bool {
        let status = self.source_goal_status(viewer, goal);
        if status != SourceGoalStatus::Native {
            return status == SourceGoalStatus::Unavailable;
        }
        if goal.flags & GOAL_FLAG_ITEM == 0 || self.world.is_none() {
            return false;
        }
        let middle = add3(goal.origin, scale3(add3(goal.mins, goal.mins), 0.5));
        let host = Rc::clone(&self.world.as_ref().expect("world").host);
        if host.trace(eye, middle, None, viewer, 1) < 1.0 || goal.entity <= 0 {
            return false;
        }
        host.entity_info(goal.entity).last_update_time < self.now() - 0.5
    }

    fn choose_item(
        &mut self,
        handle: i32,
        origin: Vec3,
        inventory: &WeightInventory<'_>,
        travel_flags: i32,
        choice: ChooseChoice,
    ) -> bool {
        let Some(state) = self.state(handle) else {
            return false;
        };
        if state.weight_config().is_none() || self.world.is_none() {
            return false;
        }
        let Some(navigation) = self
            .world
            .as_ref()
            .and_then(|world| world.navigation.clone())
        else {
            return false;
        };
        let mut area = navigation.reachability_area(origin, state.client());
        if area == 0
            || navigation
                .area(area)
                .is_none_or(|info| info.reachable_area_count == 0)
        {
            area = state.last_reachability_area();
        }
        state.set_last_reachability_area(area);
        if area == 0 {
            return false;
        }
        let navigation_ref = navigation.as_ref();
        let long_term_time = match &choice {
            ChooseChoice::Nearby {
                long_term_goal: Some(long_term),
                ..
            } => self.travel_time(navigation_ref, area, origin, long_term.area, travel_flags),
            _ => 99999.0,
        };
        if self.config.is_none() {
            return false;
        }
        let client = state.client();
        let candidates = self.item_candidates(client);
        let random = self
            .random
            .as_ref()
            .expect("goal library requires a random source")
            .clone();
        let mut best_weight = 0.0f64;
        let mut best: Option<ItemCandidate> = None;
        for candidate in candidates {
            let weight: f64 = match &candidate {
                ItemCandidate::Native(item) => {
                    let (flags, goal_area, entity, timeout, item_flags_weight) = {
                        let memory = self.memory.borrow();
                        (
                            item.flags(&memory),
                            item.goal_area(&memory),
                            item.entity(&memory),
                            item.timeout(&memory),
                            item.weight(&memory),
                        )
                    };
                    if !self.allowed(flags)
                        || flags & 8 != 0
                        || goal_area == 0
                        || (entity == 0 && flags & 16 == 0)
                    {
                        continue;
                    }
                    if let Some(pickups) = self
                        .world
                        .as_ref()
                        .and_then(|world| world.source_pickups.clone())
                    {
                        if pickups.owns_item_goal(client, entity) {
                            continue;
                        }
                    }
                    let Some(indexes) = state.weight_indexes() else {
                        panic!("item weight indexes have not been initialized");
                    };
                    let info = {
                        let config = self.config.as_ref().expect("item config");
                        self.level_item_info(config, item)
                    };
                    let offset = info.number as usize * 4;
                    if offset + 4 > self.memory.borrow().bytes(indexes).len() {
                        panic!("item weight index is stale for the current item configuration");
                    }
                    let index = get_i32(&self.memory.borrow(), indexes, offset);
                    if index < 0 {
                        continue;
                    }
                    let config = state.weight_config().expect("weight config");
                    let mut weight = config.borrow().evaluate_undecided(
                        index as usize,
                        inventory,
                        &mut RandomAdapter(&*random),
                    );
                    if timeout != 0.0 {
                        weight = f(weight
                            + f(self
                                .dropped_weight
                                .as_ref()
                                .map(|getter| getter())
                                .unwrap_or(1000.0)));
                    }
                    if flags & 16 != 0 {
                        weight = f(weight * item_flags_weight as f64);
                    }
                    weight
                }
                ItemCandidate::Source { utility, .. } => f(*utility),
            };
            if !matches!(weight.partial_cmp(&0.0), Some(std::cmp::Ordering::Greater)) {
                continue;
            }
            let (goal_area, number) = match &candidate {
                ItemCandidate::Native(item) => {
                    let memory = self.memory.borrow();
                    (item.goal_area(&memory), item.number(&memory))
                }
                ItemCandidate::Source { goal, .. } => (goal.area, goal.number),
            };
            let time = self.travel_time(navigation_ref, area, origin, goal_area, travel_flags);
            if time <= 0.0 {
                continue;
            }
            if let ChooseChoice::Nearby { max_time, .. } = &choice {
                if !matches!(
                    time.partial_cmp(&f(*max_time)),
                    Some(std::cmp::Ordering::Less)
                ) {
                    continue;
                }
            }
            if self.avoid_goal_time(handle, number) - time * 0.009 > 0.0 {
                continue;
            }
            let weight = f(weight / (f(time) * 0.01));
            if !matches!(
                weight.partial_cmp(&best_weight),
                Some(std::cmp::Ordering::Greater)
            ) {
                continue;
            }
            if let ChooseChoice::Nearby { long_term_goal, .. } = &choice {
                let return_leg = match &candidate {
                    ItemCandidate::Source { .. } => true,
                    ItemCandidate::Native(item) => item.timeout(&self.memory.borrow()) == 0.0,
                };
                if let Some(long_term) = long_term_goal {
                    let goal_origin = match &candidate {
                        ItemCandidate::Native(item) => item.goal_origin(&self.memory.borrow()),
                        ItemCandidate::Source { goal, .. } => goal.origin,
                    };
                    let back = if return_leg {
                        self.travel_time(
                            navigation_ref,
                            goal_area,
                            goal_origin,
                            long_term.area,
                            travel_flags,
                        )
                    } else {
                        0.0
                    };
                    if back > long_term_time {
                        continue;
                    }
                }
            }
            best_weight = weight;
            best = Some(match candidate {
                ItemCandidate::Native(item) => ItemCandidate::Native(item),
                ItemCandidate::Source { goal, utility } => ItemCandidate::Source { goal, utility },
            });
        }
        let Some(best) = best else {
            return false;
        };
        if let ItemCandidate::Native(item) = &best {
            let config = self.config.as_ref().expect("item config");
            let info = self.level_item_info(config, item);
            let number = item.number(&self.memory.borrow());
            let timeout = item.timeout(&self.memory.borrow());
            self.add_avoid(
                &state,
                number,
                if timeout != 0.0 {
                    10.0
                } else {
                    default_avoid_time(&info)
                },
            );
            self.push_goal(handle, self.item_goal(item, &info));
        } else if let ItemCandidate::Source { goal, .. } = &best {
            let goal = *goal;
            self.push_goal(handle, goal);
        }
        true
    }

    pub fn source_goal_status(&mut self, client: i32, goal: BotGoal) -> SourceGoalStatus {
        if !is_source_goal_number(goal.number) {
            return SourceGoalStatus::Native;
        }
        let Some((_, binding)) = self
            .source_goals
            .iter()
            .find(|(key, _)| *key == goal.number)
            .cloned()
        else {
            return SourceGoalStatus::Unavailable;
        };
        let Some(pickups) = self
            .world
            .as_ref()
            .and_then(|world| world.source_pickups.clone())
        else {
            return SourceGoalStatus::Unavailable;
        };
        let current = pickups.inspect(client, &binding.actor);
        let same = self
            .source_goals
            .iter()
            .find(|(key, _)| *key == goal.number)
            .is_some_and(|(_, stored)| {
                stored.name == binding.name && stored.actor.equals(&binding.actor)
            });
        let available = same
            && match &current {
                Some(current) => {
                    current.actor.equals(&binding.actor)
                        && current.entity == goal.entity
                        && current.utility > 0.0
                }
                None => false,
            };
        if available {
            SourceGoalStatus::Available
        } else {
            SourceGoalStatus::Unavailable
        }
    }

    fn validate_source_goal_range(&self) {
        if self
            .world
            .as_ref()
            .is_some_and(|world| world.source_pickups.is_some())
            && self.initial_item_count() + 1_000_000 >= SOURCE_GOAL_NUMBER_MIN
        {
            panic!("Native item goal numbers overlap the reserved source pickup range");
        }
    }

    fn item_candidates(&mut self, client: i32) -> Vec<ItemCandidate> {
        let mut candidates: Vec<ItemCandidate> = self
            .level_items()
            .into_iter()
            .map(ItemCandidate::Native)
            .collect();
        let Some(pickups) = self
            .world
            .as_ref()
            .and_then(|world| world.source_pickups.clone())
        else {
            return candidates;
        };
        let Some(navigation) = self
            .world
            .as_ref()
            .and_then(|world| world.navigation.clone())
        else {
            return candidates;
        };
        self.validate_source_goal_range();
        for raw in pickups.candidates(client) {
            let Some(current) = pickups.inspect(client, &raw.actor) else {
                continue;
            };
            if !current.actor.equals(&raw.actor)
                || !matches!(
                    current.utility.partial_cmp(&0.0),
                    Some(std::cmp::Ordering::Greater)
                )
            {
                continue;
            }
            if self.source_goals_by_actor.len() != self.source_goals.len() {
                self.source_goals_by_actor.clear();
                for (index, (_, binding)) in self.source_goals.iter().enumerate() {
                    self.source_goals_by_actor.push((
                        format!("{}:{}", binding.actor.slot(), binding.actor.generation()),
                        index,
                    ));
                }
            }
            let key = format!("{}:{}", current.actor.slot(), current.actor.generation());
            let mut binding_index = self
                .source_goals_by_actor
                .iter()
                .find(|(name, _)| *name == key)
                .map(|(_, index)| *index);
            if let Some(index) = binding_index {
                if !self.source_goals[index].1.actor.equals(&current.actor) {
                    binding_index = None;
                }
            }
            let world_min = add3(current.origin, current.bounds.min);
            let world_max = add3(current.origin, current.bounds.max);
            let center = scale3(add3(world_min, world_max), 0.5);
            let position = navigation.best_reachable_area(
                center,
                Bounds {
                    min: sub3(world_min, center),
                    max: sub3(world_max, center),
                },
            );
            if position.area == 0 {
                continue;
            }
            let mins = sub3(world_min, position.origin);
            let maxs = sub3(world_max, position.origin);
            if let Some(index) = binding_index {
                let binding = &mut self.source_goals[index].1;
                binding.goal = BotGoal {
                    origin: position.origin,
                    area: position.area,
                    mins,
                    maxs,
                    entity: current.entity,
                    number: binding.goal.number,
                    flags: binding.goal.flags,
                    item_info: binding.goal.item_info,
                };
                binding.name = current.name.clone();
                candidates.push(ItemCandidate::Source {
                    goal: binding.goal,
                    utility: current.utility,
                });
            } else {
                if !is_source_goal_number(self.next_source_goal) {
                    panic!("Source pickup goal number range exhausted");
                }
                let number = self.next_source_goal;
                self.next_source_goal -= 1;
                let goal = BotGoal {
                    origin: position.origin,
                    area: position.area,
                    mins,
                    maxs,
                    entity: current.entity,
                    number,
                    flags: GOAL_FLAG_ITEM,
                    item_info: -1,
                };
                let actor_key = format!("{}:{}", current.actor.slot(), current.actor.generation());
                let binding = SourceGoalBinding {
                    actor: current.actor,
                    name: current.name.clone(),
                    goal,
                };
                self.source_goals.push((number, binding));
                self.source_goals_by_actor
                    .push((actor_key, self.source_goals.len() - 1));
                candidates.push(ItemCandidate::Source {
                    goal,
                    utility: current.utility,
                });
            }
        }
        candidates
    }

    fn next_source_item_goal(
        &mut self,
        after: Option<i32>,
        name: &GoalNameQuery<'_>,
        prior: BotGoal,
    ) -> Option<BotGoal> {
        let mut next = after.is_none();
        for (number, binding) in &self.source_goals {
            if !next {
                if Some(*number) == after {
                    next = true;
                }
                continue;
            }
            if goal_name_matches(name, &binding.name) {
                let mut goal = binding.goal;
                goal.item_info = prior.item_info;
                return Some(goal);
            }
        }
        None
    }

    fn travel_time(
        &self,
        navigation: &dyn GoalNavigation,
        area: i32,
        origin: Vec3,
        goal_area: i32,
        travel_flags: i32,
    ) -> f64 {
        match navigation.route(area, origin, goal_area, travel_flags) {
            RouteResult::Found(time) => time,
            RouteResult::Unreachable => 0.0,
        }
    }

    fn allowed(&self, flags: i32) -> bool {
        let selected = match self.configured_game_type {
            2 => 4,
            gt if gt >= 3 => 2,
            _ => 1,
        };
        flags & selected == 0
    }
}

enum ChooseChoice {
    Long,
    Nearby {
        long_term_goal: Option<BotGoal>,
        max_time: f64,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SourceGoalStatus {
    Native,
    Available,
    Unavailable,
}

impl<'a> BotGoalLibrary<'a> {
    pub fn checkpoint(&self, capture: &BotMemoryCapture) -> serde_json::Value {
        let references = self.references.borrow();
        let configs: Vec<serde_json::Value> = references
            .configs
            .iter()
            .map(|(pointer, config)| {
                serde_json::json!({
                    "pointer": pointer,
                    "config": self.weights.borrow().reference(config) as i64,
                })
            })
            .collect();
        let indexes: Vec<serde_json::Value> = references
            .indexes
            .iter()
            .map(|(pointer, allocation)| {
                serde_json::json!({
                    "pointer": pointer,
                    "allocation": capture.reference(*allocation).expect("indexes ref"),
                })
            })
            .collect();
        drop(references);
        let states: Vec<serde_json::Value> = self
            .states
            .iter()
            .enumerate()
            .filter(|(_, state)| state.is_some())
            .map(|(handle, state)| {
                let state = state.as_ref().expect("state");
                serde_json::json!({
                    "handle": handle,
                    "allocation": capture.reference(state.allocation).expect("state ref"),
                })
            })
            .collect();
        serde_json::json!({
            "generation": self.generation,
            "setupRevision": self.setup_revision,
            "mapRevision": self.map_revision,
            "configuredGameType": self.configured_game_type,
            "hasWorld": self.world.is_some(),
            "reported": self
                .reported
                .iter()
                .map(|entry| serde_json::json!({
                    "severity": entry.severity,
                    "message": entry.message,
                }))
                .collect::<Vec<_>>(),
            "nextId": references_next_id(&self.references),
            "configs": configs,
            "indexes": indexes,
            "states": states,
            "config": match &self.config {
                None => serde_json::Value::Null,
                Some(config) => serde_json::json!({
                    "allocation": capture.reference(config.allocation()).expect("config ref"),
                    "path": config.path,
                    "diagnostics": config
                        .diagnostics()
                        .iter()
                        .map(|entry| serde_json::json!({
                            "severity": entry.severity,
                            "message": entry.message,
                            "path": entry.path,
                            "line": entry.line,
                            "column": entry.column,
                        }))
                        .collect::<Vec<_>>(),
                }),
            },
            "nextSourceGoal": self.next_source_goal,
            "sourceGoals": self
                .source_goals
                .iter()
                .map(|(number, binding)| serde_json::json!({
                    "number": number,
                    "actor": {
                        "slot": binding.actor.slot(),
                        "generation": binding.actor.generation(),
                    },
                    "name": binding.name,
                    "goal": {
                        "origin": vec_json(binding.goal.origin),
                        "mins": vec_json(binding.goal.mins),
                        "maxs": vec_json(binding.goal.maxs),
                        "area": binding.goal.area,
                        "entity": binding.goal.entity,
                        "number": binding.goal.number,
                        "flags": binding.goal.flags,
                        "itemInfo": binding.goal.item_info,
                    },
                }))
                .collect::<Vec<_>>(),
            "levelItemHeap": match self.level_item_heap {
                None => serde_json::Value::Null,
                Some(heap) => serde_json::json!(capture.reference(heap).expect("heap ref")),
            },
            "mapWords": self.map_words.iter().map(|byte| *byte as i64).collect::<Vec<_>>(),
            "nextInfoPointer": self.next_info_pointer,
            "infoEntities": self
                .info_entities
                .iter()
                .map(|(pointer, location)| serde_json::json!({
                    "pointer": pointer,
                    "allocation": capture.reference(location.allocation).expect("info ref"),
                    "kind": if location.is_camp { "camp" } else { "location" },
                }))
                .collect::<Vec<_>>(),
        })
    }

    pub fn restore(
        &mut self,
        value: &serde_json::Value,
        memory: &BotMemoryRestore,
        world: Option<GoalWorld>,
        actor: &dyn Fn(quake_persistence::SavedActorId) -> ActorId,
    ) -> Result<(), String> {
        let reader = SaveReader::with_path(value, "bot.goals");
        let generation = reader
            .field("generation")
            .and_then(|f| f.integer(0))
            .map_err(|e| e.to_string())?;
        let setup_revision = reader
            .field("setupRevision")
            .and_then(|f| f.integer(0))
            .map_err(|e| e.to_string())?;
        let map_revision = reader
            .field("mapRevision")
            .and_then(|f| f.integer(0))
            .map_err(|e| e.to_string())?;
        let configured_game_type = reader
            .field("configuredGameType")
            .and_then(|f| f.integer(0))
            .map_err(|e| e.to_string())?;
        let has_world = reader
            .field("hasWorld")
            .and_then(|f| f.boolean())
            .map_err(|e| e.to_string())?;
        let reported = reader
            .field("reported")
            .and_then(|f| {
                f.list(|entry| {
                    Ok(GoalDiagnostic {
                        severity: entry
                            .field("severity")?
                            .choice(&["message", "warning", "error", "fatal"])?,
                        message: entry.field("message")?.string()?,
                    })
                })
            })
            .map_err(|e| e.to_string())?;
        let next_id = reader
            .field("nextId")
            .and_then(|f| f.integer(1))
            .map_err(|e| e.to_string())?;
        let configs = reader
            .field("configs")
            .and_then(|f| {
                f.list(|entry| {
                    Ok((
                        entry.field("pointer")?.integer(1)?,
                        entry.field("config")?.integer(0)?,
                    ))
                })
            })
            .map_err(|e| e.to_string())?;
        let indexes = reader
            .field("indexes")
            .and_then(|f| {
                f.list(|entry| {
                    Ok((
                        entry.field("pointer")?.integer(1)?,
                        entry.field("allocation")?.integer(0)?,
                    ))
                })
            })
            .map_err(|e| e.to_string())?;
        let states = reader
            .field("states")
            .and_then(|f| {
                f.list(|entry| {
                    Ok((
                        entry.field("handle")?.integer(1)?,
                        entry.field("allocation")?.integer(0)?,
                    ))
                })
            })
            .map_err(|e| e.to_string())?;
        let config = reader
            .field("config")
            .and_then(|f| {
                f.nullable(|entry| {
                    let diagnostics = entry.field("diagnostics")?.list(|item| {
                        Ok(ScriptDiagnostic {
                            severity: item.field("severity")?.string()?,
                            message: item.field("message")?.string()?,
                            path: item.field("path")?.string()?,
                            line: item.field("line")?.integer(0)? as i32,
                            column: item.field("column")?.integer(0)? as i32,
                        })
                    })?;
                    Ok((
                        entry.field("allocation")?.integer(0)?,
                        entry.field("path")?.string()?,
                        diagnostics,
                    ))
                })
            })
            .map_err(|e| e.to_string())?
            .map(|(allocation, path, diagnostics)| SavedItemConfig {
                allocation,
                path,
                diagnostics,
            });
        let next_source_goal = reader
            .field("nextSourceGoal")
            .and_then(|f| f.integer(0))
            .map_err(|e| e.to_string())?;
        let source_goals = reader
            .field("sourceGoals")
            .and_then(|f| {
                f.list(|entry| {
                    let goal_field = entry.field("goal")?;
                    Ok(SavedSourceGoal {
                        number: entry.field("number")?.integer(0)?,
                        actor: {
                            let actor = entry.field("actor")?;
                            quake_persistence::SavedActorId {
                                slot: actor.field("slot")?.integer(0)?,
                                generation: actor.field("generation")?.integer(0)?,
                            }
                        },
                        name: entry.field("name")?.string()?,
                        goal: SavedGoal {
                            origin: read_vec(&goal_field.field("origin")?)?,
                            mins: read_vec(&goal_field.field("mins")?)?,
                            maxs: read_vec(&goal_field.field("maxs")?)?,
                            area: goal_field.field("area")?.integer(0)?,
                            entity: goal_field.field("entity")?.integer(0)?,
                            number: goal_field.field("number")?.integer(0)?,
                            flags: goal_field.field("flags")?.integer(0)?,
                            item_info: goal_field.field("itemInfo")?.integer(0)?,
                        },
                    })
                })
            })
            .map_err(|e| e.to_string())?;
        let level_item_heap = reader
            .field("levelItemHeap")
            .and_then(|f| f.nullable(|entry| entry.integer(0)))
            .map_err(|e| e.to_string())?;
        let map_words = reader
            .field("mapWords")
            .and_then(|f| f.list(|entry| entry.integer(0)))
            .map_err(|e| e.to_string())?;
        let next_info_pointer = reader
            .field("nextInfoPointer")
            .and_then(|f| f.integer(1))
            .map_err(|e| e.to_string())?;
        let info_entities = reader
            .field("infoEntities")
            .and_then(|f| {
                f.list(|entry| {
                    Ok((
                        entry.field("pointer")?.integer(1)?,
                        entry.field("allocation")?.integer(0)?,
                        entry.field("kind")?.choice(&["camp", "location"])?,
                    ))
                })
            })
            .map_err(|e| e.to_string())?;
        if self.states.iter().any(|state| state.is_some())
            || self.config.is_some()
            || self.world.is_some()
            || has_world != world.is_some()
            || map_words.len() != 20
            || map_words.iter().any(|byte| !(0..=255).contains(byte))
            || ![generation, setup_revision, map_revision]
                .iter()
                .all(|value| (0..=i64::MAX).contains(value))
            || ![next_id, next_info_pointer]
                .iter()
                .all(|value| (1..=0x1_0000_0000).contains(value))
        {
            return Err("Invalid goal library restoration".to_string());
        }
        let mut pointers: Vec<i64> = Vec::new();
        let mut admit = |pointer: i64| -> Result<(), String> {
            if pointer < 1 || pointer >= next_id || pointers.contains(&pointer) {
                return Err("Invalid saved goal pointer".to_string());
            }
            pointers.push(pointer);
            Ok(())
        };
        let mut references = self.references.borrow_mut();
        for (pointer, target) in &configs {
            admit(*pointer)?;
            let config = self
                .weights
                .borrow()
                .resolve(*target as usize)
                .ok_or_else(|| "Invalid saved goal pointer".to_string())?;
            let key = self.weights.borrow().reference(&config);
            if references.config_ids.contains_key(&key) {
                return Err("Duplicate saved goal weight identity".to_string());
            }
            references.configs.insert(*pointer as u32, config);
            references.config_ids.insert(key, *pointer as u32);
        }
        drop(references);
        for (pointer, target) in &indexes {
            admit(*pointer)?;
            self.references
                .borrow_mut()
                .indexes
                .insert(*pointer as u32, memory.allocation(*target as usize)?);
        }
        for (handle, allocation_ref) in &states {
            if *handle < 1
                || *handle > MAX_GOAL_STATES as i64
                || self.states[*handle as usize].is_some()
            {
                return Err("Invalid saved goal state handle".to_string());
            }
            let allocation = memory.allocation(*allocation_ref as usize)?;
            if self.memory.borrow().bytes(allocation).len() != GOAL_STATE_BYTES {
                return Err("Saved goal state allocation size mismatch".to_string());
            }
            let state = GoalState::new(
                allocation,
                Rc::clone(&self.memory),
                Rc::clone(&self.references),
            );
            let _ = state.weight_config();
            let _ = state.weight_indexes();
            if state.stack_top() < 0 || state.stack_top() > MAX_GOAL_STACK as i32 {
                return Err("Saved goal stack exceeds capacity".to_string());
            }
            self.states[*handle as usize] = Some(state);
        }
        if let Some(saved) = config {
            let allocation = memory.allocation(saved.allocation as usize)?;
            let bytes_len = self.memory.borrow().bytes(allocation).len();
            if bytes_len < ITEM_CONFIG_BYTES {
                return Err("Saved item configuration is truncated".to_string());
            }
            let count = get_i32(&self.memory.borrow(), allocation, 0);
            if count < 0 || ITEM_CONFIG_BYTES + count as usize * ITEM_INFO_BYTES > bytes_len {
                return Err("Saved item count exceeds allocation".to_string());
            }
            self.config = Some(bind_item_config(
                Rc::clone(&self.memory),
                allocation,
                saved.path,
                saved.diagnostics,
            ));
        }
        for saved in &source_goals {
            if !is_source_goal_number(saved.number as i32)
                || self
                    .source_goals
                    .iter()
                    .any(|(key, _)| *key == saved.number as i32)
            {
                return Err("Invalid saved source pickup goal identity".to_string());
            }
            self.source_goals.push((
                saved.number as i32,
                SourceGoalBinding {
                    actor: actor(quake_persistence::SavedActorId {
                        slot: saved.actor.slot,
                        generation: saved.actor.generation,
                    }),
                    name: saved.name.clone(),
                    goal: saved.goal.to_bot_goal(),
                },
            ));
        }
        self.level_item_heap = match level_item_heap {
            None => None,
            Some(heap) => Some(memory.allocation(heap as usize)?),
        };
        if let Some(heap) = self.level_item_heap {
            if !self
                .memory
                .borrow()
                .bytes(heap)
                .len()
                .is_multiple_of(LEVEL_ITEM_BYTES)
            {
                return Err("Saved level item heap size mismatch".to_string());
            }
        }
        for (pointer, allocation_ref, kind) in &info_entities {
            if *pointer < 1
                || *pointer >= next_info_pointer
                || self.info_entities.contains_key(&(*pointer as u32))
            {
                return Err("Invalid saved goal info pointer".to_string());
            }
            let allocation = memory.allocation(*allocation_ref as usize)?;
            let is_camp = kind == "camp";
            if self.memory.borrow().bytes(allocation).len()
                != if is_camp {
                    CAMP_SPOT_BYTES
                } else {
                    MAP_LOCATION_BYTES
                }
            {
                return Err("Saved goal info allocation size mismatch".to_string());
            }
            self.info_entities.insert(
                *pointer as u32,
                MapLocation {
                    allocation,
                    pointer: *pointer as u32,
                    next_offset: if is_camp { 160 } else { 144 },
                    is_camp,
                },
            );
        }
        for (index, byte) in map_words.iter().enumerate() {
            self.map_words[index] = *byte as u8;
        }
        self.references.borrow_mut().next_id = next_id as u32;
        self.next_info_pointer = next_info_pointer as u32;
        self.next_source_goal = next_source_goal as i32;
        self.generation = generation;
        self.setup_revision = setup_revision;
        self.map_revision = map_revision;
        self.configured_game_type = configured_game_type as i32;
        self.world = world;
        self.reported.extend(reported);
        let visit = |start: u32, next: &dyn Fn(&Self, u32) -> u32| -> Result<(), String> {
            let mut seen = Vec::new();
            let mut pointer = start;
            while pointer != 0 {
                if seen.contains(&pointer) {
                    return Err("Saved goal list has a cycle".to_string());
                }
                seen.push(pointer);
                pointer = next(self, pointer);
            }
            Ok(())
        };
        visit(
            self.level_head(),
            &|library: &BotGoalLibrary<'_>, pointer| {
                library.level_item(pointer).next(&library.memory.borrow())
            },
        )?;
        visit(
            self.free_level_head(),
            &|library: &BotGoalLibrary<'_>, pointer| {
                library.level_item(pointer).next(&library.memory.borrow())
            },
        )?;
        visit(
            self.location_head(),
            &|library: &BotGoalLibrary<'_>, pointer| {
                library.info_entity(pointer).next(&library.memory.borrow())
            },
        )?;
        visit(
            self.camp_head(),
            &|library: &BotGoalLibrary<'_>, pointer| {
                library.info_entity(pointer).next(&library.memory.borrow())
            },
        )?;
        Ok(())
    }
}

fn references_next_id(references: &Rc<RefCell<GoalReferences>>) -> i64 {
    references.borrow().next_id as i64
}

fn vec_json(value: Vec3) -> serde_json::Value {
    serde_json::json!({
        "x": value.x,
        "y": value.y,
        "z": value.z,
    })
}

struct SavedItemConfig {
    allocation: i64,
    path: String,
    diagnostics: Vec<ScriptDiagnostic>,
}

struct SavedSourceGoal {
    number: i64,
    actor: quake_persistence::SavedActorId,
    name: String,
    goal: SavedGoal,
}

struct SavedGoal {
    origin: Vec3,
    mins: Vec3,
    maxs: Vec3,
    area: i64,
    entity: i64,
    number: i64,
    flags: i64,
    item_info: i64,
}

impl SavedGoal {
    fn to_bot_goal(&self) -> BotGoal {
        BotGoal {
            origin: self.origin,
            area: self.area as i32,
            mins: self.mins,
            maxs: self.maxs,
            entity: self.entity as i32,
            number: self.number as i32,
            flags: self.flags as i32,
            item_info: self.item_info as i32,
        }
    }
}

fn read_vec(
    reader: &SaveReader<'_>,
) -> Result<Vec3, quake_persistence::save_value::SaveFormatError> {
    Ok(Vec3 {
        x: reader.field("x")?.number()? as f32,
        y: reader.field("y")?.number()? as f32,
        z: reader.field("z")?.number()? as f32,
    })
}
