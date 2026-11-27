// SPDX-License-Identifier: GPL-2.0-or-later
//! Bot weapon configuration and selection translated from id
//! Software's `code/botlib/be_ai_weap.c` and `code/game/be_ai_weap.h`.
//! Port of `bots/behavior/library/weapons.ts`.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use quake_contracts::math::Vec3;

use crate::behavior::library::memory::{
    BlockKind, BotMemory, BotMemoryAllocation, BotMemoryCapture, BotMemoryCheckpoint,
    BotMemoryOptions, BotMemoryRestore,
};
use crate::behavior::library::script_sources::BotScriptSources;
use crate::behavior::library::structure::{
    field_type, write_structure, StructureDefinition, StructureField, StructureFieldDefinition,
    StructureReader, StructureTokenSource,
};
use crate::behavior::library::weights::{WeightInventory, WeightLoadFailure};
use crate::behavior::library::SharedOrBorrowed;
use crate::legacy_script::lexer::{ScriptDiagnostic, ScriptLanguageError};
use crate::legacy_script::preprocessor::{
    IncludeResolver, PreprocessorOptions, ScriptSourceReader,
};
use crate::legacy_script::token_memory::{ScriptToken, ScriptTokenRecord};
use quake_persistence::save_value::SaveReader;

pub const MAX_WEAPON_STATES: usize = 64;
pub const PROJECTILE_WINDOW_DAMAGE: i32 = 1;
pub const PROJECTILE_RETURN: i32 = 2;
pub const WEAPON_FIRE_RELEASED: i32 = 1;
pub const DAMAGE_TYPE_IMPACT: i32 = 1;
pub const DAMAGE_TYPE_RADIAL: i32 = 2;
pub const DAMAGE_TYPE_VISIBLE: i32 = 4;

const DEFAULT_WEAPON_CAPACITY: i32 = 32;
const DEFAULT_PROJECTILE_CAPACITY: i32 = 32;
const MAX_CONFIG_PATH_BYTES: usize = 63;
const WEAPON_CONFIG_BYTES: usize = 16;
const WEAPON_INFO_BYTES: usize = 552;
const PROJECTILE_INFO_BYTES: usize = 208;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum WeaponLoadResult {
    NoError = 0,
    CannotLoadWeaponWeights = 11,
    CannotLoadWeaponConfig = 12,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ProjectileInfo {
    pub name: String,
    pub model: String,
    pub flags: i32,
    pub gravity: f64,
    pub damage: i32,
    pub radius: f64,
    pub visible_damage: i32,
    pub damage_type: i32,
    pub health_increase: i32,
    pub push: f64,
    pub detonation: f64,
    pub bounce: f64,
    pub bounce_friction: f64,
    pub bounce_stop: f64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WeaponInfo {
    pub valid: bool,
    pub number: i32,
    pub name: String,
    pub model: String,
    pub level: i32,
    pub weapon_inventory_index: i32,
    pub flags: i32,
    pub projectile: String,
    pub projectile_count: i32,
    pub horizontal_spread: f64,
    pub vertical_spread: f64,
    pub speed: f64,
    pub acceleration: f64,
    pub recoil: Vec3,
    pub offset: Vec3,
    pub angle_offset: Vec3,
    pub extra_z_velocity: f64,
    pub ammo_amount: i32,
    pub ammo_inventory_index: i32,
    pub activate: f64,
    pub reload: f64,
    pub spin_up: f64,
    pub spin_down: f64,
    pub projectile_info: ProjectileInfo,
}

fn f(value: f64) -> f64 {
    value as f32 as f64
}

fn vector(x: f64, y: f64, z: f64) -> Vec3 {
    Vec3 {
        x: f(x) as f32,
        y: f(y) as f32,
        z: f(z) as f32,
    }
}

fn overlay_vector(current: Vec3, values: &[f64]) -> Vec3 {
    vector(
        values.first().copied().unwrap_or(current.x as f64),
        values.get(1).copied().unwrap_or(current.y as f64),
        values.get(2).copied().unwrap_or(current.z as f64),
    )
}

#[derive(Clone, Debug, PartialEq)]
pub struct SourceLocation {
    pub path: String,
    pub line: i32,
    pub column: i32,
}

fn location(path: &str, line: i32, column: i32) -> SourceLocation {
    SourceLocation {
        path: path.to_string(),
        line,
        column,
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct WeaponDiagnostic {
    pub origin: String,
    pub severity: String,
    pub message: String,
    pub site: SourceLocation,
}

fn source_capacity(value: Option<f64>, fallback: i32, label: &str) -> Result<(i32, bool), String> {
    let Some(value) = value else {
        return Ok((fallback, false));
    };
    if !value.is_finite() || value.fract() != 0.0 {
        return Err(format!("{label} must be a finite integer"));
    }
    if value < 0.0 {
        return Ok((fallback, true));
    }
    if value > 0x7fffffff as f64 {
        return Err(format!("{label} must fit a source signed 32-bit integer"));
    }
    Ok((value as i32, false))
}

// ---------------------------------------------------------------------------
// Config cells (free helpers; no interior state)
// ---------------------------------------------------------------------------

fn get_i32(memory: &BotMemory, allocation: BotMemoryAllocation, offset: usize) -> i32 {
    let bytes = memory.bytes(allocation);
    i32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap())
}

fn set_i32_refcell(
    cell: &RefCell<BotMemory<'static>>,
    allocation: BotMemoryAllocation,
    offset: usize,
    value: i32,
) {
    let mut memory = cell.borrow_mut();
    set_i32(&mut memory, allocation, offset, value);
}

fn set_i32(memory: &mut BotMemory, allocation: BotMemoryAllocation, offset: usize, value: i32) {
    memory.bytes_mut(allocation)[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
}

fn set_f64_refcell(
    cell: &RefCell<BotMemory<'static>>,
    allocation: BotMemoryAllocation,
    offset: usize,
    value: f64,
) {
    let mut memory = cell.borrow_mut();
    set_f64(&mut memory, allocation, offset, value);
}

fn set_text_refcell(
    cell: &RefCell<BotMemory<'static>>,
    allocation: BotMemoryAllocation,
    offset: usize,
    value: &str,
) {
    let mut memory = cell.borrow_mut();
    set_text(&mut memory, allocation, offset, value);
}

fn set_vec_refcell(
    cell: &RefCell<BotMemory<'static>>,
    allocation: BotMemoryAllocation,
    offset: usize,
    value: Vec3,
) {
    let mut memory = cell.borrow_mut();
    set_vec(&mut memory, allocation, offset, value);
}

fn get_f64(memory: &BotMemory, allocation: BotMemoryAllocation, offset: usize) -> f64 {
    let bytes = memory.bytes(allocation);
    f64::from(f32::from_le_bytes(
        bytes[offset..offset + 4].try_into().unwrap(),
    ))
}

fn set_f64(memory: &mut BotMemory, allocation: BotMemoryAllocation, offset: usize, value: f64) {
    memory.bytes_mut(allocation)[offset..offset + 4].copy_from_slice(&(value as f32).to_le_bytes());
}

fn get_text(memory: &BotMemory, allocation: BotMemoryAllocation, offset: usize) -> String {
    let bytes = memory.bytes(allocation);
    let mut result = String::new();
    for byte in &bytes[offset..offset + 80] {
        if *byte == 0 {
            break;
        }
        result.push(*byte as char);
    }
    result
}

fn set_text(memory: &mut BotMemory, allocation: BotMemoryAllocation, offset: usize, value: &str) {
    let bytes = memory.bytes_mut(allocation);
    let target = &mut bytes[offset..offset + 80];
    for slot in target.iter_mut() {
        *slot = 0;
    }
    for (index, character) in value.chars().take(79).enumerate() {
        let code = character as u32;
        if code == 0 {
            break;
        }
        if code > 255 {
            panic!("weapon configuration strings require source bytes");
        }
        target[index] = code as u8;
    }
}

fn get_vec(memory: &BotMemory, allocation: BotMemoryAllocation, offset: usize) -> Vec3 {
    vector(
        get_f64(memory, allocation, offset),
        get_f64(memory, allocation, offset + 4),
        get_f64(memory, allocation, offset + 8),
    )
}

fn set_vec(memory: &mut BotMemory, allocation: BotMemoryAllocation, offset: usize, value: Vec3) {
    set_f64(memory, allocation, offset, value.x as f64);
    set_f64(memory, allocation, offset + 4, value.y as f64);
    set_f64(memory, allocation, offset + 8, value.z as f64);
}

fn projectile_at(
    memory: &BotMemory,
    allocation: BotMemoryAllocation,
    offset: usize,
) -> ProjectileInfo {
    ProjectileInfo {
        name: get_text(memory, allocation, offset),
        model: get_text(memory, allocation, offset + 80),
        flags: get_i32(memory, allocation, offset + 160),
        gravity: get_f64(memory, allocation, offset + 164),
        damage: get_i32(memory, allocation, offset + 168),
        radius: get_f64(memory, allocation, offset + 172),
        visible_damage: get_i32(memory, allocation, offset + 176),
        damage_type: get_i32(memory, allocation, offset + 180),
        health_increase: get_i32(memory, allocation, offset + 184),
        push: get_f64(memory, allocation, offset + 188),
        detonation: get_f64(memory, allocation, offset + 192),
        bounce: get_f64(memory, allocation, offset + 196),
        bounce_friction: get_f64(memory, allocation, offset + 200),
        bounce_stop: get_f64(memory, allocation, offset + 204),
    }
}

fn weapon_at(
    memory: &BotMemory,
    allocation: BotMemoryAllocation,
    offset: usize,
    _projectile_offset: usize,
) -> WeaponInfo {
    let projectile_info = projectile_at(memory, allocation, offset + 344);
    WeaponInfo {
        valid: get_i32(memory, allocation, offset) != 0,
        number: get_i32(memory, allocation, offset + 4),
        name: get_text(memory, allocation, offset + 8),
        model: get_text(memory, allocation, offset + 88),
        level: get_i32(memory, allocation, offset + 168),
        weapon_inventory_index: get_i32(memory, allocation, offset + 172),
        flags: get_i32(memory, allocation, offset + 176),
        projectile: get_text(memory, allocation, offset + 180),
        projectile_count: get_i32(memory, allocation, offset + 260),
        horizontal_spread: get_f64(memory, allocation, offset + 264),
        vertical_spread: get_f64(memory, allocation, offset + 268),
        speed: get_f64(memory, allocation, offset + 272),
        acceleration: get_f64(memory, allocation, offset + 276),
        recoil: get_vec(memory, allocation, offset + 280),
        offset: get_vec(memory, allocation, offset + 292),
        angle_offset: get_vec(memory, allocation, offset + 304),
        extra_z_velocity: get_f64(memory, allocation, offset + 316),
        ammo_amount: get_i32(memory, allocation, offset + 320),
        ammo_inventory_index: get_i32(memory, allocation, offset + 324),
        activate: get_f64(memory, allocation, offset + 328),
        reload: get_f64(memory, allocation, offset + 332),
        spin_up: get_f64(memory, allocation, offset + 336),
        spin_down: get_f64(memory, allocation, offset + 340),
        projectile_info,
    }
}

// ---------------------------------------------------------------------------
// Dump definitions
// ---------------------------------------------------------------------------

fn dump_field(
    name: &str,
    offset: usize,
    field_type: i32,
    maxarray: usize,
) -> StructureFieldDefinition {
    StructureFieldDefinition {
        name: name.to_string(),
        offset,
        field_type,
        maxarray,
        floatmin: 0.0,
        floatmax: 0.0,
        substruct: None,
    }
}

fn projectile_definition() -> StructureDefinition {
    StructureDefinition {
        size: 208,
        fields: vec![
            dump_field("name", 0, field_type::STRING, 0),
            dump_field("model", 80, field_type::STRING, 0),
            dump_field("flags", 160, field_type::INT, 0),
            dump_field("gravity", 164, field_type::FLOAT, 0),
            dump_field("damage", 168, field_type::INT, 0),
            dump_field("radius", 172, field_type::FLOAT, 0),
            dump_field("visdamage", 176, field_type::INT, 0),
            dump_field("damagetype", 180, field_type::INT, 0),
            dump_field("healthinc", 184, field_type::INT, 0),
            dump_field("push", 188, field_type::FLOAT, 0),
            dump_field("detonation", 192, field_type::FLOAT, 0),
            dump_field("bounce", 196, field_type::FLOAT, 0),
            dump_field("bouncefric", 200, field_type::FLOAT, 0),
            dump_field("bouncestop", 204, field_type::FLOAT, 0),
        ],
    }
}

fn weapon_definition() -> StructureDefinition {
    StructureDefinition {
        size: 552,
        fields: vec![
            dump_field("number", 4, field_type::INT, 0),
            dump_field("name", 8, field_type::STRING, 0),
            dump_field("level", 168, field_type::INT, 0),
            dump_field("model", 88, field_type::STRING, 0),
            dump_field("weaponindex", 172, field_type::INT, 0),
            dump_field("flags", 176, field_type::INT, 0),
            dump_field("projectile", 180, field_type::STRING, 0),
            dump_field("numprojectiles", 260, field_type::INT, 0),
            dump_field("hspread", 264, field_type::FLOAT, 0),
            dump_field("vspread", 268, field_type::FLOAT, 0),
            dump_field("speed", 272, field_type::FLOAT, 0),
            dump_field("acceleration", 276, field_type::FLOAT, 0),
            dump_field("recoil", 280, field_type::FLOAT | field_type::ARRAY, 3),
            dump_field("offset", 292, field_type::FLOAT | field_type::ARRAY, 3),
            dump_field("angleoffset", 304, field_type::FLOAT | field_type::ARRAY, 3),
            dump_field("extrazvelocity", 316, field_type::FLOAT, 0),
            dump_field("ammoamount", 320, field_type::INT, 0),
            dump_field("ammoindex", 324, field_type::INT, 0),
            dump_field("activate", 328, field_type::FLOAT, 0),
            dump_field("reload", 332, field_type::FLOAT, 0),
            dump_field("spinup", 336, field_type::FLOAT, 0),
            dump_field("spindown", 340, field_type::FLOAT, 0),
        ],
    }
}

// ---------------------------------------------------------------------------
// Bound configuration
// ---------------------------------------------------------------------------

pub struct WeaponConfig {
    pub path: String,
    allocation: BotMemoryAllocation,
    memory: Rc<RefCell<BotMemory<'static>>>,
    reported: Vec<ScriptDiagnostic>,
    disposed: bool,
}

impl WeaponConfig {
    fn new(
        path: String,
        allocation: BotMemoryAllocation,
        memory: Rc<RefCell<BotMemory<'static>>>,
        reported: Vec<ScriptDiagnostic>,
    ) -> WeaponConfig {
        WeaponConfig {
            path,
            allocation,
            memory,
            reported,
            disposed: false,
        }
    }

    pub fn diagnostics(&self) -> Vec<ScriptDiagnostic> {
        self.reported.clone()
    }

    fn require_open(&self) {
        if self.disposed {
            panic!("weapon config {} has been freed", self.path);
        }
    }

    fn header_int(&self, offset: usize) -> i32 {
        self.require_open();
        let memory = self.memory.borrow();
        get_i32(&memory, self.allocation, offset)
    }

    pub fn weapon_capacity(&self) -> i32 {
        self.header_int(0)
    }

    pub fn projectile_count(&self) -> i32 {
        self.header_int(4)
    }

    fn weapon_offset(&self, index: usize) -> usize {
        self.require_open();
        let capacity = self.weapon_capacity() as usize;
        let start = WEAPON_CONFIG_BYTES + index * WEAPON_INFO_BYTES;
        let length = self.memory.borrow().bytes(self.allocation).len();
        if index >= capacity || start + WEAPON_INFO_BYTES > length {
            panic!("weapon info copy exceeds the source configuration allocation");
        }
        start
    }

    fn projectile_offset(&self, index: usize) -> usize {
        self.require_open();
        let capacity = self.weapon_capacity() as usize;
        let start =
            WEAPON_CONFIG_BYTES + capacity * WEAPON_INFO_BYTES + index * PROJECTILE_INFO_BYTES;
        let length = self.memory.borrow().bytes(self.allocation).len();
        if index >= self.projectile_count() as usize || start + PROJECTILE_INFO_BYTES > length {
            panic!("projectile dump exceeds the source configuration allocation");
        }
        start
    }

    pub fn defined_weapon_count(&self) -> usize {
        self.require_open();
        let memory = self.memory.borrow();
        let capacity = self.weapon_capacity() as usize;
        let mut count = 0;
        for index in 0..capacity {
            let offset = WEAPON_CONFIG_BYTES + index * WEAPON_INFO_BYTES;
            if get_i32(&memory, self.allocation, offset) != 0 {
                count += 1;
            }
        }
        count
    }

    pub fn weapon_info(&self, index: usize) -> WeaponInfo {
        let offset = self.weapon_offset(index);
        let memory = self.memory.borrow();
        weapon_at(&memory, self.allocation, offset, 0)
    }

    pub fn weapon_valid(&self, index: usize) -> bool {
        self.weapon_info(index).valid
    }

    pub fn weapon_bytes(&self, index: usize) -> Vec<u8> {
        let offset = self.weapon_offset(index);
        self.memory.borrow().bytes(self.allocation)[offset..offset + WEAPON_INFO_BYTES].to_vec()
    }

    pub fn projectile_bytes(&self, index: usize) -> Vec<u8> {
        let offset = self.projectile_offset(index);
        self.memory.borrow().bytes(self.allocation)[offset..offset + PROJECTILE_INFO_BYTES].to_vec()
    }

    pub fn projectile_info(&self, index: usize) -> ProjectileInfo {
        let offset = self.projectile_offset(index);
        let memory = self.memory.borrow();
        projectile_at(&memory, self.allocation, offset)
    }

    pub fn free(&mut self) {
        if self.disposed {
            return;
        }
        self.disposed = true;
        self.memory
            .borrow_mut()
            .free(Some(self.allocation))
            .expect("weapon config allocation");
    }
}

/// Saved-generation binding: header sanity + live views over an
/// allocation the restore arm already owns.
pub fn bind_weapon_config(
    path: String,
    allocation: BotMemoryAllocation,
    memory: Rc<RefCell<BotMemory<'static>>>,
    diagnostics: Vec<ScriptDiagnostic>,
) -> WeaponConfig {
    let (capacity, count) = {
        let memory = memory.borrow();
        let capacity = get_i32(&memory, allocation, 0);
        let count = get_i32(&memory, allocation, 4);
        (capacity, count)
    };
    if capacity < 0
        || count < 0
        || WEAPON_CONFIG_BYTES
            + capacity as usize * WEAPON_INFO_BYTES
            + count as usize * PROJECTILE_INFO_BYTES
            > memory.borrow().bytes(allocation).len()
    {
        panic!("Saved weapon configuration header exceeds allocation");
    }
    WeaponConfig::new(path, allocation, memory, diagnostics)
}

// ---------------------------------------------------------------------------
// Token source for the parser
// ---------------------------------------------------------------------------

pub struct ConfigTokens<'a, R: IncludeResolver> {
    source: &'a mut ScriptSourceReader<'static, R>,
    unread: Option<ScriptTokenRecord>,
}

impl<'a, R: IncludeResolver> ConfigTokens<'a, R> {
    pub fn new(source: &'a mut ScriptSourceReader<'static, R>) -> ConfigTokens<'a, R> {
        ConfigTokens {
            source,
            unread: None,
        }
    }

    pub fn diagnostics(&self) -> Vec<ScriptDiagnostic> {
        self.source.diagnostics().to_vec()
    }

    pub fn next_token(&mut self) -> Option<ScriptToken> {
        if let Some(record) = self.unread.take() {
            return Some(record.token);
        }
        match self.source.next() {
            Ok(Some(record)) => Some(record.token),
            Ok(None) => None,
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

impl<'a, R: IncludeResolver> StructureTokenSource for ConfigTokens<'a, R> {
    fn next(&mut self) -> Option<ScriptTokenRecord> {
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

    fn unread(&mut self, record: &ScriptTokenRecord) {
        self.unread = Some(record.clone());
    }
}

// ---------------------------------------------------------------------------
// Config parser
// ---------------------------------------------------------------------------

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

pub struct ConfigParser<'a, R: IncludeResolver> {
    tokens: ConfigTokens<'a, R>,
    path: String,
    weapon_capacity: i32,
    projectile_capacity: i32,
    memory: &'a RefCell<BotMemory<'static>>,
    allocation: BotMemoryAllocation,
    reported: Vec<ScriptDiagnostic>,
    print_fail: bool,
}

impl<'a, R: IncludeResolver> ConfigParser<'a, R> {
    pub fn new(
        tokens: ConfigTokens<'a, R>,
        path: String,
        weapon_capacity: i32,
        projectile_capacity: i32,
        memory: &'a RefCell<BotMemory<'static>>,
        allocation: BotMemoryAllocation,
    ) -> ConfigParser<'a, R> {
        ConfigParser {
            tokens,
            path,
            weapon_capacity,
            projectile_capacity,
            memory,
            allocation,
            reported: Vec::new(),
            print_fail: false,
        }
    }

    /// Parser-level failures carry print diagnostics in the source
    /// (WeaponPrintDiagnostic); structure-reader failures are source.
    pub fn print_fail(&self) -> bool {
        self.print_fail
    }

    pub fn reported(&self) -> Vec<ScriptDiagnostic> {
        self.reported.clone()
    }

    fn parse(&mut self, complete_source: &mut dyn FnMut()) -> Result<(), ScriptLanguageError> {
        let available = {
            let bytes_len = self.memory.borrow().bytes(self.allocation).len();
            (bytes_len - WEAPON_CONFIG_BYTES + WEAPON_INFO_BYTES - 4) / WEAPON_INFO_BYTES
        };
        let available_weapons = (self.weapon_capacity as usize).min(available);
        let slot_total = available_weapons;
        let mut projectiles: Vec<usize> = Vec::new();
        let mut defined: Vec<Option<usize>> = vec![None; available_weapons];
        while let Some(definition) = self.tokens.next_token() {
            let text = token_text(&definition);
            if text == "weaponinfo" {
                let weapon = self.read_weapon()?;
                if weapon.number < 0 || weapon.number >= self.weapon_capacity {
                    return Err(self.fail(
                        &format!(
                            "weapon info number {} out of range in {}",
                            weapon.number, self.path
                        ),
                        None,
                    ));
                }
                let offset = WEAPON_CONFIG_BYTES + weapon.number as usize * WEAPON_INFO_BYTES;
                self.zero(offset, WEAPON_INFO_BYTES);
                set_text_refcell(self.memory, self.allocation, offset + 8, &weapon.name);
                set_text_refcell(self.memory, self.allocation, offset + 88, &weapon.model);
                set_text_refcell(
                    self.memory,
                    self.allocation,
                    offset + 180,
                    &weapon.projectile,
                );
                set_i32_refcell(self.memory, self.allocation, offset, 1);
                set_i32_refcell(self.memory, self.allocation, offset + 4, weapon.number);
                set_i32_refcell(self.memory, self.allocation, offset + 168, weapon.level);
                set_i32_refcell(
                    self.memory,
                    self.allocation,
                    offset + 172,
                    weapon.weapon_inventory_index,
                );
                set_i32_refcell(self.memory, self.allocation, offset + 176, weapon.flags);
                set_i32_refcell(
                    self.memory,
                    self.allocation,
                    offset + 260,
                    weapon.projectile_count,
                );
                set_f64_refcell(
                    self.memory,
                    self.allocation,
                    offset + 264,
                    weapon.horizontal_spread,
                );
                set_f64_refcell(
                    self.memory,
                    self.allocation,
                    offset + 268,
                    weapon.vertical_spread,
                );
                set_f64_refcell(self.memory, self.allocation, offset + 272, weapon.speed);
                set_f64_refcell(
                    self.memory,
                    self.allocation,
                    offset + 276,
                    weapon.acceleration,
                );
                set_vec_refcell(self.memory, self.allocation, offset + 280, weapon.recoil);
                set_vec_refcell(self.memory, self.allocation, offset + 292, weapon.offset);
                set_vec_refcell(
                    self.memory,
                    self.allocation,
                    offset + 304,
                    weapon.angle_offset,
                );
                set_f64_refcell(
                    self.memory,
                    self.allocation,
                    offset + 316,
                    weapon.extra_z_velocity,
                );
                set_i32_refcell(
                    self.memory,
                    self.allocation,
                    offset + 320,
                    weapon.ammo_amount,
                );
                set_i32_refcell(
                    self.memory,
                    self.allocation,
                    offset + 324,
                    weapon.ammo_inventory_index,
                );
                set_f64_refcell(self.memory, self.allocation, offset + 328, weapon.activate);
                set_f64_refcell(self.memory, self.allocation, offset + 332, weapon.reload);
                set_f64_refcell(self.memory, self.allocation, offset + 336, weapon.spin_up);
                set_f64_refcell(self.memory, self.allocation, offset + 340, weapon.spin_down);
                let _ = slot_total;
                defined[weapon.number as usize] = Some(offset);
            } else if text == "projectileinfo" {
                let count = get_i32(&self.memory.borrow(), self.allocation, 4);
                if count >= self.projectile_capacity {
                    return Err(self.fail(
                        &format!(
                            "more than {} projectiles defined in {}",
                            self.projectile_capacity, self.path
                        ),
                        None,
                    ));
                }
                let offset = (WEAPON_CONFIG_BYTES
                    + self.weapon_capacity as usize * WEAPON_INFO_BYTES)
                    + count as usize * PROJECTILE_INFO_BYTES;
                projectiles.push(offset);
                self.read_projectile(offset)?;
                set_i32_refcell(self.memory, self.allocation, 4, count + 1);
            } else {
                return Err(self.fail(&format!("unknown definition {text} in {}", self.path), None));
            }
        }
        complete_source();
        let mut defined_count = 0;
        for (index, weapon_offset) in defined.iter().enumerate() {
            let Some(offset) = weapon_offset else {
                continue;
            };
            defined_count += 1;
            let name = get_text(&self.memory.borrow(), self.allocation, offset + 8);
            if name.is_empty() {
                let location = location(&self.path, 1, 1);
                return Err(self.fail(
                    &format!("weapon {index} has no name in {}", self.path),
                    Some(location),
                ));
            }
            let projectile = get_text(&self.memory.borrow(), self.allocation, offset + 180);
            if projectile.is_empty() {
                let location = location(&self.path, 1, 1);
                return Err(self.fail(
                    &format!("weapon {name} has no projectile in {}", self.path),
                    Some(location),
                ));
            }
            let found = projectiles.iter().position(|projectile_offset| {
                get_text(&self.memory.borrow(), self.allocation, *projectile_offset) == projectile
            });
            let Some(projectile_index) = found else {
                let location = location(&self.path, 1, 1);
                return Err(self.fail(
                    &format!("weapon {name} uses undefined projectile in {}", self.path),
                    Some(location),
                ));
            };
            let space = (WEAPON_CONFIG_BYTES + self.weapon_capacity as usize * WEAPON_INFO_BYTES)
                + projectile_index * PROJECTILE_INFO_BYTES;
            let source_bytes = self.memory.borrow().bytes(self.allocation).to_vec();
            let mut memory = self.memory.borrow_mut();
            let bytes = memory.bytes_mut(self.allocation);
            bytes[WEAPON_CONFIG_BYTES + index * WEAPON_INFO_BYTES + 344
                ..WEAPON_CONFIG_BYTES + index * WEAPON_INFO_BYTES + 344 + PROJECTILE_INFO_BYTES]
                .copy_from_slice(&source_bytes[space..space + PROJECTILE_INFO_BYTES]);
        }
        if available_weapons < self.weapon_capacity as usize {
            panic!("weapon validation exceeds the source configuration allocation");
        }
        let _ = defined_count;
        Ok(())
    }

    fn zero(&mut self, offset: usize, length: usize) {
        let mut memory = self.memory.borrow_mut();
        let bytes = memory.bytes_mut(self.allocation);
        for slot in &mut bytes[offset..offset + length] {
            *slot = 0;
        }
    }

    fn read_projectile(&mut self, offset: usize) -> Result<(), ScriptLanguageError> {
        self.zero(offset, PROJECTILE_INFO_BYTES);
        let mut reader = StructureReader::new(
            &mut self.tokens as &mut dyn StructureTokenSource,
            self.path.clone(),
            &self.reported,
        );
        reader.begin();
        let outcome = read_projectile_fields(&mut reader, self.memory, self.allocation, offset);
        self.reported.extend(reader.diagnostics());
        outcome
    }

    fn read_weapon(&mut self) -> Result<WeaponInfo, ScriptLanguageError> {
        let _weapon = WeaponInfo::default();
        let mut reader = StructureReader::new(
            &mut self.tokens as &mut dyn StructureTokenSource,
            self.path.clone(),
            &self.reported,
        );
        reader.begin();
        let outcome = read_weapon_fields(&mut reader, self.memory, self.allocation);
        self.reported.extend(reader.diagnostics());
        outcome
    }
}

fn fail_unknown_field(field: &StructureField) -> ScriptLanguageError {
    let diagnostic = ScriptDiagnostic {
        severity: "error".to_string(),
        message: format!("unknown structure field {}", field.name),
        path: field.location.path.clone(),
        line: field.location.line,
        column: field.location.column,
    };
    ScriptLanguageError {
        diagnostic: diagnostic.clone(),
        diagnostics: vec![diagnostic],
    }
}

fn read_projectile_fields(
    reader: &mut StructureReader<'_>,
    memory: &RefCell<BotMemory<'static>>,
    allocation: BotMemoryAllocation,
    offset: usize,
) -> Result<(), ScriptLanguageError> {
    loop {
        let Some(field) = reader.next_field() else {
            return Ok(());
        };
        match field.name.as_str() {
            "name" => {
                let value = reader.read_string(79);
                set_text_refcell(memory, allocation, offset, &value);
            }
            "model" => {
                let value = reader.read_string(79);
                set_text_refcell(memory, allocation, offset + 88, &value);
            }
            "flags" => {
                let value = reader.read_int();
                set_i32_refcell(memory, allocation, offset + 160, value);
            }
            "gravity" => {
                let value = reader.read_float();
                set_f64_refcell(memory, allocation, offset + 164, value);
            }
            "damage" => {
                let value = reader.read_int();
                set_i32_refcell(memory, allocation, offset + 168, value);
            }
            "radius" => {
                let value = reader.read_float();
                set_f64_refcell(memory, allocation, offset + 172, value);
            }
            "visdamage" => {
                let value = reader.read_int();
                set_i32_refcell(memory, allocation, offset + 176, value);
            }
            "damagetype" => {
                let value = reader.read_int();
                set_i32_refcell(memory, allocation, offset + 180, value);
            }
            "healthinc" => {
                let value = reader.read_int();
                set_i32_refcell(memory, allocation, offset + 184, value);
            }
            "push" => {
                let value = reader.read_float();
                set_f64_refcell(memory, allocation, offset + 188, value);
            }
            "detonation" => {
                let value = reader.read_float();
                set_f64_refcell(memory, allocation, offset + 192, value);
            }
            "bounce" => {
                let value = reader.read_float();
                set_f64_refcell(memory, allocation, offset + 196, value);
            }
            "bouncefric" => {
                let value = reader.read_float();
                set_f64_refcell(memory, allocation, offset + 200, value);
            }
            "bouncestop" => {
                let value = reader.read_float();
                set_f64_refcell(memory, allocation, offset + 204, value);
            }
            _ => return Err(fail_unknown_field(&field)),
        }
    }
}

fn read_weapon_fields(
    reader: &mut StructureReader<'_>,
    memory: &RefCell<BotMemory<'static>>,
    allocation: BotMemoryAllocation,
) -> Result<WeaponInfo, ScriptLanguageError> {
    let _ = (memory, allocation);
    let mut weapon = WeaponInfo::default();
    loop {
        let Some(field) = reader.next_field() else {
            return Ok(weapon);
        };
        match field.name.as_str() {
            "number" => weapon.number = reader.read_int(),
            "name" => weapon.name = reader.read_string(79),
            "level" => weapon.level = reader.read_int(),
            "model" => weapon.model = reader.read_string(79),
            "weaponindex" => weapon.weapon_inventory_index = reader.read_int(),
            "flags" => weapon.flags = reader.read_int(),
            "projectile" => weapon.projectile = reader.read_string(79),
            "numprojectiles" => weapon.projectile_count = reader.read_int(),
            "hspread" => weapon.horizontal_spread = reader.read_float(),
            "vspread" => weapon.vertical_spread = reader.read_float(),
            "speed" => weapon.speed = reader.read_float(),
            "acceleration" => weapon.acceleration = reader.read_float(),
            "recoil" => weapon.recoil = overlay_vector(weapon.recoil, &reader.read_float_array(3)),
            "offset" => weapon.offset = overlay_vector(weapon.offset, &reader.read_float_array(3)),
            "angleoffset" => {
                weapon.angle_offset =
                    overlay_vector(weapon.angle_offset, &reader.read_float_array(3))
            }
            "extrazvelocity" => weapon.extra_z_velocity = reader.read_float(),
            "ammoamount" => weapon.ammo_amount = reader.read_int(),
            "ammoindex" => weapon.ammo_inventory_index = reader.read_int(),
            "activate" => weapon.activate = reader.read_float(),
            "reload" => weapon.reload = reader.read_float(),
            "spinup" => weapon.spin_up = reader.read_float(),
            "spindown" => weapon.spin_down = reader.read_float(),
            _ => return Err(fail_unknown_field(&field)),
        }
    }
}

impl<'a, R: IncludeResolver> ConfigParser<'a, R> {
    fn fail(
        &mut self,
        message: &str,
        failure_location: Option<SourceLocation>,
    ) -> ScriptLanguageError {
        self.print_fail = true;
        let site = failure_location.unwrap_or_else(|| location(&self.path, 1, 1));
        let diagnostic = ScriptDiagnostic {
            severity: "error".to_string(),
            message: message.to_string(),
            path: site.path.clone(),
            line: site.line,
            column: site.column,
        };
        ScriptLanguageError {
            diagnostic,
            diagnostics: self.tokens.diagnostics(),
        }
    }
}

// ---------------------------------------------------------------------------
// WeaponAi host + options
// ---------------------------------------------------------------------------

pub trait WeaponDebugLog {
    fn dump(&self, text: &str);
}

/// `number | (() => number)`: a plain value is capacity-checked at
/// construction and a getter is read on every `setup` (TS)
#[derive(Clone)]
pub enum WeaponCapacityOption<'a> {
    Value(f64),
    Getter(&'a dyn Fn() -> f64),
    SharedGetter(Rc<dyn Fn() -> f64 + 'a>),
}

pub struct WeaponAiOptions<'a> {
    pub memory: Option<BotMemory<'static>>,
    pub debug_log: Option<SharedOrBorrowed<'a, dyn WeaponDebugLog + 'a>>,
    pub max_weapon_info: Option<WeaponCapacityOption<'a>>,
    pub max_projectile_info: Option<WeaponCapacityOption<'a>>,
    pub preprocessor: PreprocessorOptions<'a>,
    pub report: Option<SharedOrBorrowed<'a, dyn Fn(&WeaponDiagnostic) + 'a>>,
}

impl<'a> WeaponAiOptions<'a> {
    pub fn new() -> WeaponAiOptions<'a> {
        WeaponAiOptions {
            memory: None,
            debug_log: None,
            max_weapon_info: None,
            max_projectile_info: None,
            preprocessor: PreprocessorOptions::new(),
            report: None,
        }
    }
}

enum WeaponPointerRecord {
    Config {
        config: weights_store::ConfigHandle,
        references: usize,
    },
    Indexes {
        allocation: BotMemoryAllocation,
    },
}

mod weights_store {
    pub use crate::behavior::library::weights::ConfigHandle;
    pub use crate::behavior::library::weights::WeightConfigStore;
}

// Release32 pointer words identify typed records owned by this WeaponAi.
// They preserve borrowed configuration identity, not native addresses.
struct WeaponPointers {
    records: HashMap<u32, WeaponPointerRecord>,
    configs: HashMap<usize, u32>,
    next: u32,
}

impl WeaponPointers {
    fn new() -> WeaponPointers {
        WeaponPointers {
            records: HashMap::new(),
            configs: HashMap::new(),
            next: 1,
        }
    }

    fn config_pointer(
        &mut self,
        weights: &weights_store::WeightConfigStore,
        config: &weights_store::ConfigHandle,
    ) -> u32 {
        let key = weights.reference(config);
        if let Some(pointer) = self.configs.get(&key).copied() {
            match self.records.get_mut(&pointer) {
                Some(WeaponPointerRecord::Config { references, .. }) => *references += 1,
                _ => {
                    self.records.insert(
                        pointer,
                        WeaponPointerRecord::Config {
                            config: config.clone(),
                            references: 1,
                        },
                    );
                }
            }
            return pointer;
        }
        let pointer = self.add(WeaponPointerRecord::Config {
            config: config.clone(),
            references: 1,
        });
        self.configs.insert(key, pointer);
        pointer
    }

    fn add(&mut self, record: WeaponPointerRecord) -> u32 {
        if self.next == 0 {
            panic!("weapon pointer IDs exhausted");
        }
        let pointer = self.next;
        self.next = self.next.wrapping_add(1);
        self.records.insert(pointer, record);
        pointer
    }

    fn resolve(&self, pointer: u32) -> Option<&WeaponPointerRecord> {
        if pointer == 0 {
            return None;
        }
        match self.records.get(&pointer) {
            Some(record) => Some(record),
            None => panic!("invalid weapon pointer {pointer}"),
        }
    }

    fn forget_indexes(&mut self, pointer: u32) {
        self.records.remove(&pointer);
    }

    fn release_config(&mut self, pointer: u32) {
        let Some(record) = self.resolve(pointer) else {
            return;
        };
        if !matches!(record, WeaponPointerRecord::Config { .. }) {
            panic!("weapon configuration pointer has wrong type");
        }
        let remove = match self.records.get_mut(&pointer) {
            Some(WeaponPointerRecord::Config { references, .. }) => {
                *references = references.saturating_sub(1);
                *references == 0
            }
            _ => true,
        };
        if remove {
            self.records.remove(&pointer);
        }
    }
}

struct WeaponState {
    allocation: BotMemoryAllocation,
    revision: i64,
}

impl WeaponState {
    fn new(allocation: BotMemoryAllocation) -> WeaponState {
        WeaponState {
            allocation,
            revision: 0,
        }
    }

    fn config_word(memory: &BotMemory, allocation: BotMemoryAllocation) -> u32 {
        let bytes = memory.bytes(allocation);
        u32::from_le_bytes(bytes[0..4].try_into().unwrap())
    }

    fn index_word(memory: &BotMemory, allocation: BotMemoryAllocation) -> u32 {
        let bytes = memory.bytes(allocation);
        u32::from_le_bytes(bytes[4..8].try_into().unwrap())
    }

    fn set_config_word(memory: &mut BotMemory, allocation: BotMemoryAllocation, value: u32) {
        memory.bytes_mut(allocation)[0..4].copy_from_slice(&value.to_le_bytes());
    }

    fn set_index_word(memory: &mut BotMemory, allocation: BotMemoryAllocation, value: u32) {
        memory.bytes_mut(allocation)[4..8].copy_from_slice(&value.to_le_bytes());
    }
}

// ---------------------------------------------------------------------------
// WeaponAi
// ---------------------------------------------------------------------------

pub struct WeaponAi<'a> {
    sources: Rc<RefCell<BotScriptSources>>,
    weights: Rc<RefCell<weights_store::WeightConfigStore>>,
    memory: Rc<RefCell<BotMemory<'static>>>,
    max_weapon_info: Option<WeaponCapacityOption<'a>>,
    max_projectile_info: Option<WeaponCapacityOption<'a>>,
    preprocessor: PreprocessorOptions<'a>,
    report: Option<SharedOrBorrowed<'a, dyn Fn(&WeaponDiagnostic) + 'a>>,
    debug_log: Option<SharedOrBorrowed<'a, dyn WeaponDebugLog + 'a>>,
    states: Vec<Option<WeaponState>>,
    pointers: WeaponPointers,
    reported: Vec<WeaponDiagnostic>,
    current_config: Option<WeaponConfig>,
    generation: i64,
    setup_revision: i64,
}

impl<'a> WeaponAi<'a> {
    pub fn new(
        sources: Rc<RefCell<BotScriptSources>>,
        weights: Rc<RefCell<weights_store::WeightConfigStore>>,
        options: WeaponAiOptions<'a>,
    ) -> WeaponAi<'a> {
        let mut ai = WeaponAi {
            sources,
            weights,
            memory: Rc::new(RefCell::new(options.memory.unwrap_or_else(|| {
                BotMemory::new(BotMemoryOptions {
                    host: None,
                    debug: None,
                })
            }))),
            max_weapon_info: options.max_weapon_info,
            max_projectile_info: options.max_projectile_info,
            preprocessor: options.preprocessor,
            report: options.report,
            debug_log: options.debug_log,
            states: (0..=MAX_WEAPON_STATES).map(|_| None).collect(),
            pointers: WeaponPointers::new(),
            reported: Vec::new(),
            current_config: None,
            generation: 0,
            setup_revision: 0,
        };
        // Plain values are capacity-checked at construction and
        // the validated value is kept (TS); getters stay live.
        if let Some(WeaponCapacityOption::Value(value)) = ai.max_weapon_info {
            match ai.capacity(value, DEFAULT_WEAPON_CAPACITY, "maxWeaponInfo") {
                Ok((capacity, corrected)) => {
                    if corrected {
                        let text = format!("max_weaponinfo = {value}");
                        ai.emit("error", &text, "<weapon-ai>");
                    }
                    ai.max_weapon_info = Some(WeaponCapacityOption::Value(capacity as f64));
                }
                Err(message) => panic!("{message}"),
            }
        }
        if let Some(WeaponCapacityOption::Value(value)) = ai.max_projectile_info {
            match ai.capacity(value, DEFAULT_PROJECTILE_CAPACITY, "maxProjectileInfo") {
                Ok((capacity, corrected)) => {
                    if corrected {
                        let text = format!("max_projectileinfo = {value}");
                        ai.emit("error", &text, "<weapon-ai>");
                    }
                    ai.max_projectile_info = Some(WeaponCapacityOption::Value(capacity as f64));
                }
                Err(message) => panic!("{message}"),
            }
        }
        ai
    }

    fn capacity(&self, value: f64, fallback: i32, label: &str) -> Result<(i32, bool), String> {
        source_capacity(Some(value), fallback, label)
    }

    /// Capacity in effect at `setup` time: stored values are used
    /// as-is, getters are read fresh and re-checked (TS).
    fn capacity_value(
        &mut self,
        option: &Option<WeaponCapacityOption<'a>>,
        fallback: i32,
        label: &str,
        key: &str,
    ) -> f64 {
        let value = match option {
            Some(WeaponCapacityOption::Value(checked)) => *checked,
            Some(WeaponCapacityOption::Getter(get)) => get(),
            Some(WeaponCapacityOption::SharedGetter(get)) => get(),
            None => fallback as f64,
        };
        match source_capacity(Some(value), fallback, label) {
            Ok((capacity, corrected)) => {
                if corrected {
                    let text = format!("{key} = {value}");
                    self.emit("error", &text, "<weapon-ai>");
                }
                capacity as f64
            }
            Err(message) => panic!("{message}"),
        }
    }

    pub fn diagnostics(&self) -> Vec<WeaponDiagnostic> {
        self.reported.clone()
    }

    pub fn config_path(&self) -> Option<String> {
        self.current_config
            .as_ref()
            .map(|config| config.path.clone())
    }

    pub fn config(&self) -> Option<&WeaponConfig> {
        self.current_config.as_ref()
    }

    fn emit(&mut self, severity: &str, message: &str, path: &str) {
        let diagnostic = WeaponDiagnostic {
            origin: "print".to_string(),
            severity: severity.to_string(),
            message: message.to_string(),
            site: location(path, 1, 1),
        };
        self.reported.push(diagnostic.clone());
        if let Some(report) = self.report.as_ref() {
            report(&diagnostic);
        }
    }

    fn validate_config_path(path: &str) {
        if path.is_empty() {
            panic!("weapon config path cannot be empty");
        }
        if path.len() > MAX_CONFIG_PATH_BYTES {
            panic!("weapon config path cannot exceed {MAX_CONFIG_PATH_BYTES} source bytes");
        }
        for character in path.chars() {
            if character as u32 > 255 {
                panic!("weapon config path requires source byte-valued characters");
            }
        }
    }

    pub fn setup(&mut self, path: &str) -> WeaponLoadResult {
        Self::validate_config_path(path);
        self.setup_revision += 1;
        let weapon_capacity = self.capacity_value(
            &self.max_weapon_info.clone(),
            DEFAULT_WEAPON_CAPACITY,
            "maxWeaponInfo",
            "max_weaponinfo",
        );
        let projectile_capacity = self.capacity_value(
            &self.max_projectile_info.clone(),
            DEFAULT_PROJECTILE_CAPACITY,
            "maxProjectileInfo",
            "max_projectileinfo",
        );
        let weapons = weapon_capacity as i32;
        let projectiles = projectile_capacity as i32;
        let options = self.preprocessor.clone_options();
        let memory = Rc::clone(&self.memory);
        let report_callback = self.report.as_deref();
        let mut reported = std::mem::take(&mut self.reported);
        let mut report = |diagnostics: &[ScriptDiagnostic], origin: &str| -> bool {
            append_script_diagnostics(&mut reported, report_callback, diagnostics, origin)
        };
        let result = load_config(
            &mut self.sources.borrow_mut(),
            path,
            weapons,
            projectiles,
            options,
            &memory,
            &mut report,
        );
        self.reported = reported;
        match result {
            Ok(config) => {
                let message = format!("loaded {}", config.path);
                let config_path = config.path.clone();
                self.emit("message", &message, &config_path);
                self.dump_config(&config);
                self.current_config = Some(config);
                WeaponLoadResult::NoError
            }
            Err(failure) => {
                match failure {
                    ConfigFailure::Message(message) => self.emit("error", &message, path),
                    ConfigFailure::Language(_) => {}
                }
                self.current_config = None;
                self.emit("fatal", "couldn't load the weapon config", path);
                WeaponLoadResult::CannotLoadWeaponConfig
            }
        }
    }

    fn dump_config(&self, config: &WeaponConfig) {
        let Some(debug) = self.debug_log.as_ref() else {
            return;
        };
        let mut emit = |text: &str| -> i32 {
            debug.dump(text);
            text.len() as i32
        };
        for index in 0..config.projectile_count() as usize {
            let bytes = config.projectile_bytes(index);
            let _ = write_structure(&mut emit, &projectile_definition(), &bytes);
        }
        for index in 0..config.weapon_capacity() as usize {
            let bytes = config.weapon_bytes(index);
            let _ = write_structure(&mut emit, &weapon_definition(), &bytes);
        }
    }

    #[allow(dead_code)]
    fn append_script_diagnostics(
        &mut self,
        diagnostics: &[ScriptDiagnostic],
        origin: &str,
    ) -> bool {
        append_script_diagnostics(
            &mut self.reported,
            self.report.as_deref(),
            diagnostics,
            origin,
        )
    }

    fn state_index(&self, handle: usize) -> Option<usize> {
        if handle == 0 || handle > MAX_WEAPON_STATES {
            return None;
        }
        Some(handle)
    }

    #[allow(dead_code)]
    fn state_exists(&self, handle: usize) -> bool {
        match self.state_index(handle) {
            Some(index) => self.states[index].is_some(),
            None => false,
        }
    }

    fn require_state(&mut self, handle: usize) -> bool {
        match self.state_index(handle) {
            None => {
                let text = format!("move state handle {handle} out of range");
                self.emit("fatal", &text, "<weapon-ai>");
                false
            }
            Some(index) => {
                if self.states[index].is_none() {
                    let text = format!("invalid move state {handle}");
                    self.emit("fatal", &text, "<weapon-ai>");
                    false
                } else {
                    true
                }
            }
        }
    }

    pub fn allocate_state(&mut self) -> usize {
        for handle in 1..=MAX_WEAPON_STATES {
            if self.states[handle].is_none() {
                let allocation = self
                    .memory
                    .borrow_mut()
                    .allocate(8, BlockKind::Heap, true, None)
                    .expect("weapon state allocation");
                self.states[handle] = Some(WeaponState::new(allocation));
                return handle;
            }
        }
        0
    }

    pub fn free_state(&mut self, handle: usize) {
        if !self.require_state(handle) {
            return;
        }
        let index = self.state_index(handle).expect("state index");
        let allocation = self.states[index].as_ref().expect("state").allocation;
        if let Some(state) = self.states[index].as_mut() {
            state.revision += 1;
        }
        self.release_weights(index);
        self.memory
            .borrow_mut()
            .free(Some(allocation))
            .expect("weapon state allocation");
        self.states[index] = None;
    }

    pub fn free_weights(&mut self, handle: usize) {
        if !self.require_state(handle) {
            return;
        }
        let index = self.state_index(handle).expect("state index");
        if let Some(state) = self.states[index].as_mut() {
            state.revision += 1;
        }
        self.release_weights(index);
    }

    pub fn reset_state(&mut self, handle: usize) {
        // The source reset rewrites the same two words; a no-op here.
        let _ = self.require_state(handle);
    }

    fn release_weights(&mut self, index: usize) {
        let (config_word, index_word) = {
            let memory = self.memory.borrow();
            let state = self.states[index].as_ref().expect("state");
            (
                WeaponState::config_word(&memory, state.allocation),
                WeaponState::index_word(&memory, state.allocation),
            )
        };
        if config_word != 0 {
            match self.pointers.resolve(config_word) {
                Some(WeaponPointerRecord::Config { config, .. }) => {
                    let handle = config.clone();
                    self.weights.borrow_mut().free(&handle);
                    self.pointers.release_config(config_word);
                }
                Some(WeaponPointerRecord::Indexes { .. }) => {
                    panic!("weapon configuration pointer has wrong type")
                }
                None => {}
            }
        }
        if index_word != 0 {
            match self.pointers.resolve(index_word) {
                Some(WeaponPointerRecord::Indexes { allocation }) => {
                    let allocation = *allocation;
                    self.memory
                        .borrow_mut()
                        .free(Some(allocation))
                        .expect("weapon indexes allocation");
                }
                Some(WeaponPointerRecord::Config { .. }) => {
                    panic!("weapon index pointer has wrong type")
                }
                None => {}
            }
            self.pointers.forget_indexes(index_word);
        }
        let mut memory = self.memory.borrow_mut();
        let state = self.states[index].as_ref().expect("state");
        WeaponState::set_config_word(&mut memory, state.allocation, 0);
        WeaponState::set_index_word(&mut memory, state.allocation, 0);
    }

    pub fn load_weights(&mut self, handle: usize, source_path: &str) -> WeaponLoadResult {
        if !self.require_state(handle) {
            return WeaponLoadResult::CannotLoadWeaponWeights;
        }
        let index = self.state_index(handle).expect("state index");
        if let Some(state) = self.states[index].as_mut() {
            state.revision += 1;
        }
        self.release_weights(index);
        let loaded = {
            let mut weights_store = self.weights.borrow_mut();
            let mut sources = self.sources.borrow_mut();
            weights_store.load(&mut *sources, source_path)
        };
        let weights = match loaded {
            Ok(config) => config,
            Err(failure) => match failure {
                WeightLoadFailure::Config(_)
                | WeightLoadFailure::Load(_)
                | WeightLoadFailure::Source(_) => {
                    let text = format!("couldn't load weapon config {source_path}");
                    self.emit("fatal", &text, source_path);
                    return WeaponLoadResult::CannotLoadWeaponWeights;
                }
                WeightLoadFailure::Other(message) => panic!("{message}"),
            },
        };
        let pointer = self
            .pointers
            .config_pointer(&self.weights.borrow(), &weights);
        {
            let mut memory = self.memory.borrow_mut();
            let state = self.states[index].as_ref().expect("state");
            WeaponState::set_config_word(&mut memory, state.allocation, pointer);
        }
        let Some(config) = &self.current_config else {
            return WeaponLoadResult::CannotLoadWeaponConfig;
        };
        let capacity = config.weapon_capacity() as usize;
        let indexes = self
            .memory
            .borrow_mut()
            .allocate(capacity * 4, BlockKind::Heap, true, None)
            .expect("weapon indexes allocation");
        for slot in 0..capacity {
            let name = if config.weapon_valid(slot) {
                config.weapon_info(slot).name
            } else {
                String::new()
            };
            let weight_index = weights.borrow().find(&name);
            let mut memory = self.memory.borrow_mut();
            memory.bytes_mut(indexes)[slot * 4..slot * 4 + 4]
                .copy_from_slice(&weight_index.to_le_bytes());
        }
        let index_pointer = self.pointers.add(WeaponPointerRecord::Indexes {
            allocation: indexes,
        });
        let mut memory = self.memory.borrow_mut();
        let state = self.states[index].as_ref().expect("state");
        WeaponState::set_index_word(&mut memory, state.allocation, index_pointer);
        WeaponLoadResult::NoError
    }

    fn weapon_config_for(&mut self, handle: usize, weapon_number: i32) -> bool {
        match &self.current_config {
            None => false,
            Some(config) => {
                if weapon_number <= 0 || weapon_number as usize > config.weapon_capacity() as usize
                {
                    let path = config.path.clone();
                    self.emit("error", "weapon number out of range", &path);
                    return false;
                }
                self.require_state(handle)
            }
        }
    }

    pub fn weapon_info_bytes(&mut self, handle: usize, weapon_number: i32) -> Option<Vec<u8>> {
        if !self.weapon_config_for(handle, weapon_number) {
            return None;
        }
        Some(
            self.current_config
                .as_ref()
                .expect("config")
                .weapon_bytes(weapon_number as usize),
        )
    }

    pub fn get_weapon_info(&mut self, handle: usize, weapon_number: i32) -> Option<WeaponInfo> {
        if !self.weapon_config_for(handle, weapon_number) {
            return None;
        }
        Some(
            self.current_config
                .as_ref()
                .expect("config")
                .weapon_info(weapon_number as usize),
        )
    }

    fn state_config(&self, index: usize) -> Option<weights_store::ConfigHandle> {
        let memory = self.memory.borrow();
        let state = self.states[index].as_ref()?;
        let word = WeaponState::config_word(&memory, state.allocation);
        match self.pointers.resolve(word) {
            Some(WeaponPointerRecord::Config { config, .. }) => Some(config.clone()),
            Some(WeaponPointerRecord::Indexes { .. }) => {
                panic!("weapon configuration pointer has wrong type")
            }
            None => None,
        }
    }

    fn state_indexes(&self, index: usize) -> Option<BotMemoryAllocation> {
        let memory = self.memory.borrow();
        let state = self.states[index].as_ref()?;
        let word = WeaponState::index_word(&memory, state.allocation);
        match self.pointers.resolve(word) {
            Some(WeaponPointerRecord::Indexes { allocation }) => Some(*allocation),
            Some(WeaponPointerRecord::Config { .. }) => {
                panic!("weapon index pointer has wrong type")
            }
            None => None,
        }
    }

    pub fn evaluate_fight_weapon(
        &mut self,
        handle: usize,
        weapon_number: i32,
        inventory: &WeightInventory,
    ) -> Option<f64> {
        if !self.require_state(handle) {
            return None;
        }
        let index = self.state_index(handle)?;
        let config = self.current_config.as_ref()?;
        let weights = self.state_config(index)?;
        let indexes = self.state_indexes(index)?;
        if weapon_number < 0 || weapon_number as usize >= config.weapon_capacity() as usize {
            return None;
        }
        let weapon = config.weapon_info(weapon_number as usize);
        if !weapon.valid {
            return None;
        }
        let memory = self.memory.borrow();
        let bytes = memory.bytes(indexes);
        if weapon_number as usize * 4 + 4 > bytes.len() {
            return None;
        }
        let weight_index = i32::from_le_bytes(
            bytes[weapon_number as usize * 4..weapon_number as usize * 4 + 4]
                .try_into()
                .unwrap(),
        );
        if weight_index < 0 {
            return None;
        }
        let guard = weights.borrow();
        Some(guard.evaluate(weight_index as usize, inventory))
    }

    pub fn choose_best_fight_weapon(&mut self, handle: usize, inventory: &WeightInventory) -> i32 {
        if !self.require_state(handle) {
            return 0;
        }
        let index = self.state_index(handle).expect("state index");
        let Some(config) = &self.current_config else {
            return 0;
        };
        if self.state_config(index).is_none() {
            return 0;
        }
        let capacity = config.weapon_capacity() as usize;
        let mut valid: Vec<bool> = Vec::with_capacity(capacity);
        for slot in 0..capacity {
            valid.push(config.weapon_valid(slot));
        }
        let mut best_weight = 0.0f32;
        let mut best_weapon = 0;
        for (slot, &is_valid) in valid.iter().enumerate().take(capacity) {
            if !is_valid {
                continue;
            }
            if self.state_indexes(index).is_none() {
                return best_weapon;
            }
            if !self.require_state(handle) {
                return best_weapon;
            }
            let Some(weight) = self.evaluate_fight_weapon(handle, slot as i32, inventory) else {
                continue;
            };
            if weight > best_weight as f64 {
                best_weight = weight as f32;
                best_weapon = slot as i32;
            }
        }
        best_weapon
    }

    pub fn checkpoint(&self, capture: &BotMemoryCapture) -> serde_json::Value {
        let states: Vec<serde_json::Value> = self
            .states
            .iter()
            .map(|state| match state {
                None => serde_json::Value::Null,
                Some(state) => serde_json::json!({
                    "allocation": capture.reference(state.allocation).expect("state ref"),
                    "revision": state.revision,
                }),
            })
            .collect();
        let mut records = Vec::new();
        let mut config_refs: std::collections::HashMap<u32, i64> = std::collections::HashMap::new();
        for (pointer, record) in self.pointers.records.iter() {
            match record {
                WeaponPointerRecord::Config { config, references } => {
                    let target = self.weights.borrow().reference(config) as i64;
                    config_refs.insert(*pointer, target);
                    records.push(serde_json::json!({
                        "pointer": pointer,
                        "kind": "config",
                        "target": target,
                        "references": references,
                    }));
                }
                WeaponPointerRecord::Indexes { allocation } => {
                    records.push(serde_json::json!({
                        "pointer": pointer,
                        "kind": "indexes",
                        "target": capture.reference(*allocation).expect("indexes ref"),
                        "references": 0,
                    }));
                }
            }
        }
        let mut configs = Vec::new();
        for pointer in self.pointers.configs.values() {
            if let Some(target) = config_refs.get(pointer) {
                configs.push(serde_json::json!({"pointer": pointer, "config": target}));
            }
        }
        serde_json::json!({
            "generation": self.generation,
            "setupRevision": self.setup_revision,
            "reported": self
                .reported
                .iter()
                .map(|entry| serde_json::json!({
                    "origin": entry.origin,
                    "severity": entry.severity,
                    "message": entry.message,
                    "location": {
                        "path": entry.site.path,
                        "line": entry.site.line,
                        "column": entry.site.column,
                    },
                }))
                .collect::<Vec<_>>(),
            "pointers": {
                "next": self.pointers.next as i64,
                "records": records,
                "configs": configs,
            },
            "states": states,
            "config": match &self.current_config {
                None => serde_json::Value::Null,
                Some(config) => serde_json::json!({
                    "allocation": capture.reference(config.allocation).expect("config ref"),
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
        })
    }

    pub fn restore(
        &mut self,
        value: &serde_json::Value,
        restore: &BotMemoryRestore,
    ) -> Result<(), String> {
        if self.states.iter().any(|state| state.is_some())
            || self.current_config.is_some()
            || !self.pointers.records.is_empty()
            || !self.pointers.configs.is_empty()
        {
            return Err("Invalid bot weapon restoration".to_string());
        }
        let reader = SaveReader::with_path(value, "bot.weapons");
        let generation = reader
            .field("generation")
            .and_then(|f| f.integer(0))
            .map_err(|e| e.to_string())?;
        let setup_revision = reader
            .field("setupRevision")
            .and_then(|f| f.integer(0))
            .map_err(|e| e.to_string())?;
        let states_field = reader.field("states").map_err(|e| e.to_string())?;
        let states = states_field
            .list(|entry| {
                entry.nullable(|inner| {
                    Ok((
                        inner.field("allocation")?.integer(0)?,
                        inner.field("revision")?.integer(0)?,
                    ))
                })
            })
            .map_err(|e| e.to_string())?;
        if states.len() != MAX_WEAPON_STATES + 1 || states[0].is_some() {
            return Err("Invalid bot weapon restoration".to_string());
        }
        let reported_field = reader.field("reported").map_err(|e| e.to_string())?;
        let reported = reported_field
            .list(|entry| {
                let origin = entry.field("origin")?.choice(&["source", "print"])?;
                let severity = entry
                    .field("severity")?
                    .choice(&["message", "warning", "error", "fatal"])?;
                let message = entry.field("message")?.string()?;
                let site = entry.field("location")?;
                Ok(WeaponDiagnostic {
                    origin,
                    severity,
                    message,
                    site: location(
                        &site.field("path")?.string()?,
                        site.field("line")?.integer(0)? as i32,
                        site.field("column")?.integer(0)? as i32,
                    ),
                })
            })
            .map_err(|e| e.to_string())?;
        let pointers_field = reader.field("pointers").map_err(|e| e.to_string())?;
        let next = pointers_field
            .field("next")
            .and_then(|f| f.integer(1))
            .map_err(|e| e.to_string())?;
        if !(1..=0x1_0000_0000).contains(&next) {
            return Err("Invalid weapon pointer restoration".to_string());
        }
        let records_field = pointers_field.field("records").map_err(|e| e.to_string())?;
        let records = records_field
            .list(|entry| {
                Ok((
                    entry.field("pointer")?.integer(1)?,
                    entry.field("kind")?.choice(&["config", "indexes"])?,
                    entry.field("target")?.integer(0)?,
                    entry.field("references")?.integer(0)?,
                ))
            })
            .map_err(|e| e.to_string())?;
        for (pointer, kind, target, references) in &records {
            if *pointer < 1
                || *pointer >= next
                || self.pointers.records.contains_key(&(*pointer as u32))
            {
                return Err("Invalid saved weapon pointer".to_string());
            }
            if kind == "config" {
                if *references < 1 {
                    return Err("Invalid saved weapon weight reference count".to_string());
                }
                let config = self
                    .weights
                    .borrow()
                    .resolve(*target as usize)
                    .ok_or_else(|| "Invalid saved weapon weight reference".to_string())?;
                self.pointers.records.insert(
                    *pointer as u32,
                    WeaponPointerRecord::Config {
                        config,
                        references: *references as usize,
                    },
                );
            } else {
                let allocation = restore.allocation(*target as usize)?;
                self.pointers
                    .records
                    .insert(*pointer as u32, WeaponPointerRecord::Indexes { allocation });
            }
        }
        let configs_field = pointers_field.field("configs").map_err(|e| e.to_string())?;
        let configs = configs_field
            .list(|entry| {
                Ok((
                    entry.field("pointer")?.integer(1)?,
                    entry.field("config")?.integer(0)?,
                ))
            })
            .map_err(|e| e.to_string())?;
        for (pointer, target) in &configs {
            if *pointer < 1 || *pointer >= next {
                return Err("Invalid saved weapon weight identity".to_string());
            }
            let config = self
                .weights
                .borrow()
                .resolve(*target as usize)
                .ok_or_else(|| "Invalid saved weapon weight identity".to_string())?;
            let key = self.weights.borrow().reference(&config);
            if self.pointers.configs.contains_key(&key) {
                return Err("Invalid saved weapon weight identity".to_string());
            }
            if let Some(WeaponPointerRecord::Config { config: live, .. }) =
                self.pointers.records.get(&(*pointer as u32))
            {
                if self.weights.borrow().reference(live) != key {
                    return Err("Saved weapon weight identities disagree".to_string());
                }
            }
            self.pointers.configs.insert(key, *pointer as u32);
        }
        self.pointers.next = next as u32;
        for (index, saved) in states.iter().enumerate() {
            let Some((allocation_ref, revision)) = saved else {
                continue;
            };
            let allocation = restore.allocation(*allocation_ref as usize)?;
            if self.memory.borrow().bytes(allocation).len() != 8 || *revision < 0 {
                return Err("Invalid saved bot weapon state".to_string());
            }
            let mut state = WeaponState::new(allocation);
            state.revision = *revision;
            self.states[index] = Some(state);
        }
        let config_field = reader.field("config").map_err(|e| e.to_string())?;
        if let Some(saved) = config_field
            .nullable(|entry| {
                let diagnostics_field = entry.field("diagnostics")?;
                let diagnostics = diagnostics_field.list(|item| {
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
            .map_err(|e| e.to_string())?
        {
            let (allocation_ref, path, diagnostics) = saved;
            let allocation = restore.allocation(allocation_ref as usize)?;
            self.current_config = Some(bind_weapon_config(
                path,
                allocation,
                Rc::clone(&self.memory),
                diagnostics,
            ));
        }
        self.generation = generation;
        self.setup_revision = setup_revision;
        self.reported.extend(reported);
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
        self.generation += 1;
        self.setup_revision += 1;
        if let Some(mut config) = self.current_config.take() {
            config.free();
        }
        for index in 1..=MAX_WEAPON_STATES {
            if self.states[index].is_some() {
                if let Some(state) = self.states[index].as_mut() {
                    state.revision += 1;
                }
                self.release_weights(index);
                let allocation = self.states[index].as_ref().expect("state").allocation;
                self.memory
                    .borrow_mut()
                    .free(Some(allocation))
                    .expect("weapon state allocation");
                self.states[index] = None;
            }
        }
    }
}

fn append_script_diagnostics(
    reported_store: &mut Vec<WeaponDiagnostic>,
    report: Option<&dyn Fn(&WeaponDiagnostic)>,
    diagnostics: &[ScriptDiagnostic],
    origin: &str,
) -> bool {
    for diagnostic in diagnostics {
        let duplicate = reported_store.iter().any(|candidate| {
            candidate.severity == diagnostic.severity
                && candidate.message == diagnostic.message
                && candidate.site.path == diagnostic.path
                && candidate.site.line == diagnostic.line
                && candidate.site.column == diagnostic.column
        });
        let reported = WeaponDiagnostic {
            origin: origin.to_string(),
            severity: diagnostic.severity.clone(),
            message: diagnostic.message.clone(),
            site: location(&diagnostic.path, diagnostic.line, diagnostic.column),
        };
        if !duplicate {
            reported_store.push(reported.clone());
        }
        if let Some(report) = report {
            report(&reported);
        }
    }
    true
}

#[allow(dead_code)]
enum ConfigFailure {
    Language(ScriptLanguageError),
    Message(String),
}

fn load_config(
    sources: &mut BotScriptSources,
    path: &str,
    weapon_capacity: i32,
    projectile_capacity: i32,
    options: PreprocessorOptions<'_>,
    memory: &Rc<RefCell<BotMemory<'static>>>,
    report: &mut dyn FnMut(&[ScriptDiagnostic], &str) -> bool,
) -> Result<WeaponConfig, ConfigFailure> {
    let source = sources
        .resolve_root(path)
        .ok_or_else(|| ConfigFailure::Message(format!("counldn't load {path}")))?;
    if source.path.is_empty() {
        return Err(ConfigFailure::Message(
            "weapon config resolver returned an empty canonical path".to_string(),
        ));
    }
    let canonical = source.path.clone();
    let mut reader = sources
        .open_reader(source, options)
        .map_err(ConfigFailure::Message)?;
    let mut seen: Vec<ScriptDiagnostic> = Vec::new();
    let size = (WEAPON_CONFIG_BYTES
        + weapon_capacity as usize * WEAPON_INFO_BYTES
        + projectile_capacity as usize * PROJECTILE_INFO_BYTES) as i64;
    let allocation = {
        let mut guard = memory.borrow_mut();
        guard
            .allocate(size as usize, BlockKind::Hunk, true, None)
            .expect("weapon config allocation")
    };
    {
        let mut guard = memory.borrow_mut();
        set_i32(&mut guard, allocation, 0, weapon_capacity);
        set_i32(
            &mut guard,
            allocation,
            8,
            (WEAPON_CONFIG_BYTES + weapon_capacity as usize * WEAPON_INFO_BYTES) as i32,
        );
        set_i32(&mut guard, allocation, 12, WEAPON_CONFIG_BYTES as i32);
    }
    let (parse_result, print_fail) = {
        let tokens = ConfigTokens::new(&mut reader);
        let mut parser = ConfigParser::new(
            tokens,
            canonical.clone(),
            weapon_capacity,
            projectile_capacity,
            memory,
            allocation,
        );
        let mut noop = || {};
        let outcome = parser.parse(&mut noop);
        let flag = parser.print_fail();
        (outcome, flag)
    };
    let mut diagnostics = reader.diagnostics().to_vec();
    if let Err(failure) = &parse_result {
        for diagnostic in &failure.diagnostics {
            if !diagnostics.contains(diagnostic) {
                diagnostics.push(diagnostic.clone());
            }
        }
        if !diagnostics.contains(&failure.diagnostic) {
            diagnostics.push(failure.diagnostic.clone());
        }
    }
    let mut print_diag: Option<ScriptDiagnostic> = None;
    if print_fail {
        if let Err(failure) = &parse_result {
            print_diag = Some(failure.diagnostic.clone());
        }
    }
    let mut fresh = Vec::new();
    for diagnostic in &diagnostics {
        if Some(diagnostic) == print_diag.as_ref() {
            continue;
        }
        if !seen.contains(diagnostic) {
            fresh.push(diagnostic.clone());
        }
    }
    for diagnostic in &fresh {
        seen.push(diagnostic.clone());
    }
    let _ = report(&fresh, "source");
    if let Some(diagnostic) = &print_diag {
        let _ = report(std::slice::from_ref(diagnostic), "print");
    }
    reader.dispose();
    match parse_result {
        Ok(()) => {
            let mut full = diagnostics.clone();
            if weapon_capacity == 0 {
                full.push(ScriptDiagnostic {
                    severity: "warning".to_string(),
                    message: "no weapon info loaded".to_string(),
                    path: canonical.clone(),
                    line: 1,
                    column: 1,
                });
            }
            Ok(bind_weapon_config(
                canonical,
                allocation,
                Rc::clone(memory),
                full,
            ))
        }
        Err(failure) => {
            memory
                .borrow_mut()
                .free(Some(allocation))
                .expect("weapon config allocation");
            Err(ConfigFailure::Language(failure))
        }
    }
}
