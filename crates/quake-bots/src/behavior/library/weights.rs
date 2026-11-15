// SPDX-License-Identifier: GPL-2.0-or-later
//! Fuzzy weight configuration translated from id Software's
//! `code/botlib/be_ai_weight.c` and `be_ai_weight.h`.
//! Port of `bots/behavior/library/weights.ts`.
//!
//! The store owns one heap memory that never outlives the
//! session arena, like the source script storages; reader
//! engines parse through their own arena. Checkpoint/restore
//! follows the TS envelope (`bot.weights`).

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use quake_persistence::save_value::SaveReader;

use crate::behavior::library::memory::{
    BlockKind, BotMemory, BotMemoryAllocation, BotMemoryCapture, BotMemoryCheckpoint,
    BotMemoryOptions, BotMemoryRestore,
};
use crate::behavior::library::script_sources::BotScriptReader;
use crate::legacy_script::lexer::{ScriptDiagnostic, ScriptLanguageError};
use crate::legacy_script::preprocessor::{
    IncludeRequest, IncludeResolver, PreprocessorOptions, ScriptSource, ScriptSourceReader,
};
use crate::legacy_script::token_memory::{ScriptToken, ScriptTokenRecord};

pub const MAX_FUZZY_WEIGHTS: usize = 128;
pub const MAX_CACHED_WEIGHT_CONFIGS: usize = 128;
pub const MAX_INVENTORY_VALUE: i32 = 999_999;

const CACHED_FILENAME_LENGTH: usize = 63;
const INT32_MIN: i64 = -0x8000_0000;
const INT32_MAX: i64 = 0x7fff_ffff;
const UINT32_MAX: u64 = 0xffff_ffff;
const WEIGHT_CONFIG_BYTES: usize = 1092;
const WEIGHT_FILENAME_OFFSET: usize = 1028;
const FUZZY_SEPARATOR_BYTES: usize = 32;
const NUMBER_KIND: u8 = 3;

/// Host `rand` result; the profile masks to 15 bits.
pub trait BotRandom {
    fn next_int(&mut self) -> i64;
}

pub enum WeightInventory<'a> {
    List(&'a [i32]),
    Fn(&'a dyn Fn(usize) -> i64),
}

fn f(value: f64) -> f64 {
    value as f32 as f64
}

fn terminated_bytes(bytes: &[u8]) -> &[u8] {
    match bytes.iter().position(|byte| *byte == 0) {
        Some(index) => &bytes[..index],
        None => bytes,
    }
}

fn string_bytes(text: &str) -> Vec<u8> {
    let visible = match text.find('\0') {
        Some(index) => &text[..index],
        None => text,
    };
    let mut bytes = Vec::with_capacity(visible.len());
    for character in visible.chars() {
        let value = character as u32;
        if value > 255 {
            panic!("fuzzy weight strings require source byte-valued characters");
        }
        bytes.push(value as u8);
    }
    bytes
}

fn equal_bytes(first: &[u8], second: &[u8]) -> bool {
    first.len() == second.len() && first.iter().zip(second.iter()).all(|(a, b)| a == b)
}

fn kind_of(token: &ScriptToken) -> u8 {
    match token {
        ScriptToken::Primitive { kind, .. } => *kind,
        ScriptToken::String { kind, .. } => *kind,
        ScriptToken::Literal { kind, .. } => *kind,
        ScriptToken::Number { kind, .. } => *kind,
        ScriptToken::Name { kind, .. } => *kind,
        ScriptToken::Punctuation { kind, .. } => *kind,
    }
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

/// Release32 pointer words are nonzero IDs scoped to this store.
enum WeightPointer {
    Name { allocation: BotMemoryAllocation },
    Separator { allocation: BotMemoryAllocation },
}

pub struct WeightHeap {
    memory: &'static mut BotMemory<'static>,
    pointers: HashMap<u32, WeightPointer>,
    next_pointer: u32,
}

impl WeightHeap {
    fn new(memory: BotMemory<'static>) -> WeightHeap {
        let memory = Box::leak(Box::new(memory));
        WeightHeap {
            memory,
            pointers: HashMap::new(),
            next_pointer: 1,
        }
    }

    fn pointer(&mut self) -> u32 {
        if u64::from(self.next_pointer) > UINT32_MAX {
            panic!("fuzzy weight pointer IDs exhausted");
        }
        let pointer = self.next_pointer;
        self.next_pointer += 1;
        pointer
    }

    fn allocate_name(&mut self, name: &str) -> u32 {
        let encoded = string_bytes(name);
        let allocation = match self
            .memory
            .allocate(encoded.len() + 1, BlockKind::Heap, true, None)
        {
            Ok(allocation) => allocation,
            Err(failure) => panic!("{failure}"),
        };
        self.memory.bytes_mut(allocation)[..encoded.len()].copy_from_slice(&encoded);
        let pointer = self.pointer();
        self.pointers
            .insert(pointer, WeightPointer::Name { allocation });
        pointer
    }

    fn name(&self, pointer: u32) -> String {
        match self.pointers.get(&pointer) {
            Some(WeightPointer::Name { allocation }) => {
                terminated_bytes(self.memory.bytes(*allocation))
                    .iter()
                    .map(|byte| *byte as char)
                    .collect()
            }
            _ => panic!("invalid fuzzy weight name pointer {pointer}"),
        }
    }

    fn free_name(&mut self, pointer: u32) {
        match self.pointers.remove(&pointer) {
            Some(WeightPointer::Name { allocation }) => {
                self.memory.free(Some(allocation));
            }
            _ => panic!("invalid fuzzy weight name pointer {pointer}"),
        }
    }

    fn allocate_separator(&mut self) -> u32 {
        let allocation =
            match self
                .memory
                .allocate(FUZZY_SEPARATOR_BYTES, BlockKind::Heap, true, None)
            {
                Ok(allocation) => allocation,
                Err(failure) => panic!("{failure}"),
            };
        let pointer = self.pointer();
        self.pointers
            .insert(pointer, WeightPointer::Separator { allocation });
        pointer
    }

    /// Owned-weight-config header allocation (1092 bytes).
    fn allocate_config(&mut self) -> BotMemoryAllocation {
        match self
            .memory
            .allocate(WEIGHT_CONFIG_BYTES, BlockKind::Heap, true, None)
        {
            Ok(allocation) => allocation,
            Err(failure) => panic!("{failure}"),
        }
    }

    fn separator_allocation(&self, pointer: u32) -> Option<BotMemoryAllocation> {
        if pointer == 0 {
            return None;
        }
        match self.pointers.get(&pointer) {
            Some(WeightPointer::Separator { allocation }) => Some(*allocation),
            _ => panic!("invalid fuzzy separator pointer {pointer}"),
        }
    }

    fn free_separator(&mut self, pointer: u32) {
        match self.pointers.remove(&pointer) {
            Some(WeightPointer::Separator { allocation }) => {
                self.memory.free(Some(allocation));
            }
            _ => panic!("invalid fuzzy separator pointer {pointer}"),
        }
    }

    fn checkpoint(&self, capture: &BotMemoryCapture) -> serde_json::Value {
        let mut pointers: Vec<(u32, &WeightPointer)> =
            self.pointers.iter().map(|(p, r)| (*p, r)).collect();
        pointers.sort_by_key(|(p, _)| *p);
        let pointers: Vec<serde_json::Value> = pointers
            .into_iter()
            .map(|(pointer, record)| {
                let (kind, allocation) = match record {
                    WeightPointer::Name { allocation } => ("name", *allocation),
                    WeightPointer::Separator { allocation } => ("separator", *allocation),
                };
                serde_json::json!({
                    "pointer": pointer,
                    "kind": kind,
                    "allocation": capture.reference(allocation).expect("heap ref"),
                })
            })
            .collect();
        serde_json::json!({
            "nextPointer": self.next_pointer,
            "pointers": pointers,
        })
    }

    fn restore(
        &mut self,
        value: &serde_json::Value,
        restore: &BotMemoryRestore,
    ) -> Result<(), String> {
        let reader = SaveReader::with_path(value, "bot.weights.heap");
        let next_pointer = reader
            .field("nextPointer")
            .and_then(|f| f.integer(1))
            .map_err(|e| e.to_string())?;
        let entries = reader
            .field("pointers")
            .and_then(|f| {
                f.list(|entry| {
                    Ok((
                        entry.field("pointer").and_then(|f| f.integer(1))?,
                        entry
                            .field("kind")
                            .and_then(|f| f.choice(&["name", "separator"]))?,
                        entry.field("allocation").and_then(|f| f.integer(0))?,
                    ))
                })
            })
            .map_err(|e| e.to_string())?;
        if !self.pointers.is_empty() || !(1..=0x1_0000_0000_i64).contains(&next_pointer) {
            return Err("Invalid fuzzy heap restoration".to_string());
        }
        let mut restored: HashMap<u32, WeightPointer> = HashMap::new();
        for (pointer, kind, allocation) in entries {
            if pointer < 1 || pointer >= next_pointer || restored.contains_key(&(pointer as u32)) {
                return Err("Invalid saved fuzzy pointer".to_string());
            }
            let allocation = restore.allocation(allocation as usize)?;
            if kind == "name" {
                if !self.memory.bytes(allocation).contains(&0) {
                    return Err("Saved fuzzy name is unterminated".to_string());
                }
                restored.insert(pointer as u32, WeightPointer::Name { allocation });
            } else {
                if self.memory.bytes(allocation).len() != FUZZY_SEPARATOR_BYTES {
                    return Err("Saved fuzzy separator size mismatch".to_string());
                }
                restored.insert(pointer as u32, WeightPointer::Separator { allocation });
            }
        }
        self.pointers = restored;
        self.next_pointer = next_pointer as u32;
        // Reject cycles in the separator child/next graph
        // (white/gray/black three-color DFS, iterative).
        let mut color: HashMap<u32, u8> = HashMap::new();
        let mut edges: Vec<u32> = self
            .pointers
            .iter()
            .filter(|(_, r)| matches!(r, WeightPointer::Separator { .. }))
            .map(|(p, _)| *p)
            .collect();
        edges.sort_unstable();
        for start in edges {
            if color.get(&start) == Some(&2) {
                continue;
            }
            let mut stack: Vec<(u32, Option<u8>)> = vec![(start, None)];
            while let Some((pointer, state)) = stack.pop() {
                if state == Some(2) {
                    color.insert(pointer, 2);
                    continue;
                }
                match color.get(&pointer) {
                    Some(2) => continue,
                    Some(1) => return Err("Saved fuzzy separator graph has a cycle".to_string()),
                    _ => {}
                }
                if pointer == 0 || !self.pointers.contains_key(&pointer) {
                    continue;
                }
                color.insert(pointer, 1);
                stack.push((pointer, Some(2)));
                let children = match self.pointers.get(&pointer) {
                    Some(WeightPointer::Separator { allocation }) => {
                        let allocation = *allocation;
                        (
                            get_u32(self.memory, allocation, sep::CHILD),
                            get_u32(self.memory, allocation, sep::NEXT),
                        )
                    }
                    _ => (0, 0),
                };
                if children.0 != 0 {
                    stack.push((children.0, None));
                }
                if children.1 != 0 {
                    stack.push((children.1, None));
                }
            }
        }
        Ok(())
    }
}

/// Separator field offsets in the 32-byte record.
mod sep {
    pub const INVENTORY: usize = 0;
    pub const THRESHOLD: usize = 4;
    pub const BALANCED: usize = 8;
    pub const WEIGHT: usize = 12;
    pub const MIN: usize = 16;
    pub const MAX: usize = 20;
    pub const CHILD: usize = 24;
    pub const NEXT: usize = 28;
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

fn separator_inventory(memory: &BotMemory, allocation: BotMemoryAllocation) -> i32 {
    get_i32(memory, allocation, sep::INVENTORY)
}

fn separator_threshold(memory: &BotMemory, allocation: BotMemoryAllocation) -> i32 {
    get_i32(memory, allocation, sep::THRESHOLD)
}

fn separator_child(memory: &BotMemory, allocation: BotMemoryAllocation) -> u32 {
    get_u32(memory, allocation, sep::CHILD)
}

fn separator_next(memory: &BotMemory, allocation: BotMemoryAllocation) -> u32 {
    get_u32(memory, allocation, sep::NEXT)
}

fn free_separators(heap: &mut WeightHeap, pointer: u32) {
    if pointer == 0 {
        return;
    }
    let Some(allocation) = heap.separator_allocation(pointer) else {
        return;
    };
    let child = separator_child(heap.memory, allocation);
    let next = separator_next(heap.memory, allocation);
    free_separators(heap, child);
    free_separators(heap, next);
    heap.free_separator(pointer);
}

fn leaf_value(heap: &WeightHeap, pointer: u32, inventory: &WeightInventory) -> f64 {
    let Some(allocation) = heap.separator_allocation(pointer) else {
        return 0.0;
    };
    let child = separator_child(heap.memory, allocation);
    if child != 0 {
        return evaluate_separators(heap, child, inventory);
    }
    f64::from(get_f32(heap.memory, allocation, sep::WEIGHT))
}

fn inventory_value(inventory: &WeightInventory, index: i32) -> i32 {
    let value = match inventory {
        WeightInventory::List(list) => {
            let index = index as usize;
            match list.get(index) {
                Some(value) => i64::from(*value),
                None => panic!(
                    "inventory index {} is outside {} entries",
                    index,
                    list.len()
                ),
            }
        }
        WeightInventory::Fn(read) => read(index as usize),
    };
    if value < INT32_MIN || value > INT32_MAX {
        panic!("inventory value at index {} must be an int32", index);
    }
    value as i32
}

/// botlib's `random()`: the low 15 bits of `rand()` over 0x7fff.
pub fn source_unit_random(random: &mut dyn BotRandom) -> f64 {
    let raw = random.next_int();
    if raw < INT32_MIN || raw > 0xffff_ffff {
        panic!("bot random nextInt must return an int32 or uint32 value");
    }
    f(((raw & 0x7fff) as f64) / f(0x7fff as f64))
}

fn undecided_leaf_value(
    heap: &WeightHeap,
    pointer: u32,
    inventory: &WeightInventory,
    random: &mut dyn BotRandom,
) -> f64 {
    let Some(allocation) = heap.separator_allocation(pointer) else {
        return 0.0;
    };
    let child = separator_child(heap.memory, allocation);
    if child != 0 {
        return evaluate_undecided_separators(heap, child, inventory, random);
    }
    let min = f64::from(get_f32(heap.memory, allocation, sep::MIN));
    let max = f64::from(get_f32(heap.memory, allocation, sep::MAX));
    let range = f(max - min);
    f(min + f(source_unit_random(random) * range))
}

fn source_interpolation_scale(inventory: i32, lower: i32, upper: i32) -> f64 {
    let numerator = inventory.wrapping_sub(lower);
    let denominator = upper.wrapping_sub(lower);
    if denominator == 0 {
        panic!("fuzzy separator thresholds produce division by zero");
    }
    f((numerator as f64 / denominator as f64).trunc())
}

fn interpolate(scale: f64, first: f64, second: f64) -> f64 {
    let first_part = f(scale * first);
    let inverse = f(f(1.0) - scale);
    let second_part = f(inverse * second);
    f(first_part + second_part)
}

fn evaluate_separators(heap: &WeightHeap, first: u32, inventory: &WeightInventory) -> f64 {
    let mut pointer = first;
    loop {
        let allocation = heap.separator_allocation(pointer).unwrap();
        if inventory_value(inventory, separator_inventory(heap.memory, allocation))
            < separator_threshold(heap.memory, allocation)
        {
            return f(leaf_value(heap, pointer, inventory));
        }
        let next = separator_next(heap.memory, allocation);
        if next == 0 {
            return f64::from(get_f32(heap.memory, allocation, sep::WEIGHT));
        }
        let next_allocation = heap.separator_allocation(next).unwrap();
        if inventory_value(inventory, separator_inventory(heap.memory, allocation))
            < separator_threshold(heap.memory, next_allocation)
        {
            return interpolate(
                source_interpolation_scale(
                    inventory_value(inventory, separator_inventory(heap.memory, allocation)),
                    separator_threshold(heap.memory, allocation),
                    separator_threshold(heap.memory, next_allocation),
                ),
                leaf_value(heap, pointer, inventory),
                leaf_value(heap, next, inventory),
            );
        }
        pointer = next;
    }
}

fn evaluate_undecided_separators(
    heap: &WeightHeap,
    first: u32,
    inventory: &WeightInventory,
    random: &mut dyn BotRandom,
) -> f64 {
    let mut pointer = first;
    loop {
        let allocation = heap.separator_allocation(pointer).unwrap();
        if inventory_value(inventory, separator_inventory(heap.memory, allocation))
            < separator_threshold(heap.memory, allocation)
        {
            return undecided_leaf_value(heap, pointer, inventory, random);
        }
        let next = separator_next(heap.memory, allocation);
        if next == 0 {
            return f64::from(get_f32(heap.memory, allocation, sep::WEIGHT));
        }
        let next_allocation = heap.separator_allocation(next).unwrap();
        if inventory_value(inventory, separator_inventory(heap.memory, allocation))
            < separator_threshold(heap.memory, next_allocation)
        {
            let child = separator_child(heap.memory, next_allocation);
            let second_value = if child != 0 {
                evaluate_separators(heap, child, inventory)
            } else {
                undecided_leaf_value(heap, next, inventory, random)
            };
            return interpolate(
                source_interpolation_scale(
                    inventory_value(inventory, separator_inventory(heap.memory, allocation)),
                    separator_threshold(heap.memory, allocation),
                    separator_threshold(heap.memory, next_allocation),
                ),
                undecided_leaf_value(heap, pointer, inventory, random),
                second_value,
            );
        }
        pointer = next;
    }
}

fn visit_leaves(heap: &WeightHeap, first: u32, visit: &mut dyn FnMut(u32)) {
    let mut pointer = first;
    loop {
        let allocation = heap.separator_allocation(pointer).unwrap();
        let child = separator_child(heap.memory, allocation);
        if child != 0 {
            visit_leaves(heap, child, visit);
        } else {
            visit(pointer);
        }
        pointer = separator_next(heap.memory, allocation);
        if pointer == 0 {
            break;
        }
    }
}

fn interbreed_separators(
    heap: &mut WeightHeap,
    parent1: u32,
    parent2: u32,
    output: u32,
    report: &mut dyn FnMut(&str),
) -> bool {
    let mut first = parent1;
    let mut second = parent2;
    let mut destination = output;
    loop {
        let first_allocation = heap.separator_allocation(first).unwrap();
        let child = separator_child(heap.memory, first_allocation);
        if child != 0 {
            let second_allocation = heap.separator_allocation(second).unwrap();
            let second_child = separator_child(heap.memory, second_allocation);
            let output_allocation = heap.separator_allocation(destination).unwrap();
            let output_child = separator_child(heap.memory, output_allocation);
            if second_child == 0 || output_child == 0 {
                report("cannot interbreed weight configs, unequal child");
                return false;
            }
            if !interbreed_separators(heap, second_child, second_child, output_child, report) {
                return false;
            }
        } else if get_i32(heap.memory, first_allocation, sep::BALANCED) == 1 {
            let second_allocation = heap.separator_allocation(second).unwrap();
            let output_allocation = heap.separator_allocation(destination).unwrap();
            let second_balanced = get_i32(heap.memory, second_allocation, sep::BALANCED) == 1;
            let output_balanced = get_i32(heap.memory, output_allocation, sep::BALANCED) == 1;
            if !second_balanced || !output_balanced {
                report("cannot interbreed weight configs, unequal balance");
                return false;
            }
            let weight = f(f(
                f64::from(get_f32(heap.memory, first_allocation, sep::WEIGHT))
                    + f64::from(get_f32(heap.memory, second_allocation, sep::WEIGHT)),
            ) / f(2.0));
            let max = f64::from(get_f32(heap.memory, output_allocation, sep::MAX));
            let min = f64::from(get_f32(heap.memory, output_allocation, sep::MIN));
            if weight > max {
                set_f32(heap.memory, output_allocation, sep::MAX, weight as f32);
            }
            if weight > min {
                set_f32(heap.memory, output_allocation, sep::MIN, weight as f32);
            }
            set_f32(heap.memory, output_allocation, sep::WEIGHT, weight as f32);
        }
        let next = separator_next(heap.memory, first_allocation);
        if next == 0 {
            return true;
        }
        let second_allocation = heap.separator_allocation(second).unwrap();
        let output_allocation = heap.separator_allocation(destination).unwrap();
        let second_next = separator_next(heap.memory, second_allocation);
        let output_next = separator_next(heap.memory, output_allocation);
        if second_next == 0 || output_next == 0 {
            report("cannot interbreed weight configs, unequal next");
            return false;
        }
        first = next;
        second = second_next;
        destination = output_next;
    }
}

fn positive_integer(value: Option<usize>, fallback: usize, label: &str) -> usize {
    let Some(value) = value else {
        return fallback;
    };
    if value < 1 {
        panic!("{label} must be a positive integer");
    }
    value
}

/// Lexical source location shape used in diagnostics.
#[derive(Clone, Debug, PartialEq)]
pub struct SourceLocation {
    pub path: String,
    pub line: i32,
    pub column: i32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct WeightConfigError {
    pub diagnostic: ScriptDiagnostic,
    pub diagnostics: Vec<ScriptDiagnostic>,
}

impl std::fmt::Display for WeightConfigError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            formatter,
            "{}:{}:{}: {}",
            self.diagnostic.path,
            self.diagnostic.line,
            self.diagnostic.column,
            self.diagnostic.message
        )
    }
}

/// Parsed, owned weight configuration.
pub struct OwnedWeightConfig {
    pub path: String,
    heap: Rc<RefCell<WeightHeap>>,
    allocation: BotMemoryAllocation,
    reported: Vec<ScriptDiagnostic>,
    disposed: bool,
}

impl OwnedWeightConfig {
    fn new(
        path: String,
        heap: Rc<RefCell<WeightHeap>>,
        allocation: BotMemoryAllocation,
        reported: Vec<ScriptDiagnostic>,
        filename: Option<&str>,
    ) -> OwnedWeightConfig {
        if let Some(filename) = filename {
            let mut borrowed = heap.borrow_mut();
            let bytes = borrowed.memory.bytes_mut(allocation);
            let source = string_bytes(filename);
            let length = CACHED_FILENAME_LENGTH.min(source.len());
            bytes[WEIGHT_FILENAME_OFFSET..WEIGHT_FILENAME_OFFSET + length]
                .copy_from_slice(&source[..length]);
        }
        OwnedWeightConfig {
            path,
            heap,
            allocation,
            reported,
            disposed: false,
        }
    }

    fn require_open(&self) {
        if self.disposed {
            panic!("weight config {} has been freed", self.path);
        }
    }

    pub fn weight_count(&self) -> usize {
        self.require_open();
        let heap = self.heap.borrow();
        let count = get_i32(heap.memory, self.allocation, 0);
        if count < 0 || count > MAX_FUZZY_WEIGHTS as i32 {
            panic!("invalid fuzzy weight count {count}");
        }
        count as usize
    }

    fn set_weight_count(&self, count: usize) {
        let mut heap = self.heap.borrow_mut();
        set_i32(heap.memory, self.allocation, 0, count as i32);
    }

    pub fn diagnostics(&self) -> Vec<ScriptDiagnostic> {
        self.reported.clone()
    }

    pub fn checkpoint(&self, capture: &BotMemoryCapture) -> serde_json::Value {
        self.require_open();
        serde_json::json!({
            "path": self.path,
            "allocation": capture.reference(self.allocation).expect("config ref"),
            "reported": self
                .reported
                .iter()
                .map(|entry| serde_json::json!({
                    "severity": entry.severity,
                    "message": entry.message,
                    "path": entry.path,
                    "line": entry.line,
                    "column": entry.column,
                }))
                .collect::<Vec<_>>(),
        })
    }

    pub fn max_inventory_index(&self) -> i32 {
        fn maximum(heap: &WeightHeap, first: u32) -> i32 {
            let mut result = -1;
            let mut pointer = first;
            loop {
                let allocation = heap.separator_allocation(pointer).unwrap();
                result = result.max(separator_inventory(heap.memory, allocation));
                let child = separator_child(heap.memory, allocation);
                if child != 0 {
                    result = result.max(maximum(heap, child));
                }
                pointer = separator_next(heap.memory, allocation);
                if pointer == 0 {
                    break;
                }
            }
            result
        }
        let heap = self.heap.borrow();
        let mut result = -1;
        for index in 0..self.weight_count() {
            result = result.max(maximum(&heap, self.separators(index)));
        }
        result
    }

    pub fn names(&self) -> Vec<String> {
        (0..self.weight_count())
            .map(|index| self.name(index))
            .collect()
    }

    fn matches_filename(&self, filename: &[u8]) -> bool {
        let heap = self.heap.borrow();
        let bytes = heap.memory.bytes(self.allocation);
        equal_bytes(
            terminated_bytes(&bytes[WEIGHT_FILENAME_OFFSET..]),
            terminated_bytes(filename),
        )
    }

    fn set_name(&self, index: usize, name: &str) {
        let mut heap = self.heap.borrow_mut();
        let pointer = heap.allocate_name(name);
        set_u32(heap.memory, self.allocation, 4 + index * 8, pointer);
    }

    fn set_separators(&self, index: usize, separator: u32) {
        let mut heap = self.heap.borrow_mut();
        set_u32(heap.memory, self.allocation, 8 + index * 8, separator);
    }

    pub fn find(&self, name: &str) -> i32 {
        let query = match name.find('\0') {
            Some(index) => &name[..index],
            None => name,
        };
        for index in 0..self.weight_count() {
            if self.name(index) == query {
                return index as i32;
            }
        }
        -1
    }

    fn name(&self, index: usize) -> String {
        let heap = self.heap.borrow();
        let pointer = get_u32(heap.memory, self.allocation, 4 + index * 8);
        heap.name(pointer)
    }

    fn separators(&self, index: usize) -> u32 {
        self.require_open();
        let heap = self.heap.borrow();
        let count = get_i32(heap.memory, self.allocation, 0);
        if count < 0 || count > MAX_FUZZY_WEIGHTS as i32 {
            panic!("invalid fuzzy weight count {count}");
        }
        if index >= count as usize {
            panic!("weight index {index} is outside {count} entries");
        }
        let pointer = get_u32(heap.memory, self.allocation, 8 + index * 8);
        if pointer == 0 {
            panic!("weight {index} has no fuzzy separator");
        }
        pointer
    }

    pub fn evaluate(&self, weight_index: usize, inventory: &WeightInventory) -> f64 {
        self.require_open();
        let heap = self.heap.borrow();
        evaluate_separators(&heap, self.separators(weight_index), inventory)
    }

    pub fn evaluate_undecided(
        &self,
        weight_index: usize,
        inventory: &WeightInventory,
        random: &mut dyn BotRandom,
    ) -> f64 {
        self.require_open();
        let heap = self.heap.borrow();
        evaluate_undecided_separators(&heap, self.separators(weight_index), inventory, random)
    }

    pub fn scale_weight(&self, name: &str, scale: f64) {
        self.require_open();
        let mut stored_scale = f(scale);
        if stored_scale < 0.0 {
            stored_scale = 0.0;
        } else if stored_scale > 1.0 {
            stored_scale = 1.0;
        }
        let index = self.find(name);
        if index < 0 {
            return;
        }
        let first = self.separators(index as usize);
        let mut leaves = Vec::new();
        {
            let heap = self.heap.borrow();
            visit_leaves(&heap, first, &mut |leaf| leaves.push(leaf));
        }
        for leaf in leaves {
            let mut heap = self.heap.borrow_mut();
            scale_leaf_weight(&mut heap, leaf, stored_scale);
        }
    }

    pub fn scale_balance_range(&self, scale: f64) {
        self.require_open();
        let mut stored_scale = f(scale);
        if stored_scale < 0.0 {
            stored_scale = 0.0;
        } else if stored_scale > 100.0 {
            stored_scale = 100.0;
        }
        for index in 0..self.weight_count() {
            let first = self.separators(index);
            let mut leaves = Vec::new();
            {
                let heap = self.heap.borrow();
                visit_leaves(&heap, first, &mut |leaf| leaves.push(leaf));
            }
            for leaf in leaves {
                let mut heap = self.heap.borrow_mut();
                scale_leaf_range(&mut heap, leaf, stored_scale);
            }
        }
    }

    pub fn evolve(&self, random: &mut dyn BotRandom) {
        self.require_open();
        for index in 0..self.weight_count() {
            let first = self.separators(index);
            let mut leaves = Vec::new();
            {
                let heap = self.heap.borrow();
                visit_leaves(&heap, first, &mut |leaf| leaves.push(leaf));
            }
            for leaf in leaves {
                let mut heap = self.heap.borrow_mut();
                evolve_leaf(&mut heap, leaf, random);
            }
        }
    }

    pub fn interbreed_from(
        &self,
        parent1: &OwnedWeightConfig,
        parent2: &OwnedWeightConfig,
        report: &mut dyn FnMut(&str),
    ) -> Vec<String> {
        self.require_open();
        parent1.require_open();
        parent2.require_open();
        let mut errors = Vec::new();
        if parent1.weight_count() != parent2.weight_count()
            || parent1.weight_count() != self.weight_count()
        {
            errors.push("cannot interbreed weight configs, unequal numweights".to_string());
            return errors;
        }
        for index in 0..parent1.weight_count() {
            let parent1_pointer = parent1.separators(index);
            let parent2_pointer = parent2.separators(index);
            let output_pointer = self.separators(index);
            let mut heap = self.heap.borrow_mut();
            interbreed_separators(
                &mut heap,
                parent1_pointer,
                parent2_pointer,
                output_pointer,
                &mut |message| {
                    errors.push(message.to_string());
                    report(message);
                },
            );
        }
        errors
    }

    pub fn free(&mut self) {
        let count = self.weight_count();
        for index in 0..count {
            let separator = self.separators(index);
            let mut heap = self.heap.borrow_mut();
            free_separators(&mut heap, separator);
            let allocation = self.allocation;
            let name_pointer = get_u32(heap.memory, allocation, 4 + index * 8);
            if name_pointer != 0 {
                heap.free_name(name_pointer);
            }
        }
        let mut heap = self.heap.borrow_mut();
        let allocation = self.allocation;
        heap.memory.free(Some(allocation));
        self.disposed = true;
    }
}

fn scale_leaf_weight(heap: &mut WeightHeap, leaf: u32, scale: f64) {
    let Some(allocation) = heap.separator_allocation(leaf) else {
        return;
    };
    if get_i32(heap.memory, allocation, sep::BALANCED) != 1 {
        return;
    }
    let min = f64::from(get_f32(heap.memory, allocation, sep::MIN));
    let max = f64::from(get_f32(heap.memory, allocation, sep::MAX));
    let mut weight = f(f(max + min) * scale);
    if weight < min {
        weight = min;
    } else if weight > max {
        weight = max;
    }
    set_f32(heap.memory, allocation, sep::WEIGHT, weight as f32);
}

fn scale_leaf_range(heap: &mut WeightHeap, leaf: u32, scale: f64) {
    let Some(allocation) = heap.separator_allocation(leaf) else {
        return;
    };
    if get_i32(heap.memory, allocation, sep::BALANCED) != 1 {
        return;
    }
    let min = f64::from(get_f32(heap.memory, allocation, sep::MIN));
    let max = f64::from(get_f32(heap.memory, allocation, sep::MAX));
    let midpoint = f(f(min + max) * f(0.5));
    let mut new_max = f(midpoint + f(f(max - midpoint) * scale));
    let new_min = f(midpoint + f(f(min - midpoint) * scale));
    if new_max < new_min {
        new_max = new_min;
    }
    set_f32(heap.memory, allocation, sep::MAX, new_max as f32);
    set_f32(heap.memory, allocation, sep::MIN, new_min as f32);
}

fn evolve_leaf(heap: &mut WeightHeap, leaf: u32, random: &mut dyn BotRandom) {
    let Some(allocation) = heap.separator_allocation(leaf) else {
        return;
    };
    if get_i32(heap.memory, allocation, sep::BALANCED) != 1 {
        return;
    }
    let leap = source_unit_random(random) < 0.01;
    let centered = 2.0 * (source_unit_random(random) - 0.5);
    let min = f64::from(get_f32(heap.memory, allocation, sep::MIN));
    let max = f64::from(get_f32(heap.memory, allocation, sep::MAX));
    let range = f(max - min);
    let delta = centered * range * if leap { 1.0 } else { 0.5 };
    let weight = f(f(get_f32(heap.memory, allocation, sep::WEIGHT) as f64) + delta);
    if weight < min {
        set_f32(heap.memory, allocation, sep::MIN, weight as f32);
    } else if weight > max {
        set_f32(heap.memory, allocation, sep::MAX, weight as f32);
    }
    set_f32(heap.memory, allocation, sep::WEIGHT, weight as f32);
}

enum WeightReadFailure {
    Config(WeightConfigError),
    Source(ScriptLanguageError),
    Owner(String),
}

/// Store load failure: parse diagnostics (`Config`), missing
/// source (`Load`), or owner/IO failures (`Other`).
#[derive(Clone, Debug, PartialEq)]
pub enum WeightLoadFailure {
    Config(WeightConfigError),
    Source(ScriptLanguageError),
    Load(String),
    Other(String),
}

impl WeightLoadFailure {
    pub fn message(&self) -> String {
        match self {
            WeightLoadFailure::Config(error) => error.to_string(),
            WeightLoadFailure::Source(failure) => failure.to_string(),
            WeightLoadFailure::Load(message) => message.clone(),
            WeightLoadFailure::Other(message) => message.clone(),
        }
    }
}

pub struct WeightConfigStore {
    heap: Rc<RefCell<WeightHeap>>,
    reload_characters: Option<Rc<dyn Fn() -> bool>>,
    print: Option<Rc<dyn Fn(i32, &str)>>,
    max_cached_configs: usize,
    initial_defines: Vec<String>,
    install_builtins: bool,
    now_unix: Option<i64>,
    cached: Vec<Option<Rc<RefCell<OwnedWeightConfig>>>>,
    owned: Vec<Rc<RefCell<OwnedWeightConfig>>>,
    generation: i64,
}

pub type ConfigHandle = Rc<RefCell<OwnedWeightConfig>>;

impl WeightConfigStore {
    pub fn new(
        memory: BotMemory<'static>,
        reload_characters: Option<Rc<dyn Fn() -> bool>>,
        print: Option<Rc<dyn Fn(i32, &str)>>,
        max_cached_configs: Option<usize>,
        initial_defines: Vec<String>,
        install_builtins: bool,
        now_unix: Option<i64>,
    ) -> Result<WeightConfigStore, String> {
        let max_cached = positive_integer(
            max_cached_configs,
            MAX_CACHED_WEIGHT_CONFIGS,
            "maxCachedConfigs",
        );
        if max_cached > MAX_CACHED_WEIGHT_CONFIGS {
            return Err(format!(
                "maxCachedConfigs cannot exceed source limit {}",
                MAX_CACHED_WEIGHT_CONFIGS
            ));
        }
        Ok(WeightConfigStore {
            heap: Rc::new(RefCell::new(WeightHeap::new(memory))),
            reload_characters,
            print,
            max_cached_configs: max_cached,
            initial_defines,
            install_builtins,
            now_unix,
            cached: Vec::new(),
            owned: Vec::new(),
            generation: 0,
        })
    }

    fn reload_characters(&self) -> bool {
        match &self.reload_characters {
            Some(flag) => flag(),
            None => false,
        }
    }

    fn emit(&self, severity: i32, text: &str) {
        if let Some(print) = &self.print {
            print(severity, text);
        }
    }

    fn require_current(&self, generation: i64, path: &str) {
        if generation != self.generation {
            panic!("weight config owner changed during synchronous source read: {path}");
        }
    }

    pub fn load(
        &mut self,
        resolver: &mut dyn BotScriptReader,
        path: &str,
    ) -> Result<ConfigHandle, WeightLoadFailure> {
        let generation = self.generation;
        let reload = self.reload_characters();
        self.require_current(generation, path);
        let mut available: Option<usize> = None;
        if !reload {
            let requested = string_bytes(path);
            available = None;
            for index in 0..self.max_cached_configs {
                let Some(config) = self.cached.get(index).cloned().flatten() else {
                    if available.is_none() {
                        available = Some(index);
                    }
                    continue;
                };
                if config.borrow().matches_filename(&requested) {
                    return Ok(config);
                }
            }
            if available.is_none() {
                self.emit(
                    3,
                    &format!("weightFileList was full trying to load {path}\n"),
                );
                return Err(WeightLoadFailure::Other(format!(
                    "weight config cache is full at {} entries",
                    self.max_cached_configs
                )));
            }
        }
        self.read_and_retain(resolver, path, available, generation)
    }

    fn read_and_retain(
        &mut self,
        resolver: &mut dyn BotScriptReader,
        path: &str,
        available: Option<usize>,
        generation: i64,
    ) -> Result<ConfigHandle, WeightLoadFailure> {
        let config = self.read(resolver, path, generation)?;
        if generation != self.generation {
            config.borrow_mut().free();
            return Err(WeightLoadFailure::Other(format!(
                "weight config owner changed during synchronous source read: {path}"
            )));
        }
        self.owned.push(Rc::clone(&config));
        self.emit(1, &format!("loaded {path}\n"));
        self.require_current(generation, path);
        self.require_current(generation, path);
        let reload = self.reload_characters();
        self.require_current(generation, path);
        if !reload {
            if let Some(slot) = available {
                if self.cached.len() <= slot {
                    self.cached.resize_with(slot + 1, || None);
                }
                self.cached[slot] = Some(Rc::clone(&config));
            }
        }
        Ok(config)
    }

    fn read(
        &mut self,
        resolver: &mut dyn BotScriptReader,
        path: &str,
        generation: i64,
    ) -> Result<ConfigHandle, WeightLoadFailure> {
        let source = resolver.resolve_root(path);
        self.require_current(generation, path);
        let Some(source) = source else {
            self.emit(3, &format!("counldn't load {path}\n"));
            return Err(WeightLoadFailure::Load(format!(
                "could not load weight config {path}"
            )));
        };
        if source.path.is_empty() {
            return Err(WeightLoadFailure::Other(
                "weight config resolver returned an empty canonical path".to_string(),
            ));
        }
        let mut options = PreprocessorOptions::new();
        options.initial_defines = self.initial_defines.clone();
        options.install_builtins = self.install_builtins;
        options.now_unix = self.now_unix;
        let globals = resolver.globals();
        let source_path = source.path.clone();
        let resolve_impl = |request: &IncludeRequest| resolver.resolve(request);
        let bridge = ResolveClosure {
            resolve: &resolve_impl,
        };
        let mut reader =
            match ScriptSourceReader::open_with_globals(source, bridge, options, Some(globals)) {
                Ok(reader) => reader,
                Err(failure) => {
                    return Err(WeightLoadFailure::Other(failure));
                }
            };
        self.require_current(generation, path);
        let allocation = self.heap.borrow_mut().allocate_config();
        let mut config = OwnedWeightConfig::new(
            source_path,
            Rc::clone(&self.heap),
            allocation,
            Vec::new(),
            Some(path),
        );
        let mut parser = WeightParser::new(&mut reader, Rc::clone(&self.heap), &config);
        let outcome = parser.parse();
        let diagnostics = parser.reported();
        config.reported = diagnostics.clone();
        match outcome {
            Ok(()) => {
                self.print_report(&diagnostics);
                reader.dispose();
                Ok(Rc::new(RefCell::new(config)))
            }
            Err(WeightReadFailure::Config(error)) => {
                self.print_report(&diagnostics);
                reader.dispose();
                Err(WeightLoadFailure::Config(error))
            }
            Err(WeightReadFailure::Source(failure)) => {
                self.print_report(&diagnostics);
                reader.dispose();
                Err(WeightLoadFailure::Source(failure))
            }
            Err(WeightReadFailure::Owner(message)) => {
                reader.dispose();
                Err(WeightLoadFailure::Other(message))
            }
        }
    }

    fn print_report(&self, diagnostics: &[ScriptDiagnostic]) {
        for diagnostic in diagnostics {
            self.emit(
                if diagnostic.severity == "warning" {
                    2
                } else {
                    3
                },
                &format!(
                    "file {}, line {}: {}\n",
                    diagnostic.path, diagnostic.line, diagnostic.message
                ),
            );
        }
    }

    /// Stable numeric identity for a configuration, used by
    /// checkpoint/restore (release32 pointer words in the source).
    pub fn reference(&self, config: &ConfigHandle) -> usize {
        Rc::as_ptr(config) as usize
    }

    pub fn resolve(&self, reference: usize) -> Option<ConfigHandle> {
        self.configurations()
            .into_iter()
            .chain(self.owned.iter().cloned())
            .find(|config| Rc::as_ptr(config) as usize == reference)
    }

    pub fn free(&mut self, config: &ConfigHandle) {
        if !self.owned.iter().any(|owned| Rc::ptr_eq(owned, config)) {
            panic!("weight config is not owned by this store");
        }
        if !self.reload_characters() {
            return;
        }
        config.borrow_mut().free();
        self.owned.retain(|owned| !Rc::ptr_eq(owned, config));
    }

    pub fn shutdown(&mut self) {
        self.generation += 1;
        for index in 0..self.max_cached_configs {
            let Some(config) = self.cached.get(index).cloned().flatten() else {
                continue;
            };
            config.borrow_mut().free();
            self.owned.retain(|owned| !Rc::ptr_eq(owned, &config));
            self.cached[index] = None;
        }
        self.cached.clear();
    }

    pub fn memory_capture(&self) -> Result<BotMemoryCapture, String> {
        self.heap.borrow().memory.checkpoint()
    }

    pub fn memory_restore(
        &mut self,
        image: &BotMemoryCheckpoint,
    ) -> Result<BotMemoryRestore, String> {
        self.heap.borrow_mut().memory.restore(image)
    }

    pub fn configurations(&self) -> Vec<ConfigHandle> {
        self.owned.clone()
    }

    pub fn checkpoint(&self, capture: &BotMemoryCapture) -> serde_json::Value {
        let configs: Vec<serde_json::Value> = self
            .owned
            .iter()
            .map(|config| config.borrow().checkpoint(capture))
            .collect();
        let cached: Vec<serde_json::Value> = self
            .cached
            .iter()
            .map(|slot| match slot {
                None => serde_json::Value::Null,
                Some(config) => {
                    let index = self
                        .owned
                        .iter()
                        .position(|entry| Rc::ptr_eq(entry, config))
                        .expect("cached config is owned");
                    serde_json::json!(index)
                }
            })
            .collect();
        serde_json::json!({
            "generation": self.generation,
            "heap": self.heap.borrow().checkpoint(capture),
            "configs": configs,
            "cached": cached,
        })
    }

    pub fn restore(
        &mut self,
        value: &serde_json::Value,
        restore: &BotMemoryRestore,
    ) -> Result<(), String> {
        let reader = SaveReader::with_path(value, "bot.weights");
        let generation = reader
            .field("generation")
            .and_then(|f| f.integer(0))
            .map_err(|e| e.to_string())?;
        let heap_json = reader
            .raw()
            .cloned()
            .and_then(|value| value.get("heap").cloned())
            .ok_or_else(|| "bot.weights: missing heap".to_string())?;
        let saved_configs = reader
            .field("configs")
            .and_then(|f| {
                f.list(|entry| {
                    Ok((
                        entry.field("allocation").and_then(|f| f.integer(0))?,
                        entry.field("path").and_then(|f| f.string())?,
                        entry.field("reported").and_then(|f| {
                            f.list(|diag| {
                                Ok(ScriptDiagnostic {
                                    severity: diag
                                        .field("severity")
                                        .and_then(|f| f.choice(&["warning", "error"]))?,
                                    message: diag.field("message").and_then(|f| f.string())?,
                                    path: diag.field("path").and_then(|f| f.string())?,
                                    line: diag.field("line").and_then(|f| f.integer(0))? as i32,
                                    column: diag.field("column").and_then(|f| f.integer(0))? as i32,
                                })
                            })
                        })?,
                    ))
                })
            })
            .map_err(|e| e.to_string())?;
        let saved_cached = reader
            .field("cached")
            .and_then(|f| f.list(|entry| entry.nullable(|ref_reader| ref_reader.integer(0))))
            .map_err(|e| e.to_string())?;
        if !self.owned.is_empty()
            || !self.cached.is_empty()
            || generation < 0
            || saved_cached.len() > self.max_cached_configs
        {
            return Err("Invalid weight configuration restoration".to_string());
        }
        self.heap.borrow_mut().restore(&heap_json, restore)?;
        let mut configs: Vec<ConfigHandle> = Vec::new();
        for (allocation_ref, path, reported) in saved_configs {
            let allocation = restore.allocation(allocation_ref as usize)?;
            let size = self.heap.borrow().memory.bytes(allocation).len();
            if size != WEIGHT_CONFIG_BYTES {
                return Err("Saved weight configuration allocation size mismatch".to_string());
            }
            let config =
                OwnedWeightConfig::new(path, self.heap.clone(), allocation, reported, None);
            // TS touches `maxInventoryIndex` to validate the image.
            let _ = config.max_inventory_index();
            configs.push(Rc::new(RefCell::new(config)));
        }
        let mut cached: Vec<Option<ConfigHandle>> = Vec::new();
        for reference in saved_cached {
            match reference {
                None => cached.push(None),
                Some(index) => {
                    let config = configs
                        .get(index as usize)
                        .ok_or_else(|| "Saved weight cache reference is missing".to_string())?;
                    cached.push(Some(config.clone()));
                }
            }
        }
        self.owned = configs;
        self.cached = cached;
        self.generation = generation;
        Ok(())
    }
}

struct ResolveClosure<'r> {
    resolve: &'r (dyn Fn(&IncludeRequest) -> Option<ScriptSource> + 'r),
}

impl IncludeResolver for ResolveClosure<'_> {
    fn resolve(&self, request: &IncludeRequest) -> Option<ScriptSource> {
        (self.resolve)(request)
    }
}

struct WeightParser<'a, R: IncludeResolver> {
    reader: &'a mut ScriptSourceReader<'static, R>,
    heap: Rc<RefCell<WeightHeap>>,
    config: &'a OwnedWeightConfig,
    reported: Vec<ScriptDiagnostic>,
}

impl<'a, R: IncludeResolver> WeightParser<'a, R> {
    fn new(
        reader: &'a mut ScriptSourceReader<'static, R>,
        heap: Rc<RefCell<WeightHeap>>,
        config: &'a OwnedWeightConfig,
    ) -> WeightParser<'a, R> {
        WeightParser {
            reader,
            heap,
            config,
            reported: Vec::new(),
        }
    }

    fn reported(&self) -> Vec<ScriptDiagnostic> {
        self.reported.clone()
    }

    fn source_location(&self) -> SourceLocation {
        SourceLocation {
            path: self.reader.current_script_filename(),
            line: self.reader.position().1,
            column: 1,
        }
    }

    fn next_token(&mut self) -> Option<ScriptTokenRecord> {
        match self.reader.next() {
            Ok(next) => next,
            Err(failure) => {
                if self.reader.is_source_failure(&failure) {
                    None
                } else {
                    panic!("{}", failure.diagnostic.message);
                }
            }
        }
    }

    fn fail(&mut self, message: &str, location: SourceLocation) -> WeightReadFailure {
        let diagnostic = ScriptDiagnostic {
            severity: "error".to_string(),
            message: message.to_string(),
            path: location.path.clone(),
            line: location.line,
            column: location.column,
        };
        self.reported.push(diagnostic.clone());
        WeightReadFailure::Config(WeightConfigError {
            diagnostic,
            diagnostics: self.reported.clone(),
        })
    }

    fn warn(&mut self, message: &str, location: SourceLocation) {
        self.reported.push(ScriptDiagnostic {
            severity: "warning".to_string(),
            message: message.to_string(),
            path: location.path.clone(),
            line: location.line,
            column: location.column,
        });
    }

    fn token_location(&self, record: &ScriptTokenRecord) -> SourceLocation {
        SourceLocation {
            path: record.location_path.clone(),
            line: record.location_line,
            column: record.location_column,
        }
    }

    fn expect_any(&mut self) -> Result<ScriptTokenRecord, WeightReadFailure> {
        match self.next_token() {
            Some(token) => Ok(token),
            None => {
                let location = self.source_location();
                Err(self.fail("couldn't read expected token", location))
            }
        }
    }

    fn expect_text(&mut self, text: &str) -> Result<ScriptTokenRecord, WeightReadFailure> {
        match self.next_token() {
            None => {
                let location = self.source_location();
                Err(self.fail(&format!("couldn't find expected {text}"), location))
            }
            Some(record) => {
                if token_text(&record.token) != text {
                    let location = self.token_location(&record);
                    return Err(self.fail(
                        &format!("expected {text}, found {}", token_text(&record.token)),
                        location,
                    ));
                }
                Ok(record)
            }
        }
    }

    fn expect_integer(&mut self) -> Result<ScriptTokenRecord, WeightReadFailure> {
        let record = self.expect_any()?;
        match &record.token {
            ScriptToken::Number { flags, .. } => {
                if flags & crate::legacy_script::lexer::NUMBER_INTEGER == 0 {
                    let location = self.token_location(&record);
                    return Err(self.fail(
                        &format!("expected integer, found {}", token_text(&record.token)),
                        location,
                    ));
                }
                Ok(record)
            }
            _ => {
                let location = self.token_location(&record);
                Err(self.fail(
                    &format!("expected a number, found {}", token_text(&record.token)),
                    location,
                ))
            }
        }
    }

    fn expect_string(&mut self) -> Result<String, WeightReadFailure> {
        let record = self.expect_any()?;
        match &record.token {
            ScriptToken::String { value, .. } | ScriptToken::Literal { value, .. } => {
                Ok(value.clone())
            }
            _ => {
                let location = self.token_location(&record);
                Err(self.fail(
                    &format!("expected a string, found {}", token_text(&record.token)),
                    location,
                ))
            }
        }
    }

    fn value_from_first(
        &mut self,
        mut record: ScriptTokenRecord,
    ) -> Result<f32, WeightReadFailure> {
        if token_text(&record.token) == "-" {
            let location = self.token_location(&record);
            self.warn("negative value set to zero\n", location);
            record = self.expect_any()?;
            if kind_of(&record.token) != NUMBER_KIND {
                let location = self.token_location(&record);
                return Err(self.fail(
                    &format!("expected a number, found {}", token_text(&record.token)),
                    location,
                ));
            }
        }
        let (float_value, location) = match &record.token {
            ScriptToken::Number { float_value, .. } => (*float_value, self.token_location(&record)),
            _ => {
                let location = self.token_location(&record);
                return Err(self.fail(
                    &format!("invalid return value {}\n", token_text(&record.token)),
                    location,
                ));
            }
        };
        if !float_value.is_finite() {
            return Err(self.fail("return value exceeds finite float32 range", location));
        }
        let value = f(float_value) as f32;
        if !value.is_finite() {
            return Err(self.fail("return value exceeds finite float32 range", location));
        }
        Ok(value)
    }

    fn read_value(&mut self) -> Result<f32, WeightReadFailure> {
        let record = self.expect_any()?;
        self.value_from_first(record)
    }

    fn with_separator(
        &self,
        pointer: u32,
        run: impl FnOnce(&mut BotMemory<'static>, BotMemoryAllocation),
    ) {
        let mut heap = self.heap.borrow_mut();
        let allocation = heap.separator_allocation(pointer).unwrap();
        run(heap.memory, allocation);
    }

    fn link_next(&self, parent: u32, child: u32) {
        if parent == 0 {
            return;
        }
        self.with_separator(parent, |memory, allocation| {
            set_u32(memory, allocation, sep::NEXT, child);
        });
    }

    fn parse_return(&mut self, pointer: u32) -> Result<(), WeightReadFailure> {
        let first = self.next_token();
        if let Some(record) = &first {
            if token_text(&record.token) == "balance" {
                self.with_separator(pointer, |memory, allocation| {
                    set_i32(memory, allocation, sep::BALANCED, 1);
                });
                self.expect_text("(")?;
                let weight = self.read_value()?;
                self.expect_text(",")?;
                let min = self.read_value()?;
                self.expect_text(",")?;
                let max = self.read_value()?;
                self.expect_text(")")?;
                self.with_separator(pointer, |memory, allocation| {
                    set_f32(memory, allocation, sep::WEIGHT, weight);
                    set_f32(memory, allocation, sep::MIN, min);
                    set_f32(memory, allocation, sep::MAX, max);
                });
                self.expect_text(";")?;
                return Ok(());
            }
        }
        let next_record = match first {
            None => Some(self.expect_any()?),
            Some(record) => Some(record),
        };
        let weight = match next_record {
            None => unreachable!(),
            Some(record) => self.value_from_first(record)?,
            Some(record) => self.value_from_first(record)?,
        };
        self.with_separator(pointer, |memory, allocation| {
            set_i32(memory, allocation, sep::BALANCED, 0);
            set_f32(memory, allocation, sep::WEIGHT, weight);
            set_f32(memory, allocation, sep::MIN, weight);
            set_f32(memory, allocation, sep::MAX, weight);
        });
        self.expect_text(";")?;
        Ok(())
    }

    fn parse_switch(&mut self, location: SourceLocation) -> Result<u32, WeightReadFailure> {
        self.expect_text("(")?;
        let index_record = self.expect_integer()?;
        let inventory = match index_record.token {
            ScriptToken::Number { integer_value, .. } => integer_value as i32,
            _ => unreachable!(),
        };
        self.expect_text(")")?;
        self.expect_text("{")?;
        let mut first: u32 = 0;
        let mut last: u32 = 0;
        let mut found_default = false;
        let mut label = self.expect_any()?;
        loop {
            let is_default = token_text(&label.token) == "default";
            if !is_default && token_text(&label.token) != "case" {
                free_separators(&mut self.heap.borrow_mut(), first);
                let at = self.token_location(&label);
                return Err(self.fail(&format!("invalid name {}\n", token_text(&label.token)), at));
            }
            let separator = self.heap.borrow_mut().allocate_separator();
            self.with_separator(separator, |memory, allocation| {
                set_i32(memory, allocation, sep::INVENTORY, inventory);
            });
            self.link_next(last, separator);
            if last == 0 {
                first = separator;
            }
            last = separator;
            if is_default {
                if found_default {
                    let at = self.token_location(&label);
                    return Err(self.fail("switch already has a default\n", at));
                }
                self.with_separator(separator, |memory, allocation| {
                    set_i32(memory, allocation, sep::THRESHOLD, MAX_INVENTORY_VALUE);
                });
                found_default = true;
            } else {
                let threshold = self.expect_integer()?;
                let threshold = match threshold.token {
                    ScriptToken::Number { integer_value, .. } => integer_value as i32,
                    _ => unreachable!(),
                };
                self.with_separator(separator, |memory, allocation| {
                    set_i32(memory, allocation, sep::THRESHOLD, threshold);
                });
            }
            self.expect_text(":")?;
            let mut action = self.expect_any()?;
            let mut braced = false;
            if token_text(&action.token) == "{" {
                braced = true;
                action = self.expect_any()?;
            }
            match token_text(&action.token).as_str() {
                "return" => self.parse_return(separator)?,
                "switch" => {
                    let child = self.parse_switch(self.token_location(&action))?;
                    self.with_separator(separator, |memory, allocation| {
                        set_u32(memory, allocation, sep::CHILD, child);
                    });
                }
                _ => {
                    let at = self.token_location(&action);
                    return Err(
                        self.fail(&format!("invalid name {}\n", token_text(&action.token)), at)
                    );
                }
            }
            if braced {
                self.expect_text("}")?;
            }
            label = self.expect_any()?;
            if token_text(&label.token) == "}" {
                break;
            }
        }
        if !found_default {
            self.warn("switch without default\n", location);
            let separator = self.heap.borrow_mut().allocate_separator();
            self.with_separator(separator, |memory, allocation| {
                set_i32(memory, allocation, sep::INVENTORY, inventory);
                set_i32(memory, allocation, sep::THRESHOLD, MAX_INVENTORY_VALUE);
            });
            self.link_next(last, separator);
            if last == 0 {
                first = separator;
            }
        }
        if first == 0 {
            panic!("fuzzy switch did not allocate a separator");
        }
        Ok(first)
    }

    fn parse(&mut self) -> Result<(), WeightReadFailure> {
        loop {
            let Some(token) = self.next_token() else {
                break;
            };
            if token_text(&token.token) != "weight" {
                let at = self.token_location(&token);
                return Err(self.fail(&format!("invalid name {}\n", token_text(&token.token)), at));
            }
            if self.config.weight_count() >= MAX_FUZZY_WEIGHTS {
                let at = self.token_location(&token);
                self.warn("too many fuzzy weights\n", at);
                break;
            }
            let name = self.expect_string()?;
            let weight_index = self.config.weight_count();
            self.config.set_name(weight_index, &name);
            let mut action = self.expect_any()?;
            let mut braced = false;
            if token_text(&action.token) == "{" {
                braced = true;
                action = self.expect_any()?;
            }
            let separators = match token_text(&action.token).as_str() {
                "switch" => self.parse_switch(self.token_location(&action))?,
                "return" => {
                    let separators = self.heap.borrow_mut().allocate_separator();
                    self.with_separator(separators, |memory, allocation| {
                        set_i32(memory, allocation, sep::INVENTORY, 0);
                        set_i32(memory, allocation, sep::THRESHOLD, MAX_INVENTORY_VALUE);
                    });
                    if let Err(failure) = self.parse_return(separators) {
                        match &failure {
                            WeightReadFailure::Config(_) | WeightReadFailure::Source(_) => {
                                self.heap.borrow_mut().free_separator(separators);
                            }
                            WeightReadFailure::Owner(_) => {}
                        }
                        return Err(failure);
                    }
                    separators
                }
                _ => {
                    let at = self.token_location(&action);
                    return Err(
                        self.fail(&format!("invalid name {}\n", token_text(&action.token)), at)
                    );
                }
            };
            self.config.set_separators(weight_index, separators);
            if braced {
                self.expect_text("}")?;
            }
            self.config.set_weight_count(weight_index + 1);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
