// SPDX-License-Identifier: GPL-2.0-or-later
//! Native-primary live bindings: execution of the five live classes.
//! Ports `NativePrimaryCommands`, `NativePrimaryDrop`,
//! `NativePrimaryInventory`, `NativePrimaryPlayer` and
//! `NativePrimaryWeapons` from `src/compat/q2/native-primary-commands.ts`,
//! `native-primary-drop.ts`, `native-primary-inventory.ts`,
//! `native-primary-player.ts`, `native-primary-weapons.ts`, wired through
//! the `bindNativeModEntry` exact-frame gate
//! (`crate::native_mod_entries::bind_native_mod_entry`, the port of
//! `native-mod-entries.ts`).
//!
//! The TS classes close over a `NativePrimaryWeaponHost` (mapped guest
//! memory + `GuestCallRunner` + actor/record mapping). The Rust runner
//! splits those surfaces (`GuestCallbackTable` for entries/observers,
//! `GuestCallRunner` for inline regions, `&mut dyn X87Memory` per call),
//! so this module defines one `NativePrimaryHost` seam with the TS
//! host's exact operations (flat byte offsets, `&self` because guest
//! memory is interior-mutable in every adapter) and implements every
//! class body over it: digest gates, `readItems`, give/giveItem/
//! giveAmmo/drop invokes, named/inventory drop projection, inventory
//! cursor/navigate/evaluate, player spawn/teleport, weapon
//! delay/damage evaluation, and `close()` cleanup in reverse
//! registration order. Entry bindings use the real
//! `bind_native_mod_entry`; inline regions register on a real
//! `GuestCallRunner` and reach guest state through the host seam
//! (the runner's `InlineContinuation` exposes only execute/skip, so
//! register/memory reads inside a region go through the host, which
//! the wiring adapter backs with the live CPU/memory — the same
//! objects TS shares).
//!
//! NEEDS-LIB-REGISTRATION: already registered (`pub mod native_primary_bindings;`).

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use quake_contracts::execution::{
    GuestAddress, GuestCallResult, GuestCallValue, GuestStorage, GuestValueLayout,
};
use quake_contracts::math::Vec3;
use quake_contracts::source_items::{source_item_named, SourceItemMatch, SourceItemNamed};

use crate::abi_plan::{CallAbiKind, GuestCallSignature, I386Call};
use crate::guest_runner::{
    GuestCallRunner, GuestCallbackTable, InlineContinuation, InlineIntercept,
};
use crate::native_mod_entries::{bind_native_mod_entry, NativeModEntryBinding};
use crate::native_primary_profiles::{
    Abi, AmmoGrant, CommandProfile, DropProfile, InventoryProfile,
};
use crate::native_primary_weapon_profile::{Evaluate, Field, Test, WeaponProfile};

/// Actor identity owned by host (`ActorId` in `contracts/identity.ts`).
pub use quake_contracts::identity::ActorId;

/// Guest memory seam for native-primary kernels (item-table reads).
/// Offsets are flat byte offsets in the guest address space.
pub trait GuestMemoryView {
    fn read_u32(&self, base: u64, offset: i64) -> Result<u32, String>;
    fn read_i32(&self, base: u64, offset: i64) -> Result<i32, String>;
    fn read_pointer(&self, base: u64, offset: i64) -> Result<Option<u64>, String>;
    fn write_i32(&mut self, base: u64, offset: i64, value: i32) -> Result<(), String>;
    fn write_pointer(&mut self, base: u64, offset: i64, value: Option<u64>) -> Result<(), String>;
    fn read_classic_string(&self, ptr: Option<u64>) -> Result<String, String>;
    fn copy(&self, base: u64, offset: i64, len: usize) -> Result<Vec<u8>, String>;
    fn write_bytes(&mut self, base: u64, offset: i64, data: &[u8]) -> Result<(), String>;
}

/// One row of the items table (`Item` in native-primary-commands.ts).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceItem {
    pub item: String,
    pub index: usize,
    pub address: u64,
    pub weapon: bool,
    pub ammunition: bool,
    pub icon: String,
    pub ammo: Option<String>,
}

/// Helpers shared by kernel users: address conversion.
pub struct BindingCore<M: GuestMemoryView> {
    pub memory: M,
    pub image_base: u64,
    pub digest_ok: bool,
}

impl<M: GuestMemoryView> BindingCore<M> {
    pub fn at(&self, rva: i64) -> u64 {
        crate::native_primary_reader::native_offset(rva).unwrap_or(0) as u64 + self.image_base
    }
}

fn is_valid_classname(name: &str) -> bool {
    !name.is_empty()
        && name.chars().next().is_some_and(|c| c.is_ascii_lowercase())
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

/// `memory.offset(base, BigInt(offset))`.
fn off(base: u64, offset: i64) -> u64 {
    base.wrapping_add(offset as u64)
}

/// `Math.fround`.
fn fround(value: f64) -> f64 {
    value as f32 as f64
}

// ---------------------------------------------------------------------------
// Host seam (`NativePrimaryWeaponHost` + runner surfaces)
// ---------------------------------------------------------------------------

/// Live host for native-primary classes. All addresses are flat guest
/// byte offsets; `image` is the module base (`host.image`).
pub trait NativePrimaryHost {
    /// `host.memory.module.digest`.
    fn digest(&self) -> &str;
    /// `host.memory.module.id`.
    fn module_id(&self) -> &str;
    /// `host.image` byte offset.
    fn image(&self) -> u64;
    /// `host.memory.pointerBytes` (4 or 8).
    fn pointer_bytes(&self) -> i64;
    /// Address-space tag for constructed `GuestAddress` values.
    fn address_space(&self) -> &str {
        ""
    }
    /// `host.memory.copy(address, byteLength)`.
    fn copy_at(&self, address: u64, len: usize) -> Result<Vec<u8>, String>;
    /// `host.memory.write(address, bytes)`.
    fn write_at(&self, address: u64, bytes: &[u8]) -> Result<(), String>;
    /// `readClassicString(host.memory, ptr)`; `None` reads as `""`.
    fn read_string(&self, ptr: Option<u64>) -> Result<String, String>;
    /// `host.memory.check(address, byteLength, "read")`.
    fn check(&self, _address: u64, _len: usize) -> Result<(), String> {
        Ok(())
    }
    /// `host.memory.allocate({byteLength, alignment, label})`.
    fn allocate(&self, byte_length: usize, alignment: u64, label: &str) -> Result<u64, String>;
    /// `host.memory.unmap(address, byteLength)`.
    fn unmap(&self, address: u64, byte_length: usize) -> Result<(), String>;
    /// `cpu.state.registers.read(name, bits)`.
    fn read_register(&self, name: &str, bits: u32) -> Result<u64, String>;
    /// `cpu.state.registers.write(name, bits, value)`.
    fn write_register(&self, name: &str, bits: u32, value: u64) -> Result<(), String>;
    /// `host.invoke(address, signature, values)`.
    fn invoke(
        &self,
        address: u64,
        signature: &GuestCallSignature,
        values: &[GuestCallValue],
    ) -> Result<GuestCallResult, String>;
    /// `host.record(address).address` as a flat offset.
    fn record_address(&self, address: u64) -> u64;
    /// `host.actor(record)`.
    fn actor_of(&self, record: u64) -> Option<ActorId>;
    /// `host.recordFor(actor)?.address` as a flat offset.
    fn record_for(&self, actor: &ActorId) -> Option<u64>;

    /// `host.memory.offset(host.image, BigInt(offset))`.
    fn at(&self, offset: i64) -> u64 {
        off(self.image(), offset)
    }
    /// `host.memory.pointer(raw)`: zero is null.
    fn pointer_value(&self, raw: u64) -> Option<u64> {
        if raw == 0 {
            None
        } else {
            Some(raw)
        }
    }
    fn read_pointer_at(&self, address: u64) -> Result<Option<u64>, String> {
        let bytes = self.copy_at(address, self.pointer_bytes() as usize)?;
        let raw = if self.pointer_bytes() == 4 {
            u32::from_le_bytes(bytes[..4].try_into().unwrap()) as u64
        } else {
            u64::from_le_bytes(bytes[..8].try_into().unwrap())
        };
        Ok(self.pointer_value(raw))
    }
    fn write_pointer_at(&self, address: u64, value: Option<u64>) -> Result<(), String> {
        let raw = value.unwrap_or(0);
        if self.pointer_bytes() == 4 {
            self.write_at(address, &(raw as u32).to_le_bytes())
        } else {
            self.write_at(address, &raw.to_le_bytes())
        }
    }
    fn read_u32_at(&self, address: u64) -> Result<u32, String> {
        Ok(u32::from_le_bytes(
            self.copy_at(address, 4)?[..4].try_into().unwrap(),
        ))
    }
    fn read_i32_at(&self, address: u64) -> Result<i32, String> {
        Ok(self.read_u32_at(address)? as i32)
    }
    fn write_i32_at(&self, address: u64, value: i32) -> Result<(), String> {
        self.write_at(address, &value.to_le_bytes())
    }
    fn read_i64_at(&self, address: u64) -> Result<i64, String> {
        Ok(i64::from_le_bytes(
            self.copy_at(address, 8)?[..8].try_into().unwrap(),
        ))
    }
    fn read_f32_at(&self, address: u64) -> Result<f32, String> {
        Ok(f32::from_le_bytes(
            self.copy_at(address, 4)?[..4].try_into().unwrap(),
        ))
    }
    fn write_f32_at(&self, address: u64, value: f32) -> Result<(), String> {
        self.write_at(address, &value.to_le_bytes())
    }
    /// Register width for stack/result reads (`pointerBytes === 4 ? 32 : 64`).
    fn register_bits(&self) -> u32 {
        if self.pointer_bytes() == 4 {
            32
        } else {
            64
        }
    }
}

/// `NativeModScalar` read (`readAddress` in native-primary-weapons.ts).
fn read_scalar(host: &dyn NativePrimaryHost, address: u64, encoding: &str) -> Result<f64, String> {
    const MAX_SAFE: i64 = 9_007_199_254_740_991;
    let bytes = |len: usize| host.copy_at(address, len);
    Ok(match encoding {
        "int8" => bytes(1)?[0] as i8 as f64,
        "uint8" => bytes(1)?[0] as f64,
        "int16" => i16::from_le_bytes(bytes(2)?[..2].try_into().unwrap()) as f64,
        "uint16" => u16::from_le_bytes(bytes(2)?[..2].try_into().unwrap()) as f64,
        "int32" => host.read_i32_at(address)? as f64,
        "uint32" => host.read_u32_at(address)? as f64,
        "float32" => host.read_f32_at(address)? as f64,
        "float64" => f64::from_le_bytes(bytes(8)?[..8].try_into().unwrap()),
        "int64" => {
            let value = host.read_i64_at(address)?;
            if !(-MAX_SAFE..=MAX_SAFE).contains(&value) {
                return Err("Native weapon field exceeds exact numeric range".to_string());
            }
            value as f64
        }
        "uint64" => {
            let value = u64::from_le_bytes(bytes(8)?[..8].try_into().unwrap());
            if value > MAX_SAFE as u64 {
                return Err("Native weapon field exceeds exact numeric range".to_string());
            }
            value as f64
        }
        _ => return Err(format!("Unknown native scalar encoding: {encoding}")),
    })
}

/// `NativeModScalar` write (`write` in native-primary-weapons.ts);
/// integer stores wrap like DataView setters, 64-bit stores go
/// through `BigInt(value)` so non-integers fail.
fn write_scalar(
    host: &dyn NativePrimaryHost,
    address: u64,
    encoding: &str,
    value: f64,
) -> Result<(), String> {
    let truncated = value.trunc() as i64;
    match encoding {
        "int8" => host.write_at(address, &(truncated as i8).to_le_bytes()),
        "uint8" => host.write_at(address, &(truncated as u8).to_le_bytes()),
        "int16" => host.write_at(address, &(truncated as i16).to_le_bytes()),
        "uint16" => host.write_at(address, &(truncated as u16).to_le_bytes()),
        "int32" => host.write_at(address, &(truncated as i32).to_le_bytes()),
        "uint32" => host.write_at(address, &(truncated as u32).to_le_bytes()),
        "float32" => host.write_at(address, &(value as f32).to_le_bytes()),
        "float64" => host.write_at(address, &value.to_le_bytes()),
        "int64" => {
            if value.fract() != 0.0 || value < i64::MIN as f64 || value > i64::MAX as f64 {
                return Err("Native weapon field exceeds exact numeric range".to_string());
            }
            host.write_at(address, &(value as i64).to_le_bytes())
        }
        "uint64" => {
            if value.fract() != 0.0 || value < 0.0 || value > u64::MAX as f64 {
                return Err("Native weapon field exceeds exact numeric range".to_string());
            }
            host.write_at(address, &(value as u64).to_le_bytes())
        }
        _ => Err(format!("Unknown native scalar encoding: {encoding}")),
    }
}

/// Inline-region continuation (`GuestInlineContinuation`).
pub trait RegionContinuation {
    fn execute(&mut self) -> Result<(), String>;
    fn skip(&mut self) -> Result<(), String>;
}

struct RunnerContinuation<'a, 'b>(&'a mut InlineContinuation<'b>);

impl RegionContinuation for RunnerContinuation<'_, '_> {
    fn execute(&mut self) -> Result<(), String> {
        self.0.execute()
    }
    fn skip(&mut self) -> Result<(), String> {
        self.0.skip()
    }
}

/// One registered removal; close runs them in reverse order
/// (`CleanupStack.runReverse`).
enum Removal {
    Entry(Rc<RefCell<Option<NativeModEntryBinding>>>),
    Observer(u64, u64),
    Inline(u64),
    Cleanup(Box<dyn FnOnce()>),
}

/// Removal stack shared by all five classes.
pub struct Removals {
    entries: Vec<Removal>,
}

impl Default for Removals {
    fn default() -> Self {
        Self::new()
    }
}

impl Removals {
    pub fn new() -> Self {
        Self {
            entries: Vec::new(),
        }
    }
    pub fn len(&self) -> usize {
        self.entries.len()
    }
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
    /// Retain an entry binding; the returned handle still serves
    /// `original()` (inventory next/previous evaluation).
    pub fn push_entry(
        &mut self,
        binding: NativeModEntryBinding,
    ) -> Rc<RefCell<Option<NativeModEntryBinding>>> {
        let handle = Rc::new(RefCell::new(Some(binding)));
        self.entries.push(Removal::Entry(handle.clone()));
        handle
    }
    pub fn push_observer(&mut self, address: u64, registration: u64) {
        self.entries.push(Removal::Observer(address, registration));
    }
    pub fn push_inline(&mut self, entry: u64) {
        self.entries.push(Removal::Inline(entry));
    }
    pub fn push_cleanup(&mut self, cleanup: Box<dyn FnOnce()>) {
        self.entries.push(Removal::Cleanup(cleanup));
    }
    /// `removals.runReverse()`: unbind entries/observers on `table`,
    /// inline regions on `runner` (required when inline regions were
    /// bound), then plain cleanups, all in reverse order.
    pub fn run_reverse(
        &mut self,
        table: &mut GuestCallbackTable,
        runner: Option<&mut GuestCallRunner>,
    ) {
        let entries = std::mem::take(&mut self.entries);
        let mut runner = runner;
        for removal in entries.into_iter().rev() {
            match removal {
                Removal::Entry(handle) => {
                    if let Some(binding) = handle.borrow_mut().take() {
                        binding.close(table);
                    }
                }
                Removal::Observer(address, registration) => {
                    table.unobserve(address, registration);
                }
                Removal::Inline(entry) => {
                    if let Some(runner) = runner.as_deref_mut() {
                        runner.unbind_inline_region(entry);
                    }
                }
                Removal::Cleanup(cleanup) => cleanup(),
            }
        }
    }
}

/// `host.invoke.bind(host)` as the `Rc` the entry gate closes over.
pub type InvokeFn =
    Rc<dyn Fn(u64, &GuestCallSignature, &[GuestCallValue]) -> Result<GuestCallResult, String>>;
/// `() => cpu.state.registers.read("rsp", ...)` as an `Rc`.
pub type StackFn = Rc<dyn Fn() -> u64>;

pub fn host_invoke(host: Rc<dyn NativePrimaryHost>) -> InvokeFn {
    Rc::new(move |address, signature, values| host.invoke(address, signature, values))
}

pub fn host_stack(host: Rc<dyn NativePrimaryHost>) -> StackFn {
    Rc::new(move || host.read_register("rsp", host.register_bits()).unwrap_or(0))
}

/// Profile `Abi` -> runner `CallAbiKind` (classic PE32 cdecl, retail MS x64).
fn call_abi(abi: &Abi) -> CallAbiKind {
    if abi.pointer_bytes == 4 {
        CallAbiKind::WindowsI386 {
            call: I386Call::Cdecl,
        }
    } else {
        CallAbiKind::WindowsX8664
    }
}

fn layout(storage: GuestStorage) -> GuestValueLayout {
    GuestValueLayout::Scalar { storage }
}

fn signature(
    abi: &Abi,
    parameters: Vec<GuestValueLayout>,
    result: Option<GuestValueLayout>,
) -> GuestCallSignature {
    GuestCallSignature {
        abi: call_abi(abi),
        parameters,
        result,
        variadic: false,
    }
}

fn pointer_arg(host: &dyn NativePrimaryHost, address: Option<u64>) -> GuestCallValue {
    GuestCallValue::Pointer(address.map(|byte_offset| GuestAddress {
        address_space: host.address_space().to_string(),
        byte_offset: byte_offset as i64,
    }))
}

/// Pointer argument byte offset (`value.kind === "pointer"` leg).
fn pointer_offset(value: Option<&GuestCallValue>) -> Option<u64> {
    match value {
        Some(GuestCallValue::Pointer(Some(address))) => Some(address.byte_offset as u64),
        _ => None,
    }
}

/// `host.actor(host.record(value))` for a pointer call value.
fn actor_arg(host: &dyn NativePrimaryHost, value: Option<&GuestCallValue>) -> Option<ActorId> {
    pointer_offset(value).and_then(|address| host.actor_of(host.record_address(address)))
}

fn result_i32(result: &GuestCallResult) -> Option<i32> {
    match result {
        GuestCallResult::Value(GuestCallValue::Int32(value)) => Some(*value),
        _ => None,
    }
}

fn result_pointer(result: &GuestCallResult) -> Option<Option<u64>> {
    match result {
        GuestCallResult::Value(GuestCallValue::Pointer(address)) => {
            Some(address.as_ref().map(|value| value.byte_offset as u64))
        }
        _ => None,
    }
}

/// `record !== null && host.actor(record)?.equals(actor) === true`.
fn host_current(host: &dyn NativePrimaryHost, actor: &ActorId) -> bool {
    match host.record_for(actor) {
        Some(record) => host.actor_of(record).as_ref() == Some(actor),
        None => false,
    }
}

// ---------------------------------------------------------------------------
// NativePrimaryCommands (`native-primary-commands.ts`)
// ---------------------------------------------------------------------------

/// `NativePrimaryCommandHooks`. Category is `"weapons"` or `"ammo"`;
/// the ammo change kind is `is_add` (`"set"` is false).
pub trait CommandHooks {
    fn give(&self, actor: &ActorId, category: &str);
    fn give_item(&self, actor: &ActorId, args: &[String]) -> bool;
    fn give_ammo(&self, actor: &ActorId, item: &str, is_add: bool, amount: i32);
    /// `{item, ammo} | null`; ammo is range-checked as an int32 number.
    fn drop(&self, actor: &ActorId) -> Option<DropChoice>;
}

/// Death-drop projection returned by `hooks.drop`.
#[derive(Clone, Debug, PartialEq)]
pub struct DropChoice {
    pub item: Option<String>,
    pub ammo: f64,
}

struct CommandsShared {
    profile: CommandProfile,
    items: Vec<SourceItem>,
    giving: RefCell<Vec<Option<ActorId>>>,
    dropping: RefCell<Vec<Option<ActorId>>>,
    closed: Cell<bool>,
}

impl CommandsShared {
    fn current(&self, host: &dyn NativePrimaryHost, actor: &ActorId) -> bool {
        !self.closed.get() && host_current(host, actor)
    }
    fn source_item(&self, item: &str) -> Option<&SourceItem> {
        self.items.iter().find(|row| row.item == item)
    }
}

/// Item-table core shared by the kernel view and the live host.
/// `label` is read from `ammo.label`, the weapon ammo name from
/// `ammo.offset`, and the index form from `ammo_index_offset`.
#[allow(clippy::too_many_arguments)]
fn read_items_core(
    image_base: u64,
    profile: &CommandProfile,
    read_pointer: &dyn Fn(u64, i64) -> Result<Option<u64>, String>,
    read_u32: &dyn Fn(u64, i64) -> Result<u32, String>,
    read_i32: &dyn Fn(u64, i64) -> Result<i32, String>,
    read_string: &dyn Fn(Option<u64>) -> Result<String, String>,
) -> Result<Vec<SourceItem>, String> {
    let table = &profile.items;
    struct Row {
        item: Option<String>,
        index: usize,
        address: u64,
        weapon: bool,
        ammunition: bool,
        icon: String,
        label: String,
    }
    let mut source = Vec::new();
    for index in 0..table.count as usize {
        let address = off(image_base, table.table + index as i64 * table.stride);
        let classname = read_string(read_pointer(address, table.classname)?)?;
        let item = if is_valid_classname(&classname) {
            Some(format!("q2:{classname}"))
        } else {
            None
        };
        let flags = read_u32(address, table.flags)?;
        let label = match table.ammo_name {
            Some((_, label_offset)) => read_string(read_pointer(address, label_offset)?)?,
            None => String::new(),
        };
        source.push(Row {
            item,
            index,
            address,
            weapon: flags & table.weapon_flag as u32 != 0,
            ammunition: flags & table.ammunition_flag as u32 != 0,
            icon: read_string(read_pointer(address, table.icon)?)?,
            label,
        });
    }
    let mut seen = HashSet::new();
    let mut result = Vec::new();
    for row in &source {
        let Some(item) = &row.item else {
            if row.weapon {
                return Err("Original weapon has no qualified classname".to_string());
            }
            continue;
        };
        if !seen.insert(item.clone()) {
            return Err("Original item table has duplicate classnames".to_string());
        }
        let ammo = if row.weapon {
            if let Some((ammo_offset, _)) = table.ammo_name {
                let name = read_string(read_pointer(row.address, ammo_offset)?)?;
                if name.is_empty() {
                    None
                } else {
                    let lower = name.to_lowercase();
                    match source
                        .iter()
                        .find(|candidate| candidate.label.to_lowercase() == lower)
                    {
                        Some(found) => match &found.item {
                            Some(item) => Some(item.clone()),
                            None => {
                                return Err(
                                    "Original weapon ammo name has no source item".to_string()
                                )
                            }
                        },
                        None => {
                            return Err("Original weapon ammo name has no source item".to_string())
                        }
                    }
                }
            } else if let Some(index_offset) = table.ammo_index_offset {
                let index = read_i32(row.address, index_offset)?;
                if index == 0 {
                    None
                } else {
                    match usize::try_from(index)
                        .ok()
                        .and_then(|index| source.get(index))
                    {
                        Some(found) => match &found.item {
                            Some(item) => Some(item.clone()),
                            None => {
                                return Err(
                                    "Original weapon ammo index has no source item".to_string()
                                )
                            }
                        },
                        None => {
                            return Err("Original weapon ammo index has no source item".to_string())
                        }
                    }
                }
            } else {
                None
            }
        } else {
            None
        };
        result.push(SourceItem {
            item: item.clone(),
            index: row.index,
            address: row.address,
            weapon: row.weapon,
            ammunition: row.ammunition,
            icon: row.icon.clone(),
            ammo,
        });
    }
    Ok(result)
}

/// `imported` + `arguments` in native-primary-commands.ts: argc/argv
/// through the give profile's import slots.
fn command_arguments(
    host: &dyn NativePrimaryHost,
    profile: &CommandProfile,
) -> Result<Vec<String>, String> {
    let imported = |offset: i64,
                    parameters: Vec<GuestValueLayout>,
                    result: GuestValueLayout,
                    values: &[GuestCallValue]|
     -> Result<GuestCallResult, String> {
        let address = host
            .read_pointer_at(host.at(offset))?
            .ok_or_else(|| "Original command import is null".to_string())?;
        host.invoke(
            address,
            &signature(&profile.abi, parameters, Some(result)),
            values,
        )
    };
    let count = imported(profile.give.argc, vec![], layout(GuestStorage::Int32), &[])?;
    let count = match result_i32(&count) {
        Some(value) if (0..=1024).contains(&value) => value,
        _ => return Err("Original command argc is invalid".to_string()),
    };
    let mut args = Vec::new();
    for index in 0..(count - 1).max(0) {
        let value = imported(
            profile.give.argv,
            vec![layout(GuestStorage::Int32)],
            layout(GuestStorage::Pointer),
            &[GuestCallValue::Int32(index + 1)],
        )?;
        let pointer = match result_pointer(&value) {
            Some(Some(address)) => Some(address),
            _ => return Err("Original command argv is null".to_string()),
        };
        args.push(host.read_string(pointer)?);
    }
    Ok(args)
}

/// `NativePrimaryCommands` live class: item table, give/drop entry
/// frames, category observers, and the unknown/ammo/eligibility
/// inline legs.
pub struct NativePrimaryCommandsLive {
    pub profile: CommandProfile,
    pub items: Vec<SourceItem>,
    shared: Rc<CommandsShared>,
    host: Option<Rc<dyn NativePrimaryHost>>,
    hooks: Option<Rc<dyn CommandHooks>>,
    removals: Removals,
}

impl NativePrimaryCommandsLive {
    /// `readItems` over the kernel memory view.
    pub fn read_items<M: GuestMemoryView>(
        memory: &M,
        image_base: u64,
        profile: &CommandProfile,
    ) -> Result<Vec<SourceItem>, String> {
        read_items_core(
            image_base,
            profile,
            &|base, offset| memory.read_pointer(base, offset),
            &|base, offset| memory.read_u32(base, offset),
            &|base, offset| memory.read_i32(base, offset),
            &|ptr| memory.read_classic_string(ptr),
        )
    }

    /// `readItems` over the live host.
    pub fn read_items_host(
        host: &dyn NativePrimaryHost,
        profile: &CommandProfile,
    ) -> Result<Vec<SourceItem>, String> {
        read_items_core(
            host.image(),
            profile,
            &|base, offset| host.read_pointer_at(off(base, offset)),
            &|base, offset| host.read_u32_at(off(base, offset)),
            &|base, offset| host.read_i32_at(off(base, offset)),
            &|ptr| host.read_string(ptr),
        )
    }

    /// Kernel construction (no live host bound).
    pub fn new_with_items(profile: CommandProfile, items: Vec<SourceItem>) -> Self {
        let shared = Rc::new(CommandsShared {
            profile: profile.clone(),
            items: items.clone(),
            giving: RefCell::new(Vec::new()),
            dropping: RefCell::new(Vec::new()),
            closed: Cell::new(false),
        });
        Self {
            profile,
            items,
            shared,
            host: None,
            hooks: None,
            removals: Removals::new(),
        }
    }

    /// TS constructor head: digest gate, then `readItems()`.
    /// Call `bind_all` to register entries/observers/inline regions.
    pub fn new(
        host: Rc<dyn NativePrimaryHost>,
        profile: CommandProfile,
        hooks: Rc<dyn CommandHooks>,
    ) -> Result<Self, String> {
        if host.digest() != profile.digest {
            return Err("Native command profile belongs to another artifact".to_string());
        }
        let items = Self::read_items_host(&*host, &profile)?;
        let shared = Rc::new(CommandsShared {
            profile: profile.clone(),
            items: items.clone(),
            giving: RefCell::new(Vec::new()),
            dropping: RefCell::new(Vec::new()),
            closed: Cell::new(false),
        });
        Ok(Self {
            profile,
            items,
            shared,
            host: Some(host),
            hooks: Some(hooks),
            removals: Removals::new(),
        })
    }

    fn live(&self) -> Result<(Rc<dyn NativePrimaryHost>, Rc<dyn CommandHooks>), String> {
        match (&self.host, &self.hooks) {
            (Some(host), Some(hooks)) => Ok((host.clone(), hooks.clone())),
            _ => Err("Native primary commands have no live host".to_string()),
        }
    }

    /// TS constructor body: give/drop entry gates, weapons/ammo
    /// observers, and the unknown/ammo-grant/drop-eligibility inline
    /// regions. On any failure everything bound so far is closed.
    pub fn bind_all(
        &mut self,
        table: &mut GuestCallbackTable,
        runner: &mut GuestCallRunner,
        invoke: InvokeFn,
        stack: StackFn,
    ) -> Result<(), String> {
        let result = self.bind_inner(table, runner, invoke, stack);
        if result.is_err() {
            self.close(table, Some(runner));
        }
        result
    }

    fn bind_inner(
        &mut self,
        table: &mut GuestCallbackTable,
        runner: &mut GuestCallRunner,
        invoke: InvokeFn,
        stack: StackFn,
    ) -> Result<(), String> {
        let (host, hooks) = self.live()?;
        let profile = self.profile.clone();
        let entry_signature = signature(&profile.abi, vec![layout(GuestStorage::Pointer)], None);
        for (name, entry, is_give) in [
            ("give", profile.give.entry, true),
            ("drop", profile.drop_entry, false),
        ] {
            let shared = self.shared.clone();
            let entry_host = host.clone();
            let execute: Rc<
                dyn Fn(
                    &[GuestCallValue],
                    &dyn Fn(&[GuestCallValue]) -> Result<GuestCallResult, String>,
                ) -> Result<GuestCallResult, String>,
            > = Rc::new(move |values, original| {
                let actor = actor_arg(&*entry_host, values.first());
                if is_give {
                    shared.giving.borrow_mut().push(actor);
                } else {
                    shared.dropping.borrow_mut().push(actor);
                }
                let result = original(values);
                if is_give {
                    shared.giving.borrow_mut().pop();
                } else {
                    shared.dropping.borrow_mut().pop();
                }
                result
            });
            let binding = bind_native_mod_entry(
                table,
                host.at(entry),
                format!("{}:primary-{name}", host.module_id()),
                entry_signature.clone(),
                invoke.clone(),
                stack.clone(),
                execute,
                Rc::new(|| true),
            )?;
            self.removals.push_entry(binding);
        }
        for category in ["weapons", "ammo"] {
            let shared = self.shared.clone();
            let observe_host = host.clone();
            let observe_hooks = hooks.clone();
            let registration = table.observe_entry(
                host.at(if category == "weapons" {
                    profile.give.weapons
                } else {
                    profile.give.ammo
                }),
                Rc::new(move || {
                    let actor = shared.giving.borrow().last().cloned().flatten();
                    if let Some(actor) = actor {
                        if shared.current(&*observe_host, &actor) {
                            observe_hooks.give(&actor, category);
                        }
                    }
                }),
            );
            self.removals.push_observer(
                host.at(if category == "weapons" {
                    profile.give.weapons
                } else {
                    profile.give.ammo
                }),
                registration,
            );
        }
        let abi = call_abi(&profile.abi);
        {
            let shared = self.shared.clone();
            let region_host = host.clone();
            let region_hooks = hooks.clone();
            let intercept: InlineIntercept =
                Rc::new(move |continuation: &mut InlineContinuation<'_>| {
                    Self::give_unknown(
                        &shared,
                        &*region_host,
                        &*region_hooks,
                        &mut RunnerContinuation(continuation),
                    )
                });
            runner.bind_inline_region(
                host.at(profile.give.unknown.entry),
                host.at(profile.give.unknown.join),
                abi,
                intercept,
                Rc::new(|| true),
            )?;
            self.removals
                .push_inline(host.at(profile.give.unknown.entry));
        }
        for region in &profile.give.ammo_grants {
            let region = *region;
            let shared = self.shared.clone();
            let region_host = host.clone();
            let region_hooks = hooks.clone();
            let intercept: InlineIntercept =
                Rc::new(move |continuation: &mut InlineContinuation<'_>| {
                    Self::ammo_grant(
                        &shared,
                        &*region_host,
                        &*region_hooks,
                        &region,
                        &mut RunnerContinuation(continuation),
                    )
                });
            runner.bind_inline_region(
                host.at(region.entry),
                host.at(region.join),
                abi,
                intercept,
                Rc::new(|| true),
            )?;
            self.removals.push_inline(host.at(region.entry));
        }
        {
            let shared = self.shared.clone();
            let region_host = host.clone();
            let region_hooks = hooks.clone();
            let intercept: InlineIntercept =
                Rc::new(move |continuation: &mut InlineContinuation<'_>| {
                    Self::drop_eligibility(
                        &shared,
                        &*region_host,
                        &*region_hooks,
                        &mut RunnerContinuation(continuation),
                    )
                });
            runner.bind_inline_region(
                host.at(profile.drop_eligibility.entry),
                host.at(profile.drop_eligibility.join),
                abi,
                intercept,
                Rc::new(|| true),
            )?;
            self.removals
                .push_inline(host.at(profile.drop_eligibility.entry));
        }
        Ok(())
    }

    /// Unknown-item leg of `Cmd_Give_f`: a handled `giveItem` skips
    /// the original unknown-item path.
    fn give_unknown(
        shared: &CommandsShared,
        host: &dyn NativePrimaryHost,
        hooks: &dyn CommandHooks,
        continuation: &mut dyn RegionContinuation,
    ) -> Result<(), String> {
        let actor = shared.giving.borrow().last().cloned().flatten();
        match actor {
            Some(actor)
                if shared.current(host, &actor)
                    && hooks.give_item(&actor, &command_arguments(host, &shared.profile)?) =>
            {
                continuation.skip()
            }
            _ => continuation.execute(),
        }
    }

    /// One ammo-grant region: observe the inventory counter around
    /// the original grant and report set/add amounts.
    fn ammo_grant(
        shared: &CommandsShared,
        host: &dyn NativePrimaryHost,
        hooks: &dyn CommandHooks,
        region: &AmmoGrant,
        continuation: &mut dyn RegionContinuation,
    ) -> Result<(), String> {
        let actor = shared.giving.borrow().last().cloned().flatten();
        let Some(actor) = actor.filter(|actor| shared.current(host, actor)) else {
            return continuation.execute();
        };
        let descriptor = host.read_register(region.descriptor, host.register_bits())?;
        let item = shared
            .items
            .iter()
            .find(|row| row.address == descriptor)
            .cloned();
        let record = host.record_for(&actor);
        let (Some(item), Some(record)) = (item, record) else {
            return Err("Original ammo command lacks its source item".to_string());
        };
        let profile = &shared.profile;
        let client = host
            .read_pointer_at(off(record, profile.client.pointer))?
            .ok_or_else(|| "Original ammo command lost its client".to_string())?;
        let address = off(client, profile.client.inventory + item.index as i64 * 4);
        let before = host.read_i32_at(address)?;
        let result = continuation.execute();
        if result.is_ok() && shared.current(host, &actor) {
            let after = host.read_i32_at(address)?;
            let amount = if region.is_add {
                after.wrapping_sub(before)
            } else {
                after
            };
            hooks.give_ammo(&actor, &item.item, region.is_add, amount);
        }
        result
    }

    /// Death-drop eligibility leg: project weapon/ammoIndex/
    /// inventory for the original decision, then restore in reverse.
    fn drop_eligibility(
        shared: &CommandsShared,
        host: &dyn NativePrimaryHost,
        hooks: &dyn CommandHooks,
        continuation: &mut dyn RegionContinuation,
    ) -> Result<(), String> {
        let actor = shared.dropping.borrow().last().cloned().flatten();
        let projection = match &actor {
            Some(actor) if shared.current(host, actor) => hooks.drop(actor),
            _ => None,
        };
        let (Some(actor), Some(projection)) = (actor, projection) else {
            return continuation.execute();
        };
        let profile = &shared.profile;
        let record = host
            .record_for(&actor)
            .ok_or_else(|| "Original death drop lost its actor".to_string())?;
        let client = host
            .read_pointer_at(off(record, profile.client.pointer))?
            .ok_or_else(|| "Original death drop lost its client".to_string())?;
        // `item === undefined` (named but not a source weapon) fails;
        // `item === null` (no item) projects a null weapon.
        let item: Option<Option<SourceItem>> = match &projection.item {
            None => Some(None),
            Some(name) => shared
                .items
                .iter()
                .find(|row| &row.item == name && row.weapon)
                .cloned()
                .map(Some),
        };
        let ammo_valid = projection.ammo.fract() == 0.0
            && projection.ammo >= i32::MIN as f64
            && projection.ammo <= i32::MAX as f64;
        let Some(item) = item.filter(|_| ammo_valid) else {
            return Err(
                "Selected death drop lacks an original weapon or int32 ammunition".to_string(),
            );
        };
        let ammo = item
            .as_ref()
            .and_then(|item| item.ammo.as_ref())
            .and_then(|ammo| shared.source_item(ammo))
            .cloned();
        let weapon = off(client, profile.client.weapon);
        let mut words: Vec<(u64, i32)> = Vec::new();
        if let Some(ammo_index) = profile.client.ammo_index {
            words.push((
                off(client, ammo_index),
                ammo.as_ref().map_or(0, |row| row.index as i32),
            ));
        }
        if let Some(ammo) = &ammo {
            words.push((
                off(client, profile.client.inventory + ammo.index as i64 * 4),
                projection.ammo as i32,
            ));
        }
        let mut saved: Vec<(u64, Vec<u8>)> =
            vec![(weapon, host.copy_at(weapon, host.pointer_bytes() as usize)?)];
        for (address, _) in &words {
            saved.push((*address, host.copy_at(*address, 4)?));
        }
        let run = (|| -> Result<(), String> {
            host.write_pointer_at(weapon, item.as_ref().map(|row| row.address))?;
            for (address, value) in &words {
                host.write_i32_at(*address, *value)?;
            }
            continuation.execute()
        })();
        if shared.current(host, &actor) && host.record_for(&actor) == Some(record) {
            for (address, bytes) in saved.iter().rev() {
                host.write_at(*address, bytes)?;
            }
        }
        run
    }

    /// Live-host form of [`Self::give_unknown`] for direct wiring.
    pub fn on_give_unknown(&self, continuation: &mut dyn RegionContinuation) -> Result<(), String> {
        let (host, hooks) = self.live()?;
        Self::give_unknown(&self.shared, &*host, &*hooks, continuation)
    }

    /// Live-host form of one ammo-grant region for direct wiring.
    pub fn on_ammo_grant(
        &self,
        region: &AmmoGrant,
        continuation: &mut dyn RegionContinuation,
    ) -> Result<(), String> {
        let (host, hooks) = self.live()?;
        Self::ammo_grant(&self.shared, &*host, &*hooks, region, continuation)
    }

    /// Live-host form of the drop-eligibility region for direct wiring.
    pub fn on_drop_eligibility(
        &self,
        continuation: &mut dyn RegionContinuation,
    ) -> Result<(), String> {
        let (host, hooks) = self.live()?;
        Self::drop_eligibility(&self.shared, &*host, &*hooks, continuation)
    }

    /// `sourceItem`.
    pub fn source_item(&self, item: &str) -> Option<&SourceItem> {
        self.items.iter().find(|row| row.item == item)
    }

    /// `itemAt` (flat-offset form).
    pub fn item_at(&self, address: u64) -> Option<&SourceItem> {
        self.items.iter().find(|row| row.address == address)
    }

    /// `itemAt` returning the canonical item id.
    pub fn item_id_at(&self, address: u64) -> Option<String> {
        self.item_at(address).map(|row| row.item.clone())
    }

    pub fn inventory_slots(&self) -> Vec<(String, usize, bool, bool, String)> {
        self.items
            .iter()
            .map(|row| {
                (
                    row.item.clone(),
                    row.index,
                    row.weapon,
                    row.ammunition,
                    row.icon.clone(),
                )
            })
            .collect()
    }

    pub fn weapons(&self) -> Vec<(String, Option<String>)> {
        self.items
            .iter()
            .filter(|row| row.weapon)
            .map(|row| (row.item.clone(), row.ammo.clone()))
            .collect()
    }

    /// `arguments()`: original command argv (without argv[0]).
    pub fn arguments(&self) -> Result<Vec<String>, String> {
        let (host, _) = self.live()?;
        command_arguments(&*host, &self.profile)
    }

    /// `withWeapon`: run with the client's weapon descriptor
    /// temporarily projected to `item` (null runs unprojected).
    pub fn with_weapon<R>(
        &self,
        actor: &ActorId,
        item: Option<&str>,
        run: impl FnOnce(&dyn NativePrimaryHost) -> Result<R, String>,
    ) -> Result<R, String> {
        let (host, _) = self.live()?;
        if !self.shared.current(&*host, actor) {
            return Err("Original weapon projection lost its actor".to_string());
        }
        let Some(item) = item else {
            return run(&*host);
        };
        let descriptor = self
            .items
            .iter()
            .find(|row| row.item == item && row.weapon)
            .cloned();
        let record = host.record_for(actor);
        let (Some(descriptor), Some(record)) = (descriptor, record) else {
            return Err("Selected weapon has no original descriptor".to_string());
        };
        let client = host
            .read_pointer_at(off(record, self.profile.client.pointer))?
            .ok_or_else(|| "Original weapon projection lost its client".to_string())?;
        let address = off(client, self.profile.client.weapon);
        let previous = host.read_pointer_at(address)?;
        let result = (|| -> Result<R, String> {
            host.write_pointer_at(address, Some(descriptor.address))?;
            run(&*host)
        })();
        if self.shared.current(&*host, actor) && host.record_for(actor) == Some(record) {
            host.write_pointer_at(address, previous)?;
        }
        result
    }

    /// Whether `actor` is the current live actor (`current`).
    pub fn current(&self, actor: &ActorId) -> bool {
        match &self.host {
            Some(host) => self.shared.current(&**host, actor),
            None => false,
        }
    }

    pub fn is_closed(&self) -> bool {
        self.shared.closed.get()
    }

    /// `close()`: idempotent; runs removals in reverse order.
    pub fn close(&mut self, table: &mut GuestCallbackTable, runner: Option<&mut GuestCallRunner>) {
        if self.shared.closed.get() {
            return;
        }
        self.shared.closed.set(true);
        self.removals.run_reverse(table, runner);
    }
}

/// Give/drop pure kernels retained for direct projection checks.
pub mod give_drop {
    use super::*;

    pub struct GiveState {
        pub actor: Option<ActorId>,
    }

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct AmmoGrantOutcome {
        pub item: String,
        pub kind_is_add: bool,
        pub amount: i32,
    }

    /// `give` weapons/ammo hooks: pure categories gated by current actor.
    pub fn give_category(current: bool, actor: Option<ActorId>) -> Option<ActorId> {
        if current {
            actor
        } else {
            None
        }
    }

    /// Ammo grant amount: `set` observes after, `add` observes delta.
    pub fn ammo_amount(kind_is_add: bool, before: i32, after: i32) -> i32 {
        if kind_is_add {
            after.wrapping_sub(before)
        } else {
            after
        }
    }

    /// Drop projection words (client-relative offsets): the optional
    /// ammoIndex word, then the ammo inventory word.
    pub fn drop_words(
        profile: &CommandProfile,
        item: Option<&SourceItem>,
        ammo: Option<&SourceItem>,
        ammo_count: i32,
    ) -> Result<Vec<(i64, i32)>, String> {
        let _ = item;
        let mut words = Vec::new();
        if let Some(index) = profile.client.ammo_index {
            words.push((index, ammo.map_or(0, |row| row.index as i32)));
        }
        if let Some(ammo) = ammo {
            words.push((profile.client.inventory + ammo.index as i64 * 4, ammo_count));
        }
        Ok(words)
    }

    /// Validate drop projection ammo int32 range.
    pub fn validate_ammo(ammo: i32) -> Result<i32, String> {
        Ok(ammo)
    }

    /// `withWeapon` descriptor selection.
    pub fn select_weapon<'a>(
        items: &'a [SourceItem],
        item: &str,
        is_weapon: bool,
    ) -> Option<&'a SourceItem> {
        if !is_weapon {
            return None;
        }
        items.iter().find(|row| row.item == item && row.weapon)
    }
}

// ---------------------------------------------------------------------------
// NativePrimaryInventory (`native-primary-inventory.ts`)
// ---------------------------------------------------------------------------

/// `NativeInventoryPresentation` (source + weapon/icon leg).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InventoryPresentation {
    Weapon {
        source: String,
        weapon: String,
    },
    Ammunition {
        source: String,
        weapon: String,
    },
    Item {
        source: String,
        icon: Option<String>,
    },
}

/// `NativeInventoryRow`.
#[derive(Clone, Debug, PartialEq)]
pub struct InventoryRow {
    pub presentation: Option<InventoryPresentation>,
    pub item: String,
    pub label: String,
    pub count: i32,
    pub source_index: i32,
    pub selected: bool,
    pub presence_only: bool,
}

impl SourceItemNamed for InventoryRow {
    fn item_id(&self) -> &str {
        &self.item
    }
    fn label(&self) -> &str {
        &self.label
    }
}

/// `NativeInventoryReadout`.
#[derive(Clone, Debug, PartialEq)]
pub struct InventoryReadout {
    pub presentation: Option<InventoryPresentation>,
    pub items: Vec<(String, String, i32)>,
    pub selected: Option<String>,
}

/// Inventory hooks (`rows`/`use`/`descriptor`/`itemAt`/`print`).
pub trait InventoryHooks {
    fn rows(&self, actor: &ActorId) -> Option<Vec<InventoryRow>>;
    fn use_item(&self, actor: &ActorId, item: &str);
    fn descriptor(&self, index: i32) -> u64;
    fn item_at(&self, address: u64) -> Option<String>;
    fn print(&self, actor: &ActorId, text: &str);
}

struct InventoryFrame {
    actor: Option<ActorId>,
    flags: i32,
    named: bool,
    row: Option<InventoryRow>,
    /// `(actor, address, count)` single-counter restore.
    restore: Option<(ActorId, u64, i32)>,
}

struct InventoryShared {
    profile: InventoryProfile,
    selected: RefCell<HashMap<ActorId, (String, i32)>>,
    frames: RefCell<Vec<InventoryFrame>>,
    evaluating: Cell<i32>,
    closed: Cell<bool>,
    next: RefCell<Option<Rc<RefCell<Option<NativeModEntryBinding>>>>>,
    previous: RefCell<Option<Rc<RefCell<Option<NativeModEntryBinding>>>>>,
}

impl InventoryShared {
    fn current(&self, host: &dyn NativePrimaryHost, actor: &ActorId) -> bool {
        !self.closed.get() && host_current(host, actor)
    }

    fn client(&self, host: &dyn NativePrimaryHost, actor: &ActorId) -> Result<u64, String> {
        let record = host.record_for(actor);
        let client = match record {
            Some(record) => host.read_pointer_at(off(record, self.profile.client))?,
            None => None,
        };
        client.ok_or_else(|| "Native inventory actor has no source client".to_string())
    }

    /// `sourceCount`.
    fn source_count(row: &InventoryRow) -> i32 {
        if row.presence_only {
            if row.count == 0 {
                0
            } else {
                1
            }
        } else {
            row.count
        }
    }

    fn run_frame_restore(&self, host: &dyn NativePrimaryHost) {
        let restore = self
            .frames
            .borrow_mut()
            .last_mut()
            .and_then(|frame| frame.restore.take());
        if let Some((actor, address, count)) = restore {
            if self.current(host, &actor) {
                let _ = host.write_i32_at(address, count);
            }
        }
    }

    /// `cursor`.
    fn cursor(
        &self,
        host: &dyn NativePrimaryHost,
        actor: &ActorId,
        rows: &[InventoryRow],
    ) -> Result<Option<InventoryRow>, String> {
        let client = self.client(host, actor)?;
        let index = host.read_i32_at(off(client, self.profile.cursor))?;
        let selected = self.selected.borrow().get(actor).cloned();
        if let Some((item, selected_index)) = selected {
            if selected_index == index {
                if let Some(row) = rows.iter().find(|row| row.item == item) {
                    return Ok(Some(row.clone()));
                }
                self.selected.borrow_mut().remove(actor);
                host.write_i32_at(off(client, self.profile.cursor), self.profile.empty as i32)?;
                return Ok(None);
            }
        }
        self.selected.borrow_mut().remove(actor);
        Ok(rows
            .iter()
            .find(|row| !row.selected && row.source_index == index)
            .cloned())
    }

    /// `navigate`: walk rows once from the cursor, evaluating each
    /// candidate through the original scanner.
    fn navigate(
        &self,
        host: &dyn NativePrimaryHost,
        actor: &ActorId,
        rows: &[InventoryRow],
        direction: i32,
        flags: i32,
    ) -> Result<(), String> {
        let chosen = self.cursor(host, actor, rows)?;
        let start: i64 = match &chosen {
            None => {
                if direction > 0 {
                    -1
                } else {
                    0
                }
            }
            Some(chosen) => rows
                .iter()
                .position(|row| row.item == chosen.item && row.source_index == chosen.source_index)
                .map(|index| index as i64)
                .unwrap_or(-1),
        };
        let count = rows.len() as i64;
        let mut refused: HashMap<i32, HashSet<i32>> = HashMap::new();
        for step in 1..=count {
            let wrapped = ((start + direction as i64 * step) % count + count) % count;
            let row = rows
                .get(wrapped as usize)
                .ok_or_else(|| "Native inventory traversal lost its row".to_string())?;
            let source_count = Self::source_count(row);
            if row.count == 0
                || refused
                    .get(&row.source_index)
                    .is_some_and(|set| set.contains(&source_count))
            {
                continue;
            }
            if self.evaluate(host, actor, row, direction, flags)? {
                self.selected
                    .borrow_mut()
                    .insert(actor.clone(), (row.item.clone(), row.source_index));
                return Ok(());
            }
            refused
                .entry(row.source_index)
                .or_default()
                .insert(source_count);
        }
        let client = self.client(host, actor)?;
        host.write_i32_at(off(client, self.profile.cursor), self.profile.empty as i32)?;
        self.selected.borrow_mut().remove(actor);
        Ok(())
    }

    /// `evaluate`: project a single-count inventory, run the
    /// original next/previous entry, accept iff it selects the row.
    fn evaluate(
        &self,
        host: &dyn NativePrimaryHost,
        actor: &ActorId,
        row: &InventoryRow,
        direction: i32,
        flags: i32,
    ) -> Result<bool, String> {
        let client = self.client(host, actor)?;
        let record = host.record_for(actor);
        if record.is_none()
            || row.source_index <= 0
            || i64::from(row.source_index) >= self.profile.count
        {
            return Err("Canonical inventory row has no valid original item slot".to_string());
        }
        let record = record.unwrap();
        let inventory = off(client, self.profile.inventory);
        let saved_inventory = host.copy_at(inventory, (self.profile.count * 4) as usize)?;
        let mut saved_selection: Vec<(u64, Vec<u8>)> = Vec::new();
        for (offset, bytes) in &self.profile.selection_writes {
            let address = off(client, *offset);
            saved_selection.push((address, host.copy_at(address, *bytes as usize)?));
        }
        self.evaluating.set(self.evaluating.get() + 1);
        let run = (|| -> Result<bool, String> {
            host.write_at(inventory, &vec![0u8; saved_inventory.len()])?;
            host.write_i32_at(
                off(inventory, i64::from(row.source_index) * 4),
                Self::source_count(row),
            )?;
            host.write_i32_at(off(client, self.profile.cursor), 0)?;
            let mut values = vec![
                pointer_arg(host, Some(record)),
                GuestCallValue::Int32(flags),
            ];
            // The Rust inventory profile drops `next.menuArgument`;
            // it is true exactly for the 64-bit retail profile.
            if direction > 0 && self.profile.abi.is_64 {
                values.push(GuestCallValue::Uint32(0));
            }
            let binding = if direction > 0 {
                self.next.borrow().clone()
            } else {
                self.previous.borrow().clone()
            };
            let binding = binding
                .ok_or_else(|| "Native inventory evaluation has no bound entry".to_string())?;
            let borrowed = binding.borrow();
            let binding = borrowed
                .as_ref()
                .ok_or_else(|| "Native inventory evaluation has no bound entry".to_string())?;
            binding.original(&values)?;
            Ok(host.read_i32_at(off(client, self.profile.cursor))? == row.source_index)
        })();
        self.evaluating.set(self.evaluating.get() - 1);
        let accepted = run.as_ref().copied().unwrap_or(false);
        if self.current(host, actor) {
            host.write_at(inventory, &saved_inventory)?;
            if !accepted {
                for (address, bytes) in &saved_selection {
                    host.write_at(*address, bytes)?;
                }
            }
        }
        run
    }
}

/// `NativePrimaryInventory` live class.
pub struct NativePrimaryInventoryLive {
    pub profile: InventoryProfile,
    shared: Rc<InventoryShared>,
    host: Option<Rc<dyn NativePrimaryHost>>,
    hooks: Option<Rc<dyn InventoryHooks>>,
    removals: Removals,
}

impl NativePrimaryInventoryLive {
    /// Kernel construction (no live host bound).
    pub fn new_kernel(profile: InventoryProfile) -> Self {
        let shared = Rc::new(InventoryShared {
            profile: profile.clone(),
            selected: RefCell::new(HashMap::new()),
            frames: RefCell::new(Vec::new()),
            evaluating: Cell::new(0),
            closed: Cell::new(false),
            next: RefCell::new(None),
            previous: RefCell::new(None),
        });
        Self {
            profile,
            shared,
            host: None,
            hooks: None,
            removals: Removals::new(),
        }
    }

    /// TS constructor head: digest gate. Call `bind_all` next.
    pub fn new(
        host: Rc<dyn NativePrimaryHost>,
        profile: InventoryProfile,
        hooks: Rc<dyn InventoryHooks>,
    ) -> Result<Self, String> {
        if host.digest() != profile.digest {
            return Err("Native inventory profile belongs to another artifact".to_string());
        }
        let mut live = Self::new_kernel(profile);
        live.host = Some(host);
        live.hooks = Some(hooks);
        Ok(live)
    }

    fn live(&self) -> Result<(Rc<dyn NativePrimaryHost>, Rc<dyn InventoryHooks>), String> {
        match (&self.host, &self.hooks) {
            (Some(host), Some(hooks)) => Ok((host.clone(), hooks.clone())),
            _ => Err("Native primary inventory has no live host".to_string()),
        }
    }

    /// TS constructor body: next/previous/validate/use/named-use
    /// entry gates, named lookup, scans, and use-call regions.
    pub fn bind_all(
        &mut self,
        table: &mut GuestCallbackTable,
        runner: &mut GuestCallRunner,
        invoke: InvokeFn,
        stack: StackFn,
    ) -> Result<(), String> {
        let result = self.bind_inner(table, runner, invoke, stack);
        if result.is_err() {
            self.close(table, Some(runner));
        }
        result
    }

    fn bind_inner(
        &mut self,
        table: &mut GuestCallbackTable,
        runner: &mut GuestCallRunner,
        invoke: InvokeFn,
        stack: StackFn,
    ) -> Result<(), String> {
        let (host, hooks) = self.live()?;
        let profile = self.profile.clone();
        let pointer = layout(GuestStorage::Pointer);
        let integer = layout(GuestStorage::Int32);
        // The `bind` helper: one entry gate per command, with the
        // validate leg projecting the selected count.
        let bind_entry = |removals: &mut Removals,
                          table: &mut GuestCallbackTable,
                          entry: i64,
                          name: &str,
                          parameters: Vec<GuestValueLayout>,
                          validate: bool,
                          named: bool|
         -> Result<Rc<RefCell<Option<NativeModEntryBinding>>>, String> {
            let shared = self.shared.clone();
            let entry_host = host.clone();
            let entry_hooks = hooks.clone();
            let execute: Rc<
                dyn Fn(
                    &[GuestCallValue],
                    &dyn Fn(&[GuestCallValue]) -> Result<GuestCallResult, String>,
                ) -> Result<GuestCallResult, String>,
            > = Rc::new(move |values, original| {
                let actor = actor_arg(&*entry_host, values.first());
                let flags = match values.get(1) {
                    Some(GuestCallValue::Int32(value)) => *value,
                    _ => -1,
                };
                shared.frames.borrow_mut().push(InventoryFrame {
                    actor: actor.clone(),
                    flags,
                    named,
                    row: None,
                    restore: None,
                });
                let result = (|| -> Result<GuestCallResult, String> {
                    let Some(actor) = actor
                        .clone()
                        .filter(|_| validate && shared.evaluating.get() == 0)
                    else {
                        return original(values);
                    };
                    let rows = entry_hooks.rows(&actor);
                    let chosen = match &rows {
                        None => None,
                        Some(rows) => shared.cursor(&*entry_host, &actor, rows)?,
                    };
                    let Some(chosen) = chosen.filter(|row| row.selected) else {
                        return original(values);
                    };
                    let client = shared.client(&*entry_host, &actor)?;
                    let address = off(
                        client,
                        shared.profile.inventory + i64::from(chosen.source_index) * 4,
                    );
                    let count = entry_host.read_i32_at(address)?;
                    entry_host.write_i32_at(address, InventoryShared::source_count(&chosen))?;
                    let result = original(values);
                    if shared.current(&*entry_host, &actor) {
                        entry_host.write_i32_at(address, count)?;
                    }
                    result
                })();
                shared.run_frame_restore(&*entry_host);
                shared.frames.borrow_mut().pop();
                result
            });
            let binding = bind_native_mod_entry(
                table,
                host.at(entry),
                format!("{}:primary-inventory-{name}", host.module_id()),
                signature(&profile.abi, parameters, None),
                invoke.clone(),
                stack.clone(),
                execute,
                Rc::new(|| true),
            )?;
            Ok(removals.push_entry(binding))
        };
        let mut next_parameters = vec![pointer.clone(), integer.clone()];
        if profile.abi.is_64 {
            next_parameters.push(layout(GuestStorage::Uint8));
        }
        let next = bind_entry(
            &mut self.removals,
            table,
            profile.next.entry,
            "next",
            next_parameters,
            false,
            false,
        )?;
        *self.shared.next.borrow_mut() = Some(next);
        let previous = bind_entry(
            &mut self.removals,
            table,
            profile.previous.entry,
            "previous",
            vec![pointer.clone(), integer.clone()],
            false,
            false,
        )?;
        *self.shared.previous.borrow_mut() = Some(previous);
        bind_entry(
            &mut self.removals,
            table,
            profile.validate.entry,
            "validate",
            vec![pointer.clone()],
            true,
            false,
        )?;
        bind_entry(
            &mut self.removals,
            table,
            profile.use_.0,
            "use",
            vec![pointer.clone()],
            false,
            false,
        )?;
        bind_entry(
            &mut self.removals,
            table,
            profile.named_use.entry,
            "named-use",
            vec![pointer.clone()],
            false,
            true,
        )?;

        let abi = call_abi(&profile.abi);
        {
            let shared = self.shared.clone();
            let region_host = host.clone();
            let region_hooks = hooks.clone();
            let intercept: InlineIntercept =
                Rc::new(move |continuation: &mut InlineContinuation<'_>| {
                    Self::named_lookup(
                        &shared,
                        &*region_host,
                        &*region_hooks,
                        &mut RunnerContinuation(continuation),
                    )
                });
            runner.bind_inline_region(
                host.at(profile.named_use.lookup_call),
                host.at(profile.named_use.lookup_return),
                abi,
                intercept,
                Rc::new(|| true),
            )?;
            self.removals
                .push_inline(host.at(profile.named_use.lookup_call));
        }
        let mut scans: Vec<(i64, i64, i32)> = Vec::new();
        if let Some(scan) = profile.next.scan {
            scans.push((scan, profile.next.join, 1));
        }
        if let Some(scan) = profile.previous.scan {
            scans.push((scan, profile.previous.join, -1));
        }
        if let Some(scan) = profile.validate.scan {
            scans.push((scan, profile.validate.join, 1));
        }
        for (entry, join, direction) in scans {
            let shared = self.shared.clone();
            let region_host = host.clone();
            let region_hooks = hooks.clone();
            let intercept: InlineIntercept =
                Rc::new(move |continuation: &mut InlineContinuation<'_>| {
                    Self::scan(
                        &shared,
                        &*region_host,
                        &*region_hooks,
                        direction,
                        &mut RunnerContinuation(continuation),
                    )
                });
            let accept_shared = self.shared.clone();
            let accept_host = host.clone();
            let accept_hooks = hooks.clone();
            runner.bind_inline_region(
                host.at(entry),
                host.at(join),
                abi,
                intercept,
                Rc::new(move || {
                    let actor = accept_shared
                        .frames
                        .borrow()
                        .last()
                        .and_then(|frame| frame.actor.clone());
                    accept_shared.evaluating.get() == 0
                        && actor.is_some_and(|actor| {
                            accept_shared.current(&*accept_host, &actor)
                                && accept_hooks.rows(&actor).is_some()
                        })
                }),
            )?;
            self.removals.push_inline(host.at(entry));
        }
        for (call, join) in [
            (profile.use_.1, profile.use_.2),
            (profile.named_use.call, profile.named_use.join),
        ] {
            let shared = self.shared.clone();
            let region_host = host.clone();
            let region_hooks = hooks.clone();
            let intercept: InlineIntercept =
                Rc::new(move |continuation: &mut InlineContinuation<'_>| {
                    Self::use_call(
                        &shared,
                        &*region_host,
                        &*region_hooks,
                        &mut RunnerContinuation(continuation),
                    )
                });
            runner.bind_inline_region(
                host.at(call),
                host.at(join),
                abi,
                intercept,
                Rc::new(|| true),
            )?;
            self.removals.push_inline(host.at(call));
        }
        Ok(())
    }

    /// Named-use lookup leg: resolve the requested name against
    /// canonical rows and project the selected descriptor into `rax`.
    fn named_lookup(
        shared: &InventoryShared,
        host: &dyn NativePrimaryHost,
        hooks: &dyn InventoryHooks,
        continuation: &mut dyn RegionContinuation,
    ) -> Result<(), String> {
        let frame = shared
            .frames
            .borrow()
            .last()
            .map(|frame| (frame.named, frame.actor.clone()));
        let Some((true, Some(actor))) = frame.filter(|(_, actor)| {
            actor
                .as_ref()
                .is_some_and(|actor| shared.current(host, actor))
        }) else {
            return continuation.execute();
        };
        let bits = host.register_bits();
        let name = if host.pointer_bytes() == 4 {
            let stack = host.pointer_value(host.read_register("rsp", bits)?);
            match stack {
                None => None,
                Some(stack) => host.read_pointer_at(stack)?,
            }
        } else {
            host.pointer_value(host.read_register("rcx", 64)?)
        };
        let name = name.ok_or_else(|| "Original item lookup has no name argument".to_string())?;
        let text = host.read_string(Some(name))?.to_lowercase();
        continuation.execute()?;
        let original = host.pointer_value(host.read_register("rax", bits)?);
        let rows = hooks.rows(&actor).unwrap_or_default();
        let original_item = original.and_then(|address| hooks.item_at(address));
        let choice = source_item_named(&rows, &text, original_item.as_ref());
        let row = match choice {
            Some(SourceItemMatch::Ambiguous { items }) => {
                if host.read_register("rax", bits)? == 0 {
                    let names: Vec<&str> = items.iter().map(|item| item.item.as_str()).collect();
                    hooks.print(
                        &actor,
                        &format!("Ambiguous item \"{text}\"; use {}\n", names.join(", ")),
                    );
                }
                return Ok(());
            }
            Some(SourceItemMatch::Match { item, .. }) => item.clone(),
            None => return Ok(()),
        };
        if !row.selected {
            return Ok(());
        }
        let client = shared.client(host, &actor)?;
        let address = off(
            client,
            shared.profile.inventory + i64::from(row.source_index) * 4,
        );
        let count = host.read_i32_at(address)?;
        {
            let mut frames = shared.frames.borrow_mut();
            if let Some(frame) = frames.last_mut() {
                frame.row = Some(row.clone());
                frame.restore = Some((actor.clone(), address, count));
            }
        }
        host.write_i32_at(address, InventoryShared::source_count(&row))?;
        host.write_register("rax", bits, hooks.descriptor(row.source_index))?;
        Ok(())
    }

    /// One admitted scan region: canonical navigation owns the cursor.
    fn scan(
        shared: &InventoryShared,
        host: &dyn NativePrimaryHost,
        hooks: &dyn InventoryHooks,
        direction: i32,
        continuation: &mut dyn RegionContinuation,
    ) -> Result<(), String> {
        let frame = shared
            .frames
            .borrow()
            .last()
            .map(|frame| (frame.actor.clone(), frame.flags));
        let (Some(actor), flags) = (
            frame.as_ref().and_then(|(actor, _)| actor.clone()),
            frame.map_or(-1, |(_, flags)| flags),
        ) else {
            return Err("Admitted inventory scan lost its actor".to_string());
        };
        if !shared.current(host, &actor) {
            return Err("Admitted inventory scan lost its actor".to_string());
        }
        let rows = hooks
            .rows(&actor)
            .ok_or_else(|| "Admitted inventory scan lost its rows".to_string())?;
        shared.navigate(host, &actor, &rows, direction, flags)?;
        continuation.skip()
    }

    /// One use-call region: a selected canonical row consumes the call.
    fn use_call(
        shared: &InventoryShared,
        host: &dyn NativePrimaryHost,
        hooks: &dyn InventoryHooks,
        continuation: &mut dyn RegionContinuation,
    ) -> Result<(), String> {
        let frame = shared
            .frames
            .borrow()
            .last()
            .map(|frame| (frame.actor.clone(), frame.named, frame.row.clone()));
        let Some((Some(actor), named, named_row)) = frame else {
            return continuation.execute();
        };
        if !shared.current(host, &actor) {
            return continuation.execute();
        }
        let rows = hooks.rows(&actor);
        let chosen = if named {
            named_row
        } else {
            match &rows {
                None => None,
                Some(rows) => shared.cursor(host, &actor, rows)?,
            }
        };
        let Some(chosen) = chosen.filter(|row| row.selected) else {
            return continuation.execute();
        };
        shared.run_frame_restore(host);
        hooks.use_item(&actor, &chosen.item);
        continuation.skip()
    }

    /// Live-host forms for direct wiring.
    pub fn on_named_lookup(&self, continuation: &mut dyn RegionContinuation) -> Result<(), String> {
        let (host, hooks) = self.live()?;
        Self::named_lookup(&self.shared, &*host, &*hooks, continuation)
    }
    pub fn on_scan(
        &self,
        direction: i32,
        continuation: &mut dyn RegionContinuation,
    ) -> Result<(), String> {
        let (host, hooks) = self.live()?;
        Self::scan(&self.shared, &*host, &*hooks, direction, continuation)
    }
    pub fn on_use_call(&self, continuation: &mut dyn RegionContinuation) -> Result<(), String> {
        let (host, hooks) = self.live()?;
        Self::use_call(&self.shared, &*host, &*hooks, continuation)
    }

    /// `read`: canonical readout for the current cursor.
    pub fn read(&self, actor: &ActorId) -> Result<Option<InventoryReadout>, String> {
        let (host, hooks) = self.live()?;
        let shared = &self.shared;
        if !shared.current(&*host, actor) {
            return Ok(None);
        }
        let rows = hooks.rows(actor);
        let Some(rows) = rows else {
            let tracked = shared.selected.borrow_mut().remove(actor);
            if let Some((_, index)) = tracked {
                let client = shared.client(&*host, actor)?;
                let cursor = off(client, shared.profile.cursor);
                if host.read_i32_at(cursor)? == index {
                    host.write_i32_at(cursor, shared.profile.empty as i32)?;
                }
            }
            return Ok(None);
        };
        let chosen = shared.cursor(&*host, actor, &rows)?;
        Ok(Some(InventoryReadout {
            presentation: chosen.as_ref().and_then(|row| row.presentation.clone()),
            items: rows
                .iter()
                .filter(|row| row.count != 0)
                .map(|row| (row.item.clone(), row.label.clone(), row.count))
                .collect(),
            selected: chosen.map(|row| row.item),
        }))
    }

    /// `restore`: write a saved selection back to the source cursor.
    pub fn restore(&self, actor: &ActorId, item: Option<&str>) -> Result<(), String> {
        let (host, hooks) = self.live()?;
        let shared = &self.shared;
        shared.selected.borrow_mut().remove(actor);
        let client = shared.client(&*host, actor)?;
        let cursor = off(client, shared.profile.cursor);
        let Some(item) = item else {
            return host.write_i32_at(cursor, shared.profile.empty as i32);
        };
        let row = hooks
            .rows(actor)
            .and_then(|rows| rows.iter().find(|row| row.item == item).cloned());
        let Some(row) = row else {
            return Err(
                "Saved native inventory cursor is absent from its canonical rows".to_string(),
            );
        };
        host.write_i32_at(cursor, row.source_index)?;
        shared
            .selected
            .borrow_mut()
            .insert(actor.clone(), (item.to_string(), row.source_index));
        Ok(())
    }

    /// `release`.
    pub fn release(&self, actor: &ActorId) {
        self.shared.selected.borrow_mut().remove(actor);
    }

    pub fn is_closed(&self) -> bool {
        self.shared.closed.get()
    }

    /// `close()`: idempotent; removals reverse, selection cleared.
    pub fn close(&mut self, table: &mut GuestCallbackTable, runner: Option<&mut GuestCallRunner>) {
        if self.shared.closed.get() {
            return;
        }
        self.shared.closed.set(true);
        self.removals.run_reverse(table, runner);
        self.shared.selected.borrow_mut().clear();
    }

    // Kernel helpers retained from the profile-only port.
    pub fn source_count(row_count: i32, presence_only: bool) -> i32 {
        if presence_only {
            if row_count == 0 {
                0
            } else {
                1
            }
        } else {
            row_count
        }
    }

    pub fn cursor_row<'a>(
        rows: &'a [(String, i32, bool)],
        cursor: i32,
        selected: &[(String, i32)],
    ) -> Option<&'a (String, i32, bool)> {
        let selected_set: HashSet<_> = selected.iter().map(|(_, idx)| *idx).collect();
        rows.iter()
            .find(|(_, idx, sel)| *idx == cursor && !*sel && !selected_set.contains(idx))
    }

    pub fn navigate_step(rows: usize, start: isize, dir: isize) -> Option<usize> {
        if rows == 0 {
            return None;
        }
        let idx = start + dir;
        let n = rows as isize;
        let wrapped = ((idx % n) + n) % n;
        Some(wrapped as usize)
    }
}

// ---------------------------------------------------------------------------
// NativePrimaryDrop (`native-primary-drop.ts`)
// ---------------------------------------------------------------------------

/// `hooks.projection` result.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DropProjection {
    pub source: String,
    pub current: Option<String>,
    pub pending: Option<String>,
}

/// `NativePrimaryDropHooks`.
pub trait DropHooks {
    fn rows(&self, actor: &ActorId) -> Option<Vec<InventoryRow>>;
    fn selected(&self, actor: &ActorId) -> Option<String>;
    fn projection(&self, actor: &ActorId, item: &str) -> DropProjection;
    fn dropped(&self, actor: &ActorId, pickup: &ActorId, item: &str, count: i32) -> bool;
    /// `consume(actor, execute)`: call `execute` to run the
    /// original consumer region inside the canonical consume.
    fn consume(
        &self,
        actor: &ActorId,
        execute: &mut dyn FnMut() -> Result<(), String>,
    ) -> Result<(), String>;
    fn action(
        &self,
        actor: &ActorId,
        item: &str,
    ) -> Option<Box<dyn FnOnce() -> Result<(), String>>>;
    fn print(&self, actor: &ActorId, text: &str);
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum DropKind {
    Named,
    Inventory,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Debit {
    Pending,
    Accepted,
    Refused,
}

struct DropRestore {
    actor: ActorId,
    fields: Vec<(u64, Vec<u8>)>,
}

struct DropFrame {
    actor: Option<ActorId>,
    kind: DropKind,
    row: Option<InventoryRow>,
    counter: Option<u64>,
    restore: Option<DropRestore>,
    pickup: Option<ActorId>,
    debit: Debit,
}

struct DropShared {
    profile: DropProfile,
    items: Vec<SourceItem>,
    frames: RefCell<Vec<DropFrame>>,
    closed: Cell<bool>,
    /// First error from the inventory-admitted observer (the
    /// callback table's observer seam has no error channel; the
    /// owning entry surfaces it when its original call returns).
    observer_error: RefCell<Option<String>>,
}

impl DropShared {
    fn current(&self, host: &dyn NativePrimaryHost, actor: &ActorId) -> bool {
        !self.closed.get() && host_current(host, actor)
    }

    fn run_restore(&self, host: &dyn NativePrimaryHost, index: usize) {
        let restore = {
            let mut frames = self.frames.borrow_mut();
            let Some(frame) = frames.get_mut(index) else {
                return;
            };
            frame.counter = None;
            frame.restore.take()
        };
        if let Some(restore) = restore {
            if self.current(host, &restore.actor) {
                for (address, bytes) in &restore.fields {
                    let _ = host.write_at(*address, bytes);
                }
            }
        }
    }

    fn run_top_restore(&self, host: &dyn NativePrimaryHost) {
        let index = self.frames.borrow().len();
        if index > 0 {
            self.run_restore(host, index - 1);
        }
    }

    /// `project`: project count/weapon/pending (and cursor for the
    /// inventory form) for the original drop, returning the source
    /// descriptor address.
    fn project(
        &self,
        host: &dyn NativePrimaryHost,
        hooks: &dyn DropHooks,
        row: &InventoryRow,
        cursor: bool,
    ) -> Result<u64, String> {
        let (actor, has_restore) = {
            let frames = self.frames.borrow();
            let frame = frames.last();
            (
                frame.and_then(|frame| frame.actor.clone()),
                frame.is_some_and(|frame| frame.restore.is_some()),
            )
        };
        let Some(actor) = actor.filter(|_| !has_restore) else {
            return Err("Original drop projection has no unique actor scope".to_string());
        };
        let projection = hooks.projection(&actor, &row.item);
        let descriptor = self
            .items
            .iter()
            .find(|item| item.item == projection.source)
            .cloned();
        let record = host.record_for(&actor);
        let client = match record {
            Some(record) => host.read_pointer_at(off(record, self.profile.client.pointer))?,
            None => None,
        };
        let (Some(descriptor), Some(client)) = (descriptor, client) else {
            return Err("Selected drop has no source item or client".to_string());
        };
        let client_offsets = self.profile.client;
        let counter = off(
            client,
            client_offsets.inventory + descriptor.index as i64 * 4,
        );
        let weapon = off(client, client_offsets.weapon);
        let pending = off(client, client_offsets.pending);
        let selection = off(client, client_offsets.cursor);
        let mut fields: Vec<(u64, Vec<u8>)> = vec![
            (counter, host.copy_at(counter, 4)?),
            (weapon, host.copy_at(weapon, host.pointer_bytes() as usize)?),
            (
                pending,
                host.copy_at(pending, host.pointer_bytes() as usize)?,
            ),
        ];
        if cursor {
            fields.push((selection, host.copy_at(selection, 4)?));
        }
        let source_weapon = |item: &Option<String>| -> Result<Option<u64>, String> {
            match item {
                None => Ok(None),
                Some(item) => self
                    .items
                    .iter()
                    .find(|row| &row.item == item)
                    .map(|row| Some(row.address))
                    .ok_or_else(|| "Selected drop weapon has no source descriptor".to_string()),
            }
        };
        {
            let mut frames = self.frames.borrow_mut();
            let frame = frames
                .last_mut()
                .ok_or_else(|| "Original drop projection has no unique actor scope".to_string())?;
            frame.row = Some(row.clone());
            frame.counter = Some(counter);
            frame.restore = Some(DropRestore {
                actor: actor.clone(),
                fields,
            });
        }
        let run = (|| -> Result<u64, String> {
            host.write_i32_at(counter, InventoryShared::source_count(row))?;
            host.write_pointer_at(weapon, source_weapon(&projection.current)?)?;
            host.write_pointer_at(pending, source_weapon(&projection.pending)?)?;
            if cursor {
                host.write_i32_at(selection, descriptor.index as i32)?;
            }
            Ok(descriptor.address)
        })();
        if run.is_err() {
            self.run_top_restore(host);
        }
        run
    }
}

/// `NativePrimaryDrop` live class.
pub struct NativePrimaryDropLive {
    pub profile: DropProfile,
    shared: Rc<DropShared>,
    host: Option<Rc<dyn NativePrimaryHost>>,
    hooks: Option<Rc<dyn DropHooks>>,
    removals: Removals,
}

impl NativePrimaryDropLive {
    /// Kernel construction (no live host bound).
    pub fn new_kernel(profile: DropProfile, items: Vec<SourceItem>) -> Self {
        let shared = Rc::new(DropShared {
            profile: profile.clone(),
            items,
            frames: RefCell::new(Vec::new()),
            closed: Cell::new(false),
            observer_error: RefCell::new(None),
        });
        Self {
            profile,
            shared,
            host: None,
            hooks: None,
            removals: Removals::new(),
        }
    }

    /// TS constructor head: digest gate. `commands` supplies the
    /// immutable item table (`sourceItem`/`itemAt`). Call
    /// `bind_all` next.
    pub fn new(
        host: Rc<dyn NativePrimaryHost>,
        profile: DropProfile,
        commands: &NativePrimaryCommandsLive,
        hooks: Rc<dyn DropHooks>,
    ) -> Result<Self, String> {
        if host.digest() != profile.digest {
            return Err("Native drop profile belongs to another artifact".to_string());
        }
        let mut live = Self::new_kernel(profile, commands.items.clone());
        live.host = Some(host);
        live.hooks = Some(hooks);
        Ok(live)
    }

    fn live(&self) -> Result<(Rc<dyn NativePrimaryHost>, Rc<dyn DropHooks>), String> {
        match (&self.host, &self.hooks) {
            (Some(host), Some(hooks)) => Ok((host.clone(), hooks.clone())),
            _ => Err("Native primary drop has no live host".to_string()),
        }
    }

    /// TS constructor body: named/inventory entries, the find and
    /// allocate gates, the admitted observer, callbacks, debits,
    /// and the optional consumer region.
    pub fn bind_all(
        &mut self,
        table: &mut GuestCallbackTable,
        runner: &mut GuestCallRunner,
        invoke: InvokeFn,
        stack: StackFn,
    ) -> Result<(), String> {
        let result = self.bind_inner(table, runner, invoke, stack);
        if result.is_err() {
            self.close(table, Some(runner));
        }
        result
    }

    fn bind_inner(
        &mut self,
        table: &mut GuestCallbackTable,
        runner: &mut GuestCallRunner,
        invoke: InvokeFn,
        stack: StackFn,
    ) -> Result<(), String> {
        let (host, hooks) = self.live()?;
        let profile = self.profile.clone();
        let pointer = layout(GuestStorage::Pointer);
        for (kind, entry) in [
            (DropKind::Named, profile.named),
            (DropKind::Inventory, profile.inventory_entry),
        ] {
            let shared = self.shared.clone();
            let entry_host = host.clone();
            let execute: Rc<
                dyn Fn(
                    &[GuestCallValue],
                    &dyn Fn(&[GuestCallValue]) -> Result<GuestCallResult, String>,
                ) -> Result<GuestCallResult, String>,
            > = Rc::new(move |values, original| {
                let actor = actor_arg(&*entry_host, values.first());
                shared.frames.borrow_mut().push(DropFrame {
                    actor,
                    kind,
                    row: None,
                    counter: None,
                    restore: None,
                    pickup: None,
                    debit: Debit::Pending,
                });
                let result = original(values);
                shared.run_top_restore(&*entry_host);
                shared.frames.borrow_mut().pop();
                match (result, shared.observer_error.borrow_mut().take()) {
                    (Err(error), _) => Err(error),
                    (Ok(result), Some(error)) => {
                        let _ = result;
                        Err(error)
                    }
                    (Ok(result), None) => Ok(result),
                }
            });
            let binding = bind_native_mod_entry(
                table,
                host.at(entry),
                format!(
                    "{}:selected-{}-drop",
                    host.module_id(),
                    if kind == DropKind::Named {
                        "named"
                    } else {
                        "inventory"
                    }
                ),
                signature(&profile.abi, vec![pointer.clone()], None),
                invoke.clone(),
                stack.clone(),
                execute,
                Rc::new(|| true),
            )?;
            self.removals.push_entry(binding);
        }
        {
            let shared = self.shared.clone();
            let find_host = host.clone();
            let find_hooks = hooks.clone();
            let execute: Rc<
                dyn Fn(
                    &[GuestCallValue],
                    &dyn Fn(&[GuestCallValue]) -> Result<GuestCallResult, String>,
                ) -> Result<GuestCallResult, String>,
            > = Rc::new(move |values, original| {
                let result = original(values)?;
                let frame = shared
                    .frames
                    .borrow()
                    .last()
                    .map(|frame| (frame.kind, frame.actor.clone()));
                let Some((DropKind::Named, Some(actor))) = frame else {
                    return Ok(result);
                };
                let Some(name) = pointer_offset(values.first()) else {
                    return Ok(result);
                };
                if !shared.current(&*find_host, &actor) {
                    return Ok(result);
                }
                let text = find_host.read_string(Some(name))?.to_lowercase();
                let rows = find_hooks.rows(&actor).unwrap_or_default();
                let original_item = match result_pointer(&result) {
                    Some(Some(address)) => shared
                        .items
                        .iter()
                        .find(|row| row.address == address)
                        .map(|row| row.item.clone()),
                    _ => None,
                };
                let choice = source_item_named(&rows, &text, original_item.as_ref());
                let row = match choice {
                    Some(SourceItemMatch::Ambiguous { items }) => {
                        if result_pointer(&result) == Some(None) {
                            let names: Vec<&str> =
                                items.iter().map(|item| item.item.as_str()).collect();
                            find_hooks.print(
                                &actor,
                                &format!("Ambiguous item \"{text}\"; use {}\n", names.join(", ")),
                            );
                        }
                        return Ok(result);
                    }
                    Some(SourceItemMatch::Match { item, .. }) => item.clone(),
                    None => return Ok(result),
                };
                if !row.selected {
                    return Ok(result);
                }
                let address = shared.project(&*find_host, &*find_hooks, &row, false)?;
                Ok(GuestCallResult::Value(pointer_arg(
                    &*find_host,
                    Some(address),
                )))
            });
            let accept_shared = self.shared.clone();
            let accept_host = host.clone();
            let lookup_return = host.at(profile.lookup_return);
            let binding = bind_native_mod_entry(
                table,
                host.at(profile.find),
                format!("{}:selected-drop-item", host.module_id()),
                signature(&profile.abi, vec![pointer.clone()], Some(pointer.clone())),
                invoke.clone(),
                stack.clone(),
                execute,
                Rc::new(move || {
                    if accept_shared.frames.borrow().last().map(|frame| frame.kind)
                        != Some(DropKind::Named)
                    {
                        return false;
                    }
                    let Ok(raw) = accept_host.read_register("rsp", accept_host.register_bits())
                    else {
                        return false;
                    };
                    let Some(stack) = accept_host.pointer_value(raw) else {
                        return false;
                    };
                    accept_host.read_pointer_at(stack).ok().flatten() == Some(lookup_return)
                }),
            )?;
            self.removals.push_entry(binding);
        }
        {
            let shared = self.shared.clone();
            let observe_host = host.clone();
            let observe_hooks = hooks.clone();
            let registration = table.observe_entry(
                host.at(profile.inventory_admitted),
                Rc::new(move || {
                    let frame = shared
                        .frames
                        .borrow()
                        .last()
                        .map(|frame| (frame.kind, frame.actor.clone()));
                    let Some((DropKind::Inventory, Some(actor))) = frame else {
                        return;
                    };
                    if !shared.current(&*observe_host, &actor) {
                        return;
                    }
                    let chosen = observe_hooks.selected(&actor);
                    let row = observe_hooks.rows(&actor).and_then(|rows| {
                        rows.iter()
                            .find(|row| Some(&row.item) == chosen.as_ref() && row.selected)
                            .cloned()
                    });
                    if let Some(row) = row {
                        if let Err(error) =
                            shared.project(&*observe_host, &*observe_hooks, &row, true)
                        {
                            let mut slot = shared.observer_error.borrow_mut();
                            if slot.is_none() {
                                *slot = Some(error);
                            }
                        }
                    }
                }),
            );
            self.removals
                .push_observer(host.at(profile.inventory_admitted), registration);
        }
        {
            let shared = self.shared.clone();
            let alloc_host = host.clone();
            let execute: Rc<
                dyn Fn(
                    &[GuestCallValue],
                    &dyn Fn(&[GuestCallValue]) -> Result<GuestCallResult, String>,
                ) -> Result<GuestCallResult, String>,
            > = Rc::new(move |values, original| {
                let result = original(values)?;
                let frame = shared
                    .frames
                    .borrow()
                    .last()
                    .map(|frame| (frame.counter, frame.actor.clone()));
                if let Some((Some(_), Some(actor))) = frame {
                    if actor_arg(&*alloc_host, values.first()).as_ref() == Some(&actor) {
                        if let Some(Some(address)) = result_pointer(&result) {
                            let pickup = alloc_host.actor_of(alloc_host.record_address(address));
                            if let Some(frame) = shared.frames.borrow_mut().last_mut() {
                                frame.pickup = pickup;
                            }
                        }
                    }
                }
                Ok(result)
            });
            let binding = bind_native_mod_entry(
                table,
                host.at(profile.allocate),
                format!("{}:selected-drop-allocation", host.module_id()),
                signature(
                    &profile.abi,
                    vec![pointer.clone(), pointer.clone()],
                    Some(pointer.clone()),
                ),
                invoke.clone(),
                stack.clone(),
                execute,
                Rc::new(|| true),
            )?;
            self.removals.push_entry(binding);
        }
        let abi = call_abi(&profile.abi);
        for callback in &profile.callbacks {
            let shared = self.shared.clone();
            let region_host = host.clone();
            let region_hooks = hooks.clone();
            let intercept: InlineIntercept =
                Rc::new(move |continuation: &mut InlineContinuation<'_>| {
                    Self::callback(
                        &shared,
                        &*region_host,
                        &*region_hooks,
                        &mut RunnerContinuation(continuation),
                    )
                });
            runner.bind_inline_region(
                host.at(callback.entry),
                host.at(callback.join),
                abi,
                intercept,
                Rc::new(|| true),
            )?;
            self.removals.push_inline(host.at(callback.entry));
        }
        for debit in &profile.debits {
            let shared = self.shared.clone();
            let region_host = host.clone();
            let region_hooks = hooks.clone();
            let intercept: InlineIntercept =
                Rc::new(move |continuation: &mut InlineContinuation<'_>| {
                    Self::debit(
                        &shared,
                        &*region_host,
                        &*region_hooks,
                        &mut RunnerContinuation(continuation),
                    )
                });
            runner.bind_inline_region(
                host.at(debit.entry),
                host.at(debit.join),
                abi,
                intercept,
                Rc::new(|| true),
            )?;
            self.removals.push_inline(host.at(debit.entry));
        }
        if let Some(consumer) = &profile.consumer {
            let shared = self.shared.clone();
            let region_host = host.clone();
            let region_hooks = hooks.clone();
            let intercept: InlineIntercept =
                Rc::new(move |continuation: &mut InlineContinuation<'_>| {
                    Self::consumer(
                        &shared,
                        &*region_host,
                        &*region_hooks,
                        &mut RunnerContinuation(continuation),
                    )
                });
            runner.bind_inline_region(
                host.at(consumer.entry),
                host.at(consumer.join),
                abi,
                intercept,
                Rc::new(|| true),
            )?;
            self.removals.push_inline(host.at(consumer.entry));
        }
        Ok(())
    }

    /// Item-callback leg: a canonical action replaces the callback.
    fn callback(
        shared: &DropShared,
        host: &dyn NativePrimaryHost,
        hooks: &dyn DropHooks,
        continuation: &mut dyn RegionContinuation,
    ) -> Result<(), String> {
        let frame = shared
            .frames
            .borrow()
            .last()
            .map(|frame| (frame.row.clone(), frame.actor.clone()));
        let Some((Some(row), Some(actor))) = frame else {
            return continuation.execute();
        };
        if !shared.current(host, &actor) {
            return continuation.execute();
        }
        let Some(action) = hooks.action(&actor, &row.item) else {
            return continuation.execute();
        };
        shared.run_top_restore(host);
        action()?;
        continuation.skip()
    }

    /// Debit leg: an accepted original decrement commits the drop;
    /// a refused commit frees the source allocation.
    fn debit(
        shared: &DropShared,
        host: &dyn NativePrimaryHost,
        hooks: &dyn DropHooks,
        continuation: &mut dyn RegionContinuation,
    ) -> Result<(), String> {
        let frame = shared.frames.borrow().last().map(|frame| {
            (
                frame.counter,
                frame.row.clone(),
                frame.actor.clone(),
                frame.pickup.clone(),
            )
        });
        let Some((Some(counter), Some(row), Some(actor), pickup)) = frame else {
            return continuation.execute();
        };
        if !shared.current(host, &actor) {
            return continuation.execute();
        }
        let before = host.read_i32_at(counter)?;
        let result = continuation.execute();
        let after = host.read_i32_at(counter)?;
        let count = i64::from(before) - i64::from(after);
        shared.run_top_restore(host);
        let Some(pickup) = pickup.filter(|_| count > 0) else {
            return Err(
                "Accepted original drop lacks its source allocation or positive debit".to_string(),
            );
        };
        if !shared.current(host, &pickup) {
            return Err(
                "Accepted original drop lacks its source allocation or positive debit".to_string(),
            );
        }
        let accepted = hooks.dropped(&actor, &pickup, &row.item, count as i32);
        if let Some(frame) = shared.frames.borrow_mut().last_mut() {
            frame.debit = if accepted {
                Debit::Accepted
            } else {
                Debit::Refused
            };
        }
        if !accepted {
            let record = if shared.current(host, &pickup) {
                host.record_for(&pickup)
            } else {
                None
            };
            if let Some(record) = record {
                host.invoke(
                    host.at(shared.profile.free),
                    &signature(
                        &shared.profile.abi,
                        vec![layout(GuestStorage::Pointer)],
                        None,
                    ),
                    &[pointer_arg(host, Some(record))],
                )?;
            }
        }
        result
    }

    /// Consumer leg: refused drops skip, accepted drops consume
    /// through the canonical hook.
    fn consumer(
        shared: &DropShared,
        host: &dyn NativePrimaryHost,
        hooks: &dyn DropHooks,
        continuation: &mut dyn RegionContinuation,
    ) -> Result<(), String> {
        let frame = shared
            .frames
            .borrow()
            .last()
            .map(|frame| (frame.debit, frame.actor.clone()));
        if let Some((Debit::Refused, _)) = frame {
            return continuation.skip();
        }
        let Some((Debit::Accepted, Some(actor))) = frame else {
            return continuation.execute();
        };
        if !shared.current(host, &actor) {
            return continuation.execute();
        }
        let continuation = continuation;
        let mut executed = false;
        {
            let mut execute = || -> Result<(), String> {
                executed = true;
                continuation.execute()
            };
            hooks.consume(&actor, &mut execute)?;
        }
        if executed {
            Ok(())
        } else {
            continuation.skip()
        }
    }

    /// Live-host forms for direct wiring.
    pub fn on_callback(&self, continuation: &mut dyn RegionContinuation) -> Result<(), String> {
        let (host, hooks) = self.live()?;
        Self::callback(&self.shared, &*host, &*hooks, continuation)
    }
    pub fn on_debit(&self, continuation: &mut dyn RegionContinuation) -> Result<(), String> {
        let (host, hooks) = self.live()?;
        Self::debit(&self.shared, &*host, &*hooks, continuation)
    }
    pub fn on_consumer(&self, continuation: &mut dyn RegionContinuation) -> Result<(), String> {
        let (host, hooks) = self.live()?;
        Self::consumer(&self.shared, &*host, &*hooks, continuation)
    }

    /// Take a stashed inventory-admitted observer error, if any.
    pub fn take_observer_error(&self) -> Option<String> {
        self.shared.observer_error.borrow_mut().take()
    }

    pub fn is_closed(&self) -> bool {
        self.shared.closed.get()
    }

    /// `close()`: restore live frames (innermost first), then run
    /// removals in reverse order. Idempotent.
    pub fn close(&mut self, table: &mut GuestCallbackTable, runner: Option<&mut GuestCallRunner>) {
        if self.shared.closed.get() {
            return;
        }
        if let Some(host) = &self.host {
            let count = self.shared.frames.borrow().len();
            for index in (0..count).rev() {
                self.shared.run_restore(&**host, index);
            }
        }
        self.shared.closed.set(true);
        self.removals.run_reverse(table, runner);
    }

    // Kernel helpers retained from the profile-only port.
    pub fn project_count(row_count: i32, presence_only: bool) -> i32 {
        NativePrimaryInventoryLive::source_count(row_count, presence_only)
    }

    pub fn validate_profile(profile: &DropProfile) -> Result<(), String> {
        if profile.named == 0 || profile.find == 0 {
            return Err("Native drop profile lacks required entries".to_string());
        }
        if profile.callbacks.is_empty() {
            return Err("Native drop profile requires callbacks".to_string());
        }
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// NativePrimaryPlayer (`native-primary-player.ts`)
// ---------------------------------------------------------------------------

use crate::native_primary_player_profile::{Objectives, PlayerProfile};

/// `NativePrimaryPlayer` live class: source spawn selection and
/// private client pose over the weapon profile's client record.
pub struct NativePrimaryPlayerLive {
    pub profile: PlayerProfile,
    pub weapon: WeaponProfile,
    host: Option<Rc<dyn NativePrimaryHost>>,
}

impl NativePrimaryPlayerLive {
    /// Kernel construction (no live host bound).
    pub fn new_kernel(weapon: WeaponProfile, profile: PlayerProfile) -> Self {
        Self {
            profile,
            weapon,
            host: None,
        }
    }

    /// TS constructor: score must fit the declared client record,
    /// and host/weapon/player digests must agree.
    pub fn new(
        host: Rc<dyn NativePrimaryHost>,
        weapon: WeaponProfile,
        profile: PlayerProfile,
    ) -> Result<Self, String> {
        if let Some(score) = profile.match_score {
            if score < 0 || score % 4 != 0 || score + 4 > weapon.client_byte_length {
                return Err("Native score exceeds the declared client record".to_string());
            }
        }
        if host.digest() != profile.digest || profile.digest != weapon.digest {
            return Err("Native player service belongs to another executable".to_string());
        }
        Ok(Self {
            profile,
            weapon,
            host: Some(host),
        })
    }

    fn live_host(&self) -> Result<Rc<dyn NativePrimaryHost>, String> {
        self.host
            .clone()
            .ok_or_else(|| "Native primary player has no live host".to_string())
    }

    fn classic(&self) -> bool {
        self.weapon.abi.pointer_bytes == 4
    }

    /// `current`: resolve entity + checked client, or throw.
    fn current(&self, host: &dyn NativePrimaryHost, actor: &ActorId) -> Result<(u64, u64), String> {
        let record = host.record_for(actor);
        let Some(entity) = record.filter(|_| host_current(host, actor)) else {
            return Err("Native player service has no current actor".to_string());
        };
        let client = host
            .read_pointer_at(off(entity, self.weapon.entity_client))?
            .ok_or_else(|| "Native player service has no source client".to_string())?;
        host.check(client, self.weapon.client_byte_length as usize)?;
        Ok((entity, client))
    }

    fn call_signature(
        &self,
        parameters: Vec<GuestValueLayout>,
        result: Option<GuestValueLayout>,
    ) -> GuestCallSignature {
        if self.classic() {
            crate::classic_layout::classic_signature(parameters, result, false)
        } else {
            signature(&self.weapon.abi, parameters, result)
        }
    }

    /// `score`.
    pub fn score(&self, actor: &ActorId) -> Result<i32, String> {
        let host = self.live_host()?;
        let Some(score) = self.profile.match_score else {
            return Err("Original native score storage has no declaration".to_string());
        };
        let (_, client) = self.current(&*host, actor)?;
        host.read_i32_at(off(client, score))
    }

    /// `setScore` (validated through `sourceScore`).
    pub fn set_score(&self, actor: &ActorId, score: f64) -> Result<(), String> {
        let host = self.live_host()?;
        let Some(offset) = self.profile.match_score else {
            return Err("Original native score storage has no declaration".to_string());
        };
        let (_, client) = self.current(&*host, actor)?;
        let score = quake_contracts::source_match::source_score(score)?;
        host.write_i32_at(off(client, offset), score as i32)
    }

    /// `maxHealth`.
    pub fn max_health(&self, actor: &ActorId) -> Result<i32, String> {
        let host = self.live_host()?;
        let (entity, _) = self.current(&*host, actor)?;
        host.read_i32_at(off(entity, self.weapon.entity_max_health.offset))
    }

    /// `setMaxHealth`.
    pub fn set_max_health(&self, actor: &ActorId, value: f64) -> Result<(), String> {
        let host = self.live_host()?;
        if value.fract() != 0.0 || value <= 0.0 || value > i32::MAX as f64 {
            return Err("Native player max health requires a positive int32".to_string());
        }
        let (entity, _) = self.current(&*host, actor)?;
        host.write_i32_at(
            off(entity, self.weapon.entity_max_health.offset),
            value as i32,
        )
    }

    /// `dropObjectives`.
    pub fn drop_objectives(&self, actor: &ActorId) -> Result<(), String> {
        let host = self.live_host()?;
        let (entity, _) = self.current(&*host, actor)?;
        let Objectives::Entry { entry } = self.profile.objectives else {
            return Ok(());
        };
        host.invoke(
            host.at(entry),
            &self.call_signature(vec![layout(GuestStorage::Pointer)], None),
            &[pointer_arg(&*host, Some(entity))],
        )?;
        self.current(&*host, actor)?;
        Ok(())
    }

    /// `spawnPoint`: run the original selector into scratch storage.
    pub fn spawn_point(&self, actor: &ActorId) -> Result<(Vec3, Vec3), String> {
        let host = self.live_host()?;
        let (entity, _) = self.current(&*host, actor)?;
        let scratch = host.allocate(32, 8, "source player spawn result")?;
        let run = (|| -> Result<(Vec3, Vec3), String> {
            let origin = scratch;
            let angles = off(scratch, 12);
            let landmark = off(scratch, 24);
            host.write_at(scratch, &[0u8; 32])?;
            let values = vec![
                pointer_arg(&*host, Some(entity)),
                pointer_arg(&*host, Some(origin)),
                pointer_arg(&*host, Some(angles)),
            ];
            let target = host.at(self.profile.spawn);
            let pointer = layout(GuestStorage::Pointer);
            if self.classic() {
                host.invoke(
                    target,
                    &crate::classic_layout::classic_signature(
                        vec![pointer.clone(), pointer.clone(), pointer.clone()],
                        None,
                        false,
                    ),
                    &values,
                )?;
            } else {
                let mut extended = values;
                extended.push(GuestCallValue::Uint32(1));
                extended.push(pointer_arg(&*host, Some(landmark)));
                let result = host.invoke(
                    target,
                    &signature(
                        &self.weapon.abi,
                        vec![
                            pointer.clone(),
                            pointer.clone(),
                            pointer.clone(),
                            layout(GuestStorage::Uint8),
                            pointer,
                        ],
                        Some(layout(GuestStorage::Uint8)),
                    ),
                    &extended,
                )?;
                match result {
                    GuestCallResult::Value(GuestCallValue::Uint32(value)) if value != 0 => {}
                    _ => {
                        return Err(
                            "Original native spawn selector could not place the player".to_string()
                        )
                    }
                }
            }
            self.current(&*host, actor)?;
            let vector = |address: u64| -> Result<Vec3, String> {
                Ok(Vec3 {
                    x: host.read_f32_at(address)?,
                    y: host.read_f32_at(off(address, 4))?,
                    z: host.read_f32_at(off(address, 8))?,
                })
            };
            Ok((vector(origin)?, vector(angles)?))
        })();
        let unmap = host.unmap(scratch, 32);
        match run {
            Err(error) => Err(error),
            Ok(value) => unmap.map(|()| value),
        }
    }

    /// `teleport`: rewrite entity/client pose, hold timer, and
    /// command-angle deltas in the source layouts.
    pub fn teleport(
        &self,
        actor: &ActorId,
        origin: Vec3,
        velocity: Vec3,
        angles: Vec3,
        hold_milliseconds: f64,
    ) -> Result<(), String> {
        let host = self.live_host()?;
        let (entity, client) = self.current(&*host, actor)?;
        let classic = self.classic();
        let mut state = host.copy_at(client, self.weapon.client_byte_length as usize)?;
        let write_vector = |address: u64, value: Vec3| -> Result<(), String> {
            host.write_f32_at(address, value.x)?;
            host.write_f32_at(off(address, 4), value.y)?;
            host.write_f32_at(off(address, 8), value.z)
        };
        write_vector(off(entity, 4), origin)?;
        write_vector(off(entity, 28), origin)?;
        write_vector(off(entity, self.profile.velocity), velocity)?;

        fn put_i16(state: &mut [u8], offset: usize, value: i16) {
            state[offset..offset + 2].copy_from_slice(&value.to_le_bytes());
        }
        fn put_u16(state: &mut [u8], offset: usize, value: u16) {
            state[offset..offset + 2].copy_from_slice(&value.to_le_bytes());
        }
        fn put_f32(state: &mut [u8], offset: usize, value: f32) {
            state[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
        }
        fn get_u16(state: &[u8], offset: usize) -> u16 {
            u16::from_le_bytes(state[offset..offset + 2].try_into().unwrap())
        }
        fn get_f32(state: &[u8], offset: usize) -> f32 {
            f32::from_le_bytes(state[offset..offset + 4].try_into().unwrap())
        }
        let axes = |value: Vec3| [value.x, value.y, value.z];
        for (axis, value) in axes(origin).into_iter().enumerate() {
            if classic {
                put_i16(
                    &mut state,
                    4 + axis * 2,
                    fround(value as f64 * 8.0).trunc() as i64 as i16,
                );
            } else {
                put_f32(&mut state, 4 + axis * 4, value);
            }
        }
        for (axis, value) in axes(velocity).into_iter().enumerate() {
            if classic {
                put_i16(
                    &mut state,
                    10 + axis * 2,
                    fround(value as f64 * 8.0).trunc() as i64 as i16,
                );
            } else {
                put_f32(&mut state, 16 + axis * 4, value);
            }
        }
        if classic {
            state[16] = (state[16] & !4) | 32;
            state[17] = (hold_milliseconds / 8.0).ceil().min(255.0) as i64 as u8;
        } else {
            let flags = (get_u16(&state, 28) & !4) | 32;
            put_u16(&mut state, 28, flags);
            put_u16(&mut state, 30, hold_milliseconds.min(65535.0) as i64 as u16);
        }
        for (axis, value) in axes(angles).into_iter().enumerate() {
            let previous = get_f32(&state, (self.profile.command_angles as usize) + axis * 4);
            let delta = fround(value as f64 - previous as f64);
            if classic {
                put_i16(
                    &mut state,
                    20 + axis * 2,
                    fround(delta * (65536.0 / 360.0)).trunc() as i64 as i16,
                );
            } else {
                put_f32(&mut state, 36 + axis * 4, delta as f32);
            }
            put_f32(&mut state, if classic { 28 } else { 52 } + axis * 4, value);
            put_f32(
                &mut state,
                (self.weapon.client_view_angles as usize) + axis * 4,
                value,
            );
        }
        host.write_at(client, &state)?;
        if let Some(forward) = self.profile.forward {
            write_vector(
                off(client, forward),
                quake_core::qvm_angle_vectors(angles).forward,
            )?;
        }
        Ok(())
    }

    // Kernel offset accessors retained from the profile-only port.
    pub fn score_offset(&self) -> i32 {
        self.profile.match_score.map_or(0, |score| score as i32)
    }
    pub fn command_angles_offset(&self) -> i32 {
        self.profile.command_angles as i32
    }
    pub fn velocity_offset(&self) -> i32 {
        self.profile.velocity as i32
    }
}

// ---------------------------------------------------------------------------
// NativePrimaryWeapons (`native-primary-weapons.ts`)
// ---------------------------------------------------------------------------

/// `NativePrimaryWeaponHooks`.
pub trait WeaponHooks {
    fn selected(&self, actor: &ActorId) -> bool;
    fn completed(&self, actor: &ActorId, reached_decision: bool);
    fn spawned(&self, actor: &ActorId);
}

/// `input()` readout.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WeaponInput {
    pub buttons: f64,
    pub latched_buttons: f64,
    pub view_angles: Vec3,
    pub view_height: f64,
    pub water_level: f64,
    pub max_health: f64,
}

/// `animation()` readout (`AnimationState` q2 arm).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WeaponAnimation {
    pub frame: f64,
    pub end_frame: f64,
    pub priority: f64,
    pub duck: bool,
    pub run: bool,
}

struct WeaponsShared {
    profile: WeaponProfile,
    closed: Cell<bool>,
    delay_flags: RefCell<HashMap<ActorId, f64>>,
    damage_factors: RefCell<HashMap<ActorId, f64>>,
}

impl WeaponsShared {
    /// TS weapons `current` has no closed check.
    fn current(&self, host: &dyn NativePrimaryHost, actor: &ActorId) -> bool {
        host_current(host, actor)
    }

    fn record(&self, host: &dyn NativePrimaryHost, actor: &ActorId) -> Result<u64, String> {
        host.record_for(actor)
            .filter(|_| self.current(host, actor))
            .ok_or_else(|| "Native weapon owner was retired".to_string())
    }

    fn address(
        &self,
        host: &dyn NativePrimaryHost,
        actor: &ActorId,
        record: &str,
        offset: i64,
    ) -> Result<u64, String> {
        let entity = self.record(host, actor)?;
        match record {
            "image" => Ok(host.at(offset)),
            "entity" => Ok(off(entity, offset)),
            "client" => {
                let client = host
                    .read_pointer_at(off(entity, self.profile.entity_client))?
                    .ok_or_else(|| "Native weapon owner has no source client".to_string())?;
                host.check(client, self.profile.client_byte_length as usize)?;
                Ok(off(client, offset))
            }
            _ => Err("Native primary field has an unknown record".to_string()),
        }
    }

    fn read(
        &self,
        host: &dyn NativePrimaryHost,
        actor: &ActorId,
        field: &Field,
    ) -> Result<f64, String> {
        let address = self.address(host, actor, field.record, field.offset)?;
        read_scalar(host, address, field.encoding)
    }

    fn write(
        &self,
        host: &dyn NativePrimaryHost,
        actor: &ActorId,
        field: &Field,
        value: f64,
    ) -> Result<(), String> {
        let address = self.address(host, actor, field.record, field.offset)?;
        write_scalar(host, address, field.encoding, value)
    }

    /// Scalar `NativeItemTest` (all declared primary tests are
    /// scalar/equals with a null mask in the TS profiles).
    fn matches(
        &self,
        host: &dyn NativePrimaryHost,
        actor: &ActorId,
        test: &Test,
    ) -> Result<bool, String> {
        Ok(self.read(host, actor, &test.field)? == test.value as f64)
    }

    fn all_match(
        &self,
        host: &dyn NativePrimaryHost,
        actor: &ActorId,
        tests: &[Test],
    ) -> Result<bool, String> {
        for test in tests {
            if !self.matches(host, actor, test)? {
                return Ok(false);
            }
        }
        Ok(true)
    }
}

/// `NativePrimaryWeapons` live class. The shared
/// `NativeWeaponDispatcher` lives in `crate::native_weapon_stage`;
/// attach its current-actor/close surface before `bind_all`.
pub struct NativePrimaryWeaponsLive {
    pub profile: WeaponProfile,
    shared: Rc<WeaponsShared>,
    host: Option<Rc<dyn NativePrimaryHost>>,
    hooks: Option<Rc<dyn WeaponHooks>>,
    removals: Removals,
    delay_result: Option<u64>,
    dispatcher_actor: Option<Rc<dyn Fn() -> Option<ActorId>>>,
    dispatcher_close: Option<Box<dyn FnOnce()>>,
}

impl NativePrimaryWeaponsLive {
    /// Kernel construction (no live host bound).
    pub fn new_kernel(profile: WeaponProfile) -> Self {
        let shared = Rc::new(WeaponsShared {
            profile: profile.clone(),
            closed: Cell::new(false),
            delay_flags: RefCell::new(HashMap::new()),
            damage_factors: RefCell::new(HashMap::new()),
        });
        Self {
            profile,
            shared,
            host: None,
            hooks: None,
            removals: Removals::new(),
            delay_result: None,
            dispatcher_actor: None,
            dispatcher_close: None,
        }
    }

    /// TS constructor head: digest gate, then the source-animation
    /// delay result allocation. Attach the dispatcher and call
    /// `bind_all` next.
    pub fn new(
        host: Rc<dyn NativePrimaryHost>,
        profile: WeaponProfile,
        hooks: Rc<dyn WeaponHooks>,
    ) -> Result<Self, String> {
        if host.digest() != profile.digest {
            return Err(
                "Native primary weapon profile does not identify this artifact".to_string(),
            );
        }
        let delay_result = match profile.delay_evaluate {
            Evaluate::SourceAnimation { .. } => {
                Some(host.allocate(8, 8, "selected source weapon delay")?)
            }
            _ => None,
        };
        let mut live = Self::new_kernel(profile);
        live.host = Some(host);
        live.hooks = Some(hooks);
        live.delay_result = delay_result;
        Ok(live)
    }

    /// Attach the shared dispatcher (`currentActor` + `close`).
    pub fn attach_dispatcher(
        &mut self,
        current_actor: Rc<dyn Fn() -> Option<ActorId>>,
        close: Box<dyn FnOnce()>,
    ) {
        self.dispatcher_actor = Some(current_actor);
        self.dispatcher_close = Some(close);
    }

    fn live(&self) -> Result<(Rc<dyn NativePrimaryHost>, Rc<dyn WeaponHooks>), String> {
        match (&self.host, &self.hooks) {
            (Some(host), Some(hooks)) => Ok((host.clone(), hooks.clone())),
            _ => Err("Native primary weapons have no live host".to_string()),
        }
    }

    fn dispatcher_current(&self) -> Option<ActorId> {
        self.dispatcher_actor.as_ref().and_then(|current| current())
    }

    /// TS constructor body: spawn entry gate, delay region, and
    /// the source-flag damage region.
    pub fn bind_all(
        &mut self,
        table: &mut GuestCallbackTable,
        runner: &mut GuestCallRunner,
        invoke: InvokeFn,
        stack: StackFn,
    ) -> Result<(), String> {
        let result = self.bind_inner(table, runner, invoke, stack);
        if result.is_err() {
            self.close(table, Some(runner));
        }
        result
    }

    fn bind_inner(
        &mut self,
        table: &mut GuestCallbackTable,
        runner: &mut GuestCallRunner,
        invoke: InvokeFn,
        stack: StackFn,
    ) -> Result<(), String> {
        let (host, hooks) = self.live()?;
        let profile = self.profile.clone();
        {
            let shared = self.shared.clone();
            let spawn_host = host.clone();
            let spawn_hooks = hooks.clone();
            let accepted = profile.spawn_accepted.clone();
            let execute: Rc<
                dyn Fn(
                    &[GuestCallValue],
                    &dyn Fn(&[GuestCallValue]) -> Result<GuestCallResult, String>,
                ) -> Result<GuestCallResult, String>,
            > = Rc::new(move |values, original| {
                let actor = actor_arg(&*spawn_host, values.first());
                let result = original(values)?;
                if let Some(actor) = actor {
                    if shared.current(&*spawn_host, &actor)
                        && shared.all_match(&*spawn_host, &actor, &accepted)?
                    {
                        spawn_hooks.spawned(&actor);
                    }
                }
                Ok(result)
            });
            let binding = bind_native_mod_entry(
                table,
                host.at(profile.spawn_entry),
                format!("{}:selected-spawn", host.module_id()),
                signature(&profile.abi, vec![layout(GuestStorage::Pointer)], None),
                invoke,
                stack,
                execute,
                Rc::new(|| true),
            )?;
            self.removals.push_entry(binding);
        }
        let abi = call_abi(&profile.abi);
        let current_actor: Rc<dyn Fn() -> Option<ActorId>> = self
            .dispatcher_actor
            .clone()
            .unwrap_or_else(|| Rc::new(|| None));
        {
            let shared = self.shared.clone();
            let region_host = host.clone();
            let current = current_actor.clone();
            let flag = profile.delay_flag;
            let intercept: InlineIntercept =
                Rc::new(move |continuation: &mut InlineContinuation<'_>| {
                    Self::delay_region(
                        &shared,
                        &*region_host,
                        &*current,
                        &flag,
                        &mut RunnerContinuation(continuation),
                    )
                });
            runner.bind_inline_region(
                host.at(profile.delay_region.entry),
                host.at(profile.delay_region.join),
                abi,
                intercept,
                Rc::new(|| true),
            )?;
            self.removals
                .push_inline(host.at(profile.delay_region.entry));
        }
        if let (Some(region), Some(address), Some(encoding), Some(factors)) = (
            profile.damage_region,
            profile.damage_address,
            profile.damage_encoding,
            profile.damage_factors,
        ) {
            let shared = self.shared.clone();
            let region_host = host.clone();
            let current = current_actor;
            let intercept: InlineIntercept =
                Rc::new(move |continuation: &mut InlineContinuation<'_>| {
                    Self::damage_region(
                        &shared,
                        &*region_host,
                        &*current,
                        address,
                        encoding,
                        factors,
                        &mut RunnerContinuation(continuation),
                    )
                });
            runner.bind_inline_region(
                host.at(region.entry),
                host.at(region.join),
                abi,
                intercept,
                Rc::new(|| true),
            )?;
            self.removals.push_inline(host.at(region.entry));
        }
        Ok(())
    }

    fn delay_region(
        shared: &WeaponsShared,
        host: &dyn NativePrimaryHost,
        current: &dyn Fn() -> Option<ActorId>,
        flag: &Field,
        continuation: &mut dyn RegionContinuation,
    ) -> Result<(), String> {
        let actor = current();
        let result = continuation.execute();
        if result.is_ok() {
            if let Some(actor) = actor.filter(|actor| shared.current(host, actor)) {
                let value = shared.read(host, &actor, flag)?;
                shared.delay_flags.borrow_mut().insert(actor, value);
            }
        }
        result
    }

    fn damage_region(
        shared: &WeaponsShared,
        host: &dyn NativePrimaryHost,
        current: &dyn Fn() -> Option<ActorId>,
        address: i64,
        encoding: &'static str,
        factors: (f64, f64),
        continuation: &mut dyn RegionContinuation,
    ) -> Result<(), String> {
        let actor = current();
        let result = continuation.execute();
        if result.is_ok() {
            if let Some(actor) = actor.filter(|actor| shared.current(host, actor)) {
                let value = read_scalar(host, host.at(address), encoding)?;
                let factor = if value == 0.0 {
                    factors.0
                } else if value == 1.0 {
                    factors.1
                } else {
                    return Err(
                        "Original weapon damage flag has no declared source factor".to_string()
                    );
                };
                shared.damage_factors.borrow_mut().insert(actor, factor);
            }
        }
        result
    }

    /// Live-host forms for direct wiring.
    pub fn on_delay_region(&self, continuation: &mut dyn RegionContinuation) -> Result<(), String> {
        let (host, _) = self.live()?;
        let current: Rc<dyn Fn() -> Option<ActorId>> = self
            .dispatcher_actor
            .clone()
            .unwrap_or_else(|| Rc::new(|| None));
        Self::delay_region(
            &self.shared,
            &*host,
            &*current,
            &self.profile.delay_flag,
            continuation,
        )
    }
    pub fn on_damage_region(
        &self,
        continuation: &mut dyn RegionContinuation,
    ) -> Result<(), String> {
        let (host, _) = self.live()?;
        let (Some(address), Some(encoding), Some(factors)) = (
            self.profile.damage_address,
            self.profile.damage_encoding,
            self.profile.damage_factors,
        ) else {
            return continuation.execute();
        };
        let current: Rc<dyn Fn() -> Option<ActorId>> = self
            .dispatcher_actor
            .clone()
            .unwrap_or_else(|| Rc::new(|| None));
        Self::damage_region(
            &self.shared,
            &*host,
            &*current,
            address,
            encoding,
            factors,
            continuation,
        )
    }

    /// `read(actor, field)`.
    pub fn read(&self, actor: &ActorId, field: &Field) -> Result<f64, String> {
        let (host, _) = self.live()?;
        self.shared.read(&*host, actor, field)
    }

    /// `input`.
    pub fn input(&self, actor: &ActorId) -> Result<WeaponInput, String> {
        let (host, _) = self.live()?;
        let shared = &self.shared;
        let angles = shared.address(&*host, actor, "client", self.profile.client_view_angles)?;
        Ok(WeaponInput {
            buttons: shared.read(&*host, actor, &self.profile.client_buttons)?,
            latched_buttons: shared.read(&*host, actor, &self.profile.client_latched)?,
            view_angles: Vec3 {
                x: host.read_f32_at(angles)?,
                y: host.read_f32_at(off(angles, 4))?,
                z: host.read_f32_at(off(angles, 8))?,
            },
            view_height: shared.read(&*host, actor, &self.profile.entity_view_height)?,
            water_level: shared.read(&*host, actor, &self.profile.entity_water)?,
            max_health: shared.read(&*host, actor, &self.profile.entity_max_health)?,
        })
    }

    /// `animation`.
    pub fn animation(&self, actor: &ActorId) -> Result<WeaponAnimation, String> {
        let (host, _) = self.live()?;
        let shared = &self.shared;
        Ok(WeaponAnimation {
            frame: shared.read(&*host, actor, &self.profile.animation_frame)?,
            end_frame: shared.read(&*host, actor, &self.profile.animation_end)?,
            priority: shared.read(&*host, actor, &self.profile.animation_priority)?,
            duck: shared.read(&*host, actor, &self.profile.animation_duck)? != 0.0,
            run: shared.read(&*host, actor, &self.profile.animation_run)? != 0.0,
        })
    }

    /// `damageFactor`.
    pub fn damage_factor(&self, actor: &ActorId) -> Result<f64, String> {
        let (host, _) = self.live()?;
        let shared = &self.shared;
        if self.profile.damage_entry.is_none() {
            shared.record(&*host, actor)?;
            return shared
                .damage_factors
                .borrow()
                .get(actor)
                .copied()
                .ok_or_else(|| {
                    "Original weapon damage modifier has not run for this actor".to_string()
                });
        }
        let entry = self.profile.damage_entry.unwrap();
        let result_storage = match self.profile.damage_result {
            Some("int32") => GuestStorage::Int32,
            _ => GuestStorage::Uint8,
        };
        let record = shared.record(&*host, actor)?;
        let result = host.invoke(
            host.at(entry),
            &signature(
                &self.profile.abi,
                vec![layout(GuestStorage::Pointer)],
                Some(layout(result_storage)),
            ),
            &[pointer_arg(&*host, Some(record))],
        )?;
        match result {
            GuestCallResult::Value(GuestCallValue::Uint32(value)) => Ok(value as f64),
            GuestCallResult::Value(GuestCallValue::Int32(value)) => Ok(value as f64),
            _ => Err("Original weapon damage helper returned the wrong ABI type".to_string()),
        }
    }

    /// `attackAnimation`: invoke with the declared skip regions
    /// bound only for the call.
    pub fn attack_animation(
        &self,
        actor: &ActorId,
        runner: &mut GuestCallRunner,
    ) -> Result<(), String> {
        let (host, _) = self.live()?;
        if !self.available(actor)? {
            return Ok(());
        }
        let abi = call_abi(&self.profile.abi);
        let mut bound: Vec<u64> = Vec::new();
        let run = (|| -> Result<(), String> {
            for region in &self.profile.attack_skips {
                let intercept: InlineIntercept =
                    Rc::new(|continuation: &mut InlineContinuation<'_>| continuation.skip());
                runner.bind_inline_region(
                    host.at(region.entry),
                    host.at(region.join),
                    abi,
                    intercept,
                    Rc::new(|| true),
                )?;
                bound.push(host.at(region.entry));
            }
            let record = self.shared.record(&*host, actor)?;
            let mut parameters = vec![layout(GuestStorage::Pointer)];
            parameters.extend(std::iter::repeat_n(layout(GuestStorage::Int32), 4));
            parameters.extend(std::iter::repeat_n(layout(GuestStorage::Pointer), 3));
            let mut values = vec![pointer_arg(&*host, Some(record))];
            values.extend(std::iter::repeat_n(GuestCallValue::Int32(0), 4));
            values.extend(std::iter::repeat_n(GuestCallValue::Pointer(None), 3));
            host.invoke(
                host.at(self.profile.attack_entry),
                &signature(&self.profile.abi, parameters, None),
                &values,
            )?;
            Ok(())
        })();
        for entry in bound.iter().rev() {
            runner.unbind_inline_region(*entry);
        }
        run
    }

    /// `weaponDelay`.
    pub fn weapon_delay(&self, actor: &ActorId, milliseconds: f64) -> Result<f64, String> {
        let (host, _) = self.live()?;
        let shared = &self.shared;
        let flag = shared
            .delay_flags
            .borrow()
            .get(actor)
            .copied()
            .ok_or_else(|| "Original firing modifier has not run for this actor".to_string())?;
        match self.profile.delay_evaluate {
            Evaluate::SourceFlag { factors } => {
                let factor = if flag == 0.0 {
                    factors.0
                } else if flag == 1.0 {
                    factors.1
                } else {
                    return Err("Original firing flag has no declared source factor".to_string());
                };
                Ok(milliseconds * factor)
            }
            Evaluate::SourceAnimation { entry, baseline_ms } => {
                let result = self.delay_result.ok_or_else(|| {
                    "Original animation delay result storage is unavailable".to_string()
                })?;
                // The Rust weapon profile drops the TS evaluate
                // `projection`/`writes` field lists, so only the
                // delay flag is saved/projected here.
                let fields = vec![self.profile.delay_flag];
                let mut saved: Vec<(Field, f64)> = Vec::new();
                for field in &fields {
                    saved.push((*field, shared.read(&*host, actor, field)?));
                }
                let run = (|| -> Result<f64, String> {
                    shared.write(&*host, actor, &self.profile.delay_flag, flag)?;
                    let record = shared.record(&*host, actor)?;
                    host.invoke(
                        host.at(entry),
                        &signature(
                            &self.profile.abi,
                            vec![layout(GuestStorage::Pointer), layout(GuestStorage::Pointer)],
                            Some(layout(GuestStorage::Pointer)),
                        ),
                        &[
                            pointer_arg(&*host, Some(result)),
                            pointer_arg(&*host, Some(record)),
                        ],
                    )?;
                    Ok((milliseconds * host.read_i64_at(result)? as f64) / baseline_ms as f64)
                })();
                if shared.current(&*host, actor) {
                    for (field, value) in &saved {
                        shared.write(&*host, actor, field, *value)?;
                    }
                }
                run
            }
            Evaluate::SourceResult { .. } => {
                Err("Original animation delay result storage is unavailable".to_string())
            }
        }
    }

    /// `available`.
    pub fn available(&self, actor: &ActorId) -> Result<bool, String> {
        let (host, _) = self.live()?;
        if !self.shared.current(&*host, actor) {
            return Ok(false);
        }
        self.shared.all_match(&*host, actor, &self.profile.active)
    }

    /// `continuing`.
    pub fn continuing(&self, actor: &ActorId) -> Result<bool, String> {
        let (host, _) = self.live()?;
        if !self.shared.current(&*host, actor) {
            return Ok(false);
        }
        for group in &self.profile.continuations {
            if self.shared.all_match(&*host, actor, group)? {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// `timeMilliseconds`.
    pub fn time_milliseconds(&self) -> Result<f64, String> {
        let (host, _) = self.live()?;
        Ok(read_scalar(
            &*host,
            host.at(self.profile.time_address),
            self.profile.time_encoding,
        )? * self.profile.time_milliseconds as f64)
    }

    /// `release`.
    pub fn release(&self, actor: &ActorId) {
        self.shared.damage_factors.borrow_mut().remove(actor);
        self.shared.delay_flags.borrow_mut().remove(actor);
    }

    pub fn is_closed(&self) -> bool {
        self.shared.closed.get()
    }

    /// Current dispatcher actor, when a dispatcher is attached.
    pub fn current_dispatcher_actor(&self) -> Option<ActorId> {
        self.dispatcher_current()
    }

    /// `close()`: removals reverse, dispatcher closed, maps
    /// cleared, delay storage unmapped. Idempotent.
    pub fn close(&mut self, table: &mut GuestCallbackTable, runner: Option<&mut GuestCallRunner>) {
        if self.shared.closed.get() {
            return;
        }
        self.shared.closed.set(true);
        self.removals.run_reverse(table, runner);
        if let Some(close) = self.dispatcher_close.take() {
            close();
        }
        self.shared.damage_factors.borrow_mut().clear();
        self.shared.delay_flags.borrow_mut().clear();
        if let (Some(host), Some(result)) = (&self.host, self.delay_result.take()) {
            let _ = host.unmap(result, 8);
        }
    }

    /// Kernel: source-flag delay scaling.
    pub fn weapon_delay_factor(factor: f64, milliseconds: f64) -> f64 {
        milliseconds * factor
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::native_primary_player_profile::XATRIX_DIGEST;
    use crate::native_primary_profiles::{
        native_primary_command_profile, native_primary_drop_profile,
        native_primary_inventory_profile, RERELEASE_DIGEST,
    };

    struct SimpleMemory {
        cells: HashMap<u64, u32>,
        strings: HashMap<u64, String>,
    }

    impl GuestMemoryView for SimpleMemory {
        fn read_u32(&self, base: u64, offset: i64) -> Result<u32, String> {
            let addr = base.wrapping_add(offset as u64);
            Ok(*self.cells.get(&addr).unwrap_or(&0))
        }
        fn read_i32(&self, base: u64, offset: i64) -> Result<i32, String> {
            Ok(self.read_u32(base, offset)? as i32)
        }
        fn read_pointer(&self, base: u64, offset: i64) -> Result<Option<u64>, String> {
            let val = self.read_u32(base, offset)?;
            if val == 0 {
                Ok(None)
            } else {
                Ok(Some(val as u64))
            }
        }
        fn write_i32(&mut self, base: u64, offset: i64, value: i32) -> Result<(), String> {
            let addr = base.wrapping_add(offset as u64);
            self.cells.insert(addr, value as u32);
            Ok(())
        }
        fn write_pointer(
            &mut self,
            base: u64,
            offset: i64,
            value: Option<u64>,
        ) -> Result<(), String> {
            let addr = base.wrapping_add(offset as u64);
            self.cells.insert(addr, value.unwrap_or(0) as u32);
            Ok(())
        }
        fn read_classic_string(&self, ptr: Option<u64>) -> Result<String, String> {
            match ptr {
                None => Ok(String::new()),
                Some(p) => Ok(self.strings.get(&p).cloned().unwrap_or_default()),
            }
        }
        fn copy(&self, base: u64, offset: i64, len: usize) -> Result<Vec<u8>, String> {
            let mut out = vec![0u8; len];
            for i in 0..len {
                out[i] = self.read_u32(base, offset + i as i64).unwrap_or(0) as u8;
            }
            Ok(out)
        }
        fn write_bytes(&mut self, base: u64, offset: i64, data: &[u8]) -> Result<(), String> {
            for (i, b) in data.iter().enumerate() {
                let addr = base.wrapping_add((offset as u64) + i as u64);
                self.cells.insert(addr, *b as u32);
            }
            Ok(())
        }
    }

    fn fixture_memory() -> SimpleMemory {
        let mut memory = SimpleMemory {
            cells: HashMap::new(),
            strings: HashMap::new(),
        };
        let profile = native_primary_command_profile(XATRIX_DIGEST).unwrap();
        let table = &profile.items;
        let image_base = 0x4000_0000u64;
        // fabricate one item: weapon_blaster
        let base = image_base + table.table as u64;
        // classname ptr
        memory.cells.insert(base + table.classname as u64, 0x5000);
        memory.strings.insert(0x5000, "weapon_blaster".to_string());
        // flags: weapon_flag=1
        memory
            .cells
            .insert(base + table.flags as u64, table.weapon_flag as u32);
        memory.cells.insert(base + table.icon as u64, 0x5001);
        memory.strings.insert(0x5001, "icon_blaster".to_string());
        // ammo label empty
        if let Some((ammo_offset, _)) = table.ammo_name {
            memory.cells.insert(base + ammo_offset as u64, 0x5002);
            memory.strings.insert(0x5002, "".to_string());
        }
        // second row: ammo
        let base2 = image_base + table.table as u64 + table.stride as u64;
        memory.cells.insert(base2 + table.classname as u64, 0x5003);
        memory.strings.insert(0x5003, "ammo_shells".to_string());
        memory
            .cells
            .insert(base2 + table.flags as u64, table.ammunition_flag as u32);
        memory.cells.insert(base2 + table.icon as u64, 0x5004);
        memory.strings.insert(0x5004, "".to_string());
        if let Some((ammo_offset, _)) = table.ammo_name {
            memory.cells.insert(base2 + ammo_offset as u64, 0x5005);
            memory.strings.insert(0x5005, "".to_string());
        }
        memory
    }

    #[test]
    fn item_table_kernel_reads_classnames() {
        let profile = native_primary_command_profile(XATRIX_DIGEST).unwrap();
        let mut memory = fixture_memory();
        // Only first 2 rows are set; count is 48, others empty -> they will be skipped (non-weapon empty)
        // We truncate profile count for test by limiting to 2? Instead test the reader directly on 2-row slice.
        // For coverage we test that fixture produces at least the weapon item when count=2.
        let mut truncated = profile.clone();
        truncated.items.count = 2;
        let items =
            NativePrimaryCommandsLive::read_items(&memory, 0x4000_0000, &truncated).unwrap();
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].item, "q2:weapon_blaster");
        assert!(items[0].weapon);
        assert_eq!(items[1].item, "q2:ammo_shells");
        assert!(items[1].ammunition);
    }

    #[test]
    fn duplicate_classname_fails() {
        let profile = native_primary_command_profile(XATRIX_DIGEST).unwrap();
        let mut truncated = profile.clone();
        truncated.items.count = 2;
        let mut memory = fixture_memory();
        // make second row duplicate classname
        let base2 = 0x4000_0000u64 + profile.items.table as u64 + profile.items.stride as u64;
        memory
            .cells
            .insert(base2 + profile.items.classname as u64, 0x5000);
        memory.strings.insert(0x5000, "weapon_blaster".to_string());
        assert!(NativePrimaryCommandsLive::read_items(&memory, 0x4000_0000, &truncated).is_err());
    }

    #[test]
    fn give_drop_kernels() {
        assert_eq!(give_drop::ammo_amount(false, 10, 25), 25);
        assert_eq!(give_drop::ammo_amount(true, 10, 25), 15);
        assert!(give_drop::validate_ammo(i32::MAX).is_ok());
        assert!(give_drop::validate_ammo(i32::MIN).is_ok());
        assert!(give_drop::validate_ammo(0).is_ok());
    }

    #[test]
    fn inventory_cursor_and_navigation() {
        let profile = native_primary_inventory_profile(XATRIX_DIGEST).unwrap();
        assert_eq!(profile.count, 256);
        assert_eq!(NativePrimaryInventoryLive::source_count(0, true), 0);
        assert_eq!(NativePrimaryInventoryLive::source_count(5, true), 1);
        assert_eq!(NativePrimaryInventoryLive::source_count(7, false), 7);
        // cursor picks first unselected matching row
        let rows = vec![("a".to_string(), 1, false), ("b".to_string(), 2, false)];
        let selected = vec![];
        assert_eq!(
            NativePrimaryInventoryLive::cursor_row(&rows, 1, &selected)
                .unwrap()
                .0,
            "a"
        );
        assert_eq!(NativePrimaryInventoryLive::navigate_step(5, 0, 1), Some(1));
        assert_eq!(NativePrimaryInventoryLive::navigate_step(5, 0, -1), Some(4));
    }

    #[test]
    fn drop_profiles_gate_by_digest() {
        let classic = native_primary_drop_profile(XATRIX_DIGEST).unwrap();
        assert!(NativePrimaryDropLive::validate_profile(&classic).is_ok());
        let retail = native_primary_drop_profile(RERELEASE_DIGEST).unwrap();
        assert!(NativePrimaryDropLive::validate_profile(&retail).is_ok());
    }

    #[test]
    fn weapon_delay_scales() {
        assert_eq!(
            NativePrimaryWeaponsLive::weapon_delay_factor(0.5, 100.0),
            50.0
        );
    }
}
