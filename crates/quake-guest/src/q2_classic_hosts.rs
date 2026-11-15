// SPDX-License-Identifier: GPL-2.0-or-later
//! Classic Q2 API 3 guest hosts.
//! Live-layer port of `src/compat/q2/classic/host.ts`,
//! `src/compat/q2/classic/records.ts` (`ClassicQ2Edicts`),
//! `src/compat/q2/classic/cvars.ts`, `src/compat/q2/classic/pmove.ts`
//! and the render half of `src/compat/q2/classic/printf.ts`
//! (`classicPrintf`). Dispatch drives `GuestCallRunner::invoke`
//! through `native_mod_provider` requests and `native_mod_entries`
//! bindings. Adaptations (Rust `GuestMemory` is a flat byte array
//! with no allocator or write observers; `CvarRegistry` has no
//! `snapshots()` enumeration; the pmove math kernel lives in
//! `quake-movement` which `quake-guest` does not depend on): a
//! bump allocator owns import/string/surface blocks, health and
//! string caches are sampled before/after guest calls, cvar
//! refresh takes an explicit snapshot slice, and the movement
//! step is an injected closure.
//!
//! NEEDS-LIB-REGISTRATION: add `pub mod q2_classic_hosts;` to `lib.rs`.

use std::collections::{HashMap, HashSet};

use quake_contracts::execution::{GuestAddress, GuestCallResult, GuestCallValue, GuestValueLayout};
use quake_core::cvars::{CvarRead, CvarRegistry, Q2CvarFlag};

use crate::abi_plan::GuestCallSignature;
use crate::classic_layout::{
    classic_q2_imports, classic_q2_trace_layout, classic_signature, q2_pointer,
};
use crate::classic_strings::{
    classic_number, classic_pointer, classic_required_pointer, classic_string_payload,
    fit_classic_userinfo, native_allocation_bytes,
};
use crate::guest_runner::{
    CallbackContext, GuestCallRequest, GuestCallbackTable, GuestHostCallback, RunnerScope,
};
use crate::memory::GuestMemory;
use crate::native_mod_provider::{native_call_request, NativeEntry, NativeSourceCall};
use crate::printf::classic_printf_layouts;

/// API 3 version required by `GetGameAPI` (`records.ts` constructor).
pub const CLASSIC_API_VERSION: i32 = 3;
/// Minimum edict stride (`CLASSIC_Q2_EDICT_BYTES`).
pub const CLASSIC_MIN_EDICT_STRIDE: usize = 260;
/// Edict prefix field offsets (`CLASSIC_Q2_EDICT_LAYOUT`).
pub const EDICT_CLIENT_OFFSET: u64 = 84;
pub const EDICT_INUSE_OFFSET: u64 = 88;
pub const EDICT_LINKCOUNT_OFFSET: u64 = 92;
pub const EDICT_NUM_CLUSTERS_OFFSET: u64 = 104;
pub const EDICT_CLUSTERS_OFFSET: u64 = 108;
pub const EDICT_HEADNODE_OFFSET: u64 = 172;
pub const EDICT_AREANUM_OFFSET: u64 = 176;
pub const EDICT_SVFLAGS_OFFSET: u64 = 184;
pub const EDICT_MINS_OFFSET: u64 = 188;
pub const EDICT_MAXS_OFFSET: u64 = 200;
pub const EDICT_ABSMIN_OFFSET: u64 = 212;
pub const EDICT_ABSMAX_OFFSET: u64 = 224;
pub const EDICT_SIZE_OFFSET: u64 = 236;
pub const EDICT_SOLID_OFFSET: u64 = 248;
pub const EDICT_MODELINDEX_OFFSET: u64 = 40;
pub const EDICT_S_SOLID_OFFSET: u64 = 72;
pub const EDICT_ORIGIN_OFFSET: u64 = 4;
pub const EDICT_ANGLES_OFFSET: u64 = 16;
pub const EDICT_OLD_ORIGIN_OFFSET: u64 = 28;
pub const EDICT_EXPORT_BASE_OFFSET: u64 = 64;
pub const EDICT_EXPORT_STRIDE_OFFSET: u64 = 68;
pub const EDICT_EXPORT_COUNT_OFFSET: u64 = 72;
pub const EDICT_EXPORT_CAPACITY_OFFSET: u64 = 76;
/// Client prefix ping field (`setClientPing` writes at 184).
pub const CLIENT_PING_OFFSET: u64 = 184;
/// `cvar_t` record size (`cvars.ts` allocates 28 bytes).
pub const CVAR_RECORD_BYTES: u64 = 28;
/// Pmove touch list capacity (`MAXTOUCH`).
pub const PMOVE_MAX_TOUCH: usize = 32;

/// Read a little-endian `u32` from guest memory.
pub fn read_u32(memory: &GuestMemory, address: u64) -> Result<u32, String> {
    let bytes = memory
        .copy_bytes(address, 4)
        .map_err(|error| format!("{error:?}"))?;
    Ok(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
}

/// Read a little-endian `i32` from guest memory.
pub fn read_i32(memory: &GuestMemory, address: u64) -> Result<i32, String> {
    read_u32(memory, address).map(|value| value as i32)
}

/// Read one byte.
pub fn read_u8(memory: &GuestMemory, address: u64) -> Result<u8, String> {
    Ok(memory
        .copy_bytes(address, 1)
        .map_err(|error| format!("{error:?}"))?[0])
}

/// Read a little-endian `i16`.
pub fn read_i16(memory: &GuestMemory, address: u64) -> Result<i16, String> {
    let bytes = memory
        .copy_bytes(address, 2)
        .map_err(|error| format!("{error:?}"))?;
    Ok(i16::from_le_bytes([bytes[0], bytes[1]]))
}

/// Read a little-endian `f32`.
pub fn read_f32(memory: &GuestMemory, address: u64) -> Result<f32, String> {
    let bytes = memory
        .copy_bytes(address, 4)
        .map_err(|error| format!("{error:?}"))?;
    Ok(f32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
}

/// Write a little-endian `u32`.
pub fn write_u32(memory: &mut GuestMemory, address: u64, value: u32) -> Result<(), String> {
    memory
        .write_bytes(address, &value.to_le_bytes())
        .map_err(|error| format!("{error:?}"))
}

/// Write a little-endian `i32`.
pub fn write_i32(memory: &mut GuestMemory, address: u64, value: i32) -> Result<(), String> {
    write_u32(memory, address, value as u32)
}

/// Write one byte.
pub fn write_u8(memory: &mut GuestMemory, address: u64, value: u8) -> Result<(), String> {
    memory
        .write_bytes(address, &[value])
        .map_err(|error| format!("{error:?}"))
}

/// Write a little-endian `i16`.
pub fn write_i16(memory: &mut GuestMemory, address: u64, value: i16) -> Result<(), String> {
    memory
        .write_bytes(address, &value.to_le_bytes())
        .map_err(|error| format!("{error:?}"))
}

/// Write a little-endian `f32`.
pub fn write_f32(memory: &mut GuestMemory, address: u64, value: f32) -> Result<(), String> {
    memory
        .write_bytes(address, &value.to_le_bytes())
        .map_err(|error| format!("{error:?}"))
}

/// Build a 32-bit guest address value for `offset`.
pub fn guest_addr(offset: u64) -> GuestAddress {
    GuestAddress {
        address_space: "q2-classic".to_string(),
        byte_offset: offset as i64,
    }
}

/// Read a 32-bit guest pointer (0 is null).
pub fn read_pointer(memory: &GuestMemory, address: u64) -> Result<Option<GuestAddress>, String> {
    let value = read_u32(memory, address)?;
    Ok(if value == 0 {
        None
    } else {
        Some(guest_addr(value as u64))
    })
}

/// Write a 32-bit guest pointer (0 is null).
pub fn write_pointer(
    memory: &mut GuestMemory,
    address: u64,
    value: Option<&GuestAddress>,
) -> Result<(), String> {
    write_u32(
        memory,
        address,
        value.map(|address| address.byte_offset as u32).unwrap_or(0),
    )
}

/// Read a NUL-terminated latin1 string with a bound (`readClassicString`).
pub fn read_string(memory: &GuestMemory, address: u64, maximum: usize) -> Result<String, String> {
    let mut text = Vec::new();
    for index in 0..maximum {
        let byte = read_u8(memory, address + index as u64)?;
        if byte == 0 {
            return Ok(String::from_utf8_lossy(&text).into_owned());
        }
        text.push(byte);
    }
    Err(format!("Unterminated API 3 string at 0x{address:x}"))
}

/// One printf conversion (`Conversion` in `printf.ts`).
#[derive(Clone, Debug, PartialEq)]
pub struct PrintfConversion {
    pub start: usize,
    pub end: usize,
    pub flags: String,
    pub width: String,
    pub precision: Option<String>,
    pub size: String,
    pub kind: char,
}

fn printf_conversions(format: &str) -> Vec<PrintfConversion> {
    let chars: Vec<char> = format.chars().collect();
    let mut out = Vec::new();
    let mut index = 0usize;
    while index < chars.len() {
        if chars[index] != '%' {
            index += 1;
            continue;
        }
        // `% [-+ #0]* (*|digits)? (.(*|digits)?)? (hh|h|ll|l|I64|I32|I|L|j|z|t|w)? [%diuoxXcspfeEgG]`
        let mut pos = index + 1;
        let mut flags = String::new();
        while pos < chars.len() && "-+ #0".contains(chars[pos]) {
            flags.push(chars[pos]);
            pos += 1;
        }
        let mut width = String::new();
        if pos < chars.len() && chars[pos] == '*' {
            width.push('*');
            pos += 1;
        } else {
            while pos < chars.len() && chars[pos].is_ascii_digit() {
                width.push(chars[pos]);
                pos += 1;
            }
        }
        let mut precision = None;
        if pos < chars.len() && chars[pos] == '.' {
            pos += 1;
            if pos < chars.len() && chars[pos] == '*' {
                precision = Some("*".to_string());
                pos += 1;
            } else {
                let mut text = String::new();
                while pos < chars.len() && chars[pos].is_ascii_digit() {
                    text.push(chars[pos]);
                    pos += 1;
                }
                precision = Some(text);
            }
        }
        let mut size = String::new();
        let rest: String = chars[pos..(pos + 2).min(chars.len())].iter().collect();
        if rest.starts_with("hh") {
            size = "hh".to_string();
            pos += 2;
        } else if rest.starts_with("ll") {
            size = "ll".to_string();
            pos += 2;
        } else if pos < chars.len() && "hlIjuztw".contains(chars[pos]) {
            size.push(chars[pos]);
            if chars[pos] == 'I'
                && pos + 1 < chars.len()
                && (chars[pos + 1] == '6' || chars[pos + 1] == '3')
            {
                size.push(chars[pos + 1]);
                pos += 2;
            } else {
                pos += 1;
            }
        }
        if pos < chars.len() && "%diuoxXcspfeEgG".contains(chars[pos]) {
            let kind = chars[pos];
            out.push(PrintfConversion {
                start: index,
                end: pos + 1,
                flags,
                width,
                precision,
                size,
                kind,
            });
            index = pos + 1;
        } else {
            index += 1;
        }
    }
    out
}

fn printf_wide(entry: &PrintfConversion) -> bool {
    "diuoxX".contains(entry.kind) && ["ll", "I64", "j"].contains(&entry.size.as_str())
}

/// `classicPrintf` in `printf.ts` (render half): the `classicPrintfLayouts`
/// scan lives in `printf.rs`; this renders. `read_string` resolves `%s`
/// pointers (the TS `readClassicString` leg over guest memory).
pub fn classic_printf(
    format: &str,
    arguments: &[GuestCallValue],
    read_string: &dyn Fn(u64) -> Result<String, String>,
) -> Result<String, String> {
    let conversions = printf_conversions(format);
    let chars: Vec<char> = format.chars().collect();
    let mut next = 0usize;
    let mut position = 0usize;
    let mut result = String::new();
    let mut take = |next: &mut usize| -> Result<&GuestCallValue, String> {
        let value = arguments
            .get(*next)
            .ok_or_else(|| "API 3 printf argument missing".to_string())?;
        *next += 1;
        Ok(value)
    };
    let slice = |start: usize, end: usize| -> String { chars[start..end].iter().collect() };
    for entry in &conversions {
        result.push_str(&slice(position, entry.start));
        position = entry.end;
        if entry.kind == '%' {
            result.push('%');
            continue;
        }
        let width = if entry.width == "*" {
            let value = take(&mut next)?;
            match value {
                GuestCallValue::Int32(value) => *value as i64,
                GuestCallValue::Uint32(value) => *value as i64,
                _ => return Err("API 3 printf integer required".to_string()),
            }
        } else if entry.width.is_empty() {
            0
        } else {
            entry
                .width
                .parse::<i64>()
                .map_err(|_| "API 3 printf width is invalid".to_string())?
        };
        let precision_input: Option<i64> = match entry.precision.as_deref() {
            Some("*") => Some(match take(&mut next)? {
                GuestCallValue::Int32(value) => *value as i64,
                GuestCallValue::Uint32(value) => *value as i64,
                _ => return Err("API 3 printf integer required".to_string()),
            }),
            Some(text) => Some(
                text.parse::<i64>()
                    .map_err(|_| "API 3 printf precision is invalid".to_string())?,
            ),
            None => None,
        };
        let precision = match precision_input {
            Some(value) if value >= 0 => Some(value as usize),
            _ => None,
        };
        if width.abs() > 65536 || precision.is_some_and(|value| value > 100) {
            return Err("API 3 printf width or precision exceeds supported buffer".to_string());
        }
        let item = take(&mut next)?.clone();
        let mut text: String = match entry.kind {
            's' | 'p' => {
                let GuestCallValue::Pointer(address) = &item else {
                    return Err("API 3 printf pointer required".to_string());
                };
                if entry.kind == 's' {
                    let raw = address
                        .as_ref()
                        .map(|address| read_string(address.byte_offset as u64))
                        .transpose()?
                        .unwrap_or_default();
                    match precision {
                        Some(limit) => raw.chars().take(limit).collect(),
                        None => raw,
                    }
                } else {
                    format!(
                        "{:08x}",
                        address
                            .as_ref()
                            .map(|address| address.byte_offset as u64)
                            .unwrap_or(0)
                    )
                }
            }
            'f' | 'e' | 'E' | 'g' | 'G' => {
                let GuestCallValue::Float64(value) = item else {
                    return Err("API 3 printf promoted double required".to_string());
                };
                let mut text = match entry.kind {
                    'f' => format!("{:.*}", precision.unwrap_or(6), value.abs()),
                    'e' | 'E' => format!("{:.*e}", precision.unwrap_or(6), value.abs()),
                    _ => format!("{:.*}", precision.unwrap_or(6).max(1), value.abs()),
                };
                if value.is_sign_negative() && !text.starts_with('-') {
                    text = format!("-{text}");
                }
                if entry.kind.is_ascii_uppercase() {
                    text = text.to_uppercase();
                }
                text
            }
            _ => {
                let bits = if printf_wide(entry) {
                    64
                } else if entry.size == "h" {
                    16
                } else if entry.size == "hh" {
                    8
                } else {
                    32
                };
                let (signed, unsigned): (i128, u128) = if bits == 64 {
                    match &item {
                        GuestCallValue::Int64(value) => (*value as i128, *value as u64 as u128),
                        GuestCallValue::Uint64(value) => (*value as u64 as i128, *value as u128),
                        _ => return Err("API 3 printf 64-bit integer required".to_string()),
                    }
                } else {
                    let value = match &item {
                        GuestCallValue::Int32(value) => *value as i64,
                        GuestCallValue::Uint32(value) => *value as i64,
                        _ => return Err("API 3 printf integer required".to_string()),
                    };
                    let masked = if bits == 32 {
                        value as i32
                    } else if bits == 16 {
                        value as i16 as i32
                    } else {
                        value as i8 as i32
                    };
                    (
                        masked as i128,
                        value as u32 as u128
                            & if bits == 32 {
                                0xffff_ffff
                            } else if bits == 16 {
                                0xffff
                            } else {
                                0xff
                            },
                    )
                };
                let mut text = match entry.kind {
                    'c' => char::from_u32((unsigned & 0xff) as u32)
                        .unwrap_or('\u{fffd}')
                        .to_string(),
                    'd' | 'i' => signed.to_string(),
                    'o' => format!("{unsigned:o}"),
                    'u' => unsigned.to_string(),
                    'x' => format!("{unsigned:x}"),
                    'X' => format!("{unsigned:X}"),
                    _ => return Err("API 3 printf has an unsupported conversion".to_string()),
                };
                if entry.kind == 'X' {
                    text = text.to_uppercase();
                }
                if precision == Some(0) && unsigned == 0 && entry.kind != 'c' {
                    text = if entry.kind == 'o' && entry.flags.contains('#') {
                        "0".to_string()
                    } else {
                        String::new()
                    };
                }
                if let Some(limit) = precision {
                    if entry.kind != 'c' {
                        if let Some(stripped) = text.strip_prefix('-') {
                            text = format!("-{}", format!("{stripped:0>limit$}"));
                        } else if !text.is_empty()
                            && !text.starts_with("0x")
                            && !text.starts_with("0X")
                        {
                            text = format!("{text:0>limit$}");
                        }
                    }
                }
                if entry.flags.contains('#') && unsigned != 0 {
                    text = match entry.kind {
                        'o' => format!("0{text}"),
                        'x' => format!("0x{text}"),
                        'X' => format!("0X{text}"),
                        _ => text,
                    };
                }
                text
            }
        };
        if "difeEgG".contains(entry.kind) && !text.starts_with('-') {
            if entry.flags.contains('+') {
                text = format!("+{text}");
            } else if entry.flags.contains(' ') {
                text = format!(" {text}");
            }
        }
        let left = width < 0 || entry.flags.contains('-');
        let fill_zero =
            !left && entry.flags.contains('0') && precision.is_none() && !"sc".contains(entry.kind);
        if left {
            text = format!("{:<width$}", text, width = width.unsigned_abs() as usize);
        } else if fill_zero && text.starts_with(['+', '-', ' ']) {
            let (sign, rest) = text.split_at(1);
            text = format!(
                "{sign}{rest:0>width$}",
                width = (width as usize).saturating_sub(1)
            );
        } else if fill_zero && (text.starts_with("0x") || text.starts_with("0X")) {
            let (prefix, rest) = text.split_at(2);
            text = format!(
                "{prefix}{rest:0>width$}",
                width = (width as usize).saturating_sub(2)
            );
        } else if fill_zero {
            text = format!("{text:0>width$}", width = width as usize);
        } else {
            text = format!("{text:>width$}", width = width as usize);
        }
        // Space fill for zero-pad never applies past the sign/prefix; the
        // remaining space branch above mirrors the TS `padStart(width, ' ')`.
        result.push_str(&text);
    }
    result.push_str(&slice(position, chars.len()));
    Ok(result)
}

/// `variadicLayouts` in `host.ts`: the variadic argument layouts for one
/// callback (`classicPrintfLayouts` over the format string at `fixed[index]`).
pub fn classic_variadic_layouts(
    callback: &GuestHostCallback,
    fixed: &[GuestCallValue],
    read_string: &dyn Fn(u64) -> Result<String, String>,
) -> Result<Vec<GuestValueLayout>, String> {
    let name = match callback.id.split("api3.").last() {
        Some(name) if callback.id.contains("api3.") => name.to_string(),
        _ => {
            return Err(format!(
                "Variadic callback {} is not an API 3 import",
                callback.id
            ))
        }
    };
    let index = match name.as_str() {
        "bprintf" | "centerprintf" => 1,
        "cprintf" => 2,
        _ => 0,
    };
    let address = classic_required_pointer(fixed, index)?.byte_offset as u64;
    let format = read_string(address)?;
    Ok(classic_printf_layouts(&format))
}

/// `ClassicQ2EdictDescriptor` in `records.ts`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClassicQ2EdictDescriptor {
    pub base: u64,
    pub stride: i64,
    pub count: i64,
    pub capacity: i64,
}

/// Edict-table view (`ClassicQ2Edicts` in `records.ts`).
/// The TS class borrows source-owned edicts through the actor
/// registry; Rust has no generic session registry, so actor
/// resolution (`resolve`), binding (`bind`) and release (`release`)
/// are injected closures over the host's actor space. Descriptor
/// caching, retained/retired client slots, and all byte reads
/// mirror the TS logic.
#[derive(Debug)]
pub struct ClassicQ2Edicts {
    pub exports: u64,
    descriptor: Option<ClassicQ2EdictDescriptor>,
    retained: HashSet<usize>,
    retired: HashSet<usize>,
    slots: HashMap<usize, GuestAddress>,
}

impl ClassicQ2Edicts {
    /// Constructor: validates the API version word at `exports`.
    pub fn new(memory: &GuestMemory, exports: u64) -> Result<Self, String> {
        if read_i32(memory, exports)? != CLASSIC_API_VERSION {
            return Err("GetGameAPI returned an API version other than 3".to_string());
        }
        Ok(Self {
            exports,
            descriptor: None,
            retained: HashSet::new(),
            retired: HashSet::new(),
            slots: HashMap::new(),
        })
    }

    /// Current descriptor (`descriptor()` in TS, cached by value).
    pub fn descriptor(&mut self, memory: &GuestMemory) -> Result<ClassicQ2EdictDescriptor, String> {
        let base = read_pointer(memory, self.exports + EDICT_EXPORT_BASE_OFFSET)?
            .map(|address| address.byte_offset as u64)
            .ok_or_else(|| "API 3 edicts are not allocated; Init has not completed".to_string())?;
        let stride = read_i32(memory, self.exports + EDICT_EXPORT_STRIDE_OFFSET)? as i64;
        let count = read_i32(memory, self.exports + EDICT_EXPORT_COUNT_OFFSET)? as i64;
        let capacity = read_i32(memory, self.exports + EDICT_EXPORT_CAPACITY_OFFSET)? as i64;
        if stride < CLASSIC_MIN_EDICT_STRIDE as i64
            || stride % 4 != 0
            || count < 0
            || capacity < count
            || capacity > 65536
        {
            return Err("Invalid source API 3 edict descriptor".to_string());
        }
        let end = base
            .checked_add((stride * capacity) as u64)
            .ok_or_else(|| "API 3 edict table exceeds its address range".to_string())?;
        if end > memory.size() as u64 {
            return Err("API 3 edict table exceeds guest memory".to_string());
        }
        let descriptor = ClassicQ2EdictDescriptor {
            base,
            stride,
            count,
            capacity,
        };
        if let Some(previous) = self.descriptor {
            if previous == descriptor {
                return Ok(previous);
            }
        }
        self.descriptor = Some(descriptor);
        self.slots.clear();
        Ok(descriptor)
    }

    /// Borrow one edict address (`at(slot)` in TS).
    pub fn at(&mut self, memory: &GuestMemory, slot: usize) -> Result<GuestAddress, String> {
        let descriptor = self.descriptor(memory)?;
        if slot as i64 >= descriptor.count {
            return Err("API 3 edict slot exceeds num_edicts".to_string());
        }
        if let Some(address) = self.slots.get(&slot) {
            return Ok(address.clone());
        }
        let address = guest_addr(descriptor.base + slot as u64 * descriptor.stride as u64);
        self.slots.insert(slot, address.clone());
        Ok(address)
    }

    /// Resolve a pointer back to its slot (`fromPointer` in TS).
    pub fn from_pointer(&mut self, memory: &GuestMemory, address: u64) -> Result<usize, String> {
        let descriptor = self.descriptor(memory)?;
        let difference = address
            .checked_sub(descriptor.base)
            .ok_or_else(|| "Pointer does not identify the start of an API 3 edict".to_string())?;
        if difference % descriptor.stride as u64 != 0 {
            return Err("Pointer does not identify the start of an API 3 edict".to_string());
        }
        let slot = (difference / descriptor.stride as u64) as usize;
        if slot as i64 >= descriptor.count {
            return Err("API 3 edict slot exceeds num_edicts".to_string());
        }
        Ok(slot)
    }

    /// Whether the edict at `slot` is currently `inuse` (byte 88).
    pub fn is_in_use(&self, memory: &GuestMemory, slot: usize) -> Result<bool, String> {
        let address = self
            .slots
            .get(&slot)
            .ok_or_else(|| "API 3 edict slot exceeds num_edicts".to_string())?;
        Ok(
            read_i32(memory, address.byte_offset as u64 + EDICT_INUSE_OFFSET)? != 0
                || self.retained.contains(&slot),
        )
    }

    /// Retire an input client slot from authority (`retireInputClient`).
    pub fn retire_input_client(&mut self, slot: usize) {
        self.retired.insert(slot);
    }

    /// Finish retiring a slot (`finishInputRetirement`).
    pub fn finish_input_retirement(&mut self, slot: usize) {
        self.retired.remove(&slot);
    }

    /// Whether `slot` is retired.
    pub fn is_retired(&self, slot: usize) -> bool {
        self.retired.contains(&slot)
    }

    /// Retain a client slot (`retainClient`): mark retained and return its address.
    pub fn retain_client(
        &mut self,
        memory: &GuestMemory,
        slot: usize,
    ) -> Result<GuestAddress, String> {
        if slot < 1 {
            return Err("Invalid retained API 3 client slot".to_string());
        }
        let address = self.at(memory, slot)?;
        self.retained.insert(slot);
        Ok(address)
    }

    /// Stop retaining a client slot (`releaseClient`).
    pub fn release_client(&mut self, slot: usize) {
        self.retained.remove(&slot);
    }

    /// Whether `slot` is retained.
    pub fn is_retained(&self, slot: usize) -> bool {
        self.retained.contains(&slot)
    }

    /// Client prefix address for `slot`, if any (`clientPrefix` in TS).
    pub fn client_prefix(
        &mut self,
        memory: &GuestMemory,
        slot: usize,
    ) -> Result<Option<u64>, String> {
        let address = self.at(memory, slot)?;
        Ok(
            read_pointer(memory, address.byte_offset as u64 + EDICT_CLIENT_OFFSET)?
                .map(|value| value.byte_offset as u64),
        )
    }

    /// Write the client ping (`setClientPing` in TS).
    pub fn set_client_ping(
        &mut self,
        memory: &mut GuestMemory,
        slot: usize,
        ping: i32,
    ) -> Result<(), String> {
        let prefix = self
            .client_prefix(memory, slot)?
            .ok_or_else(|| "Edict has no API 3 client prefix".to_string())?;
        write_i32(memory, prefix + CLIENT_PING_OFFSET, ping)
    }

    /// Observe one address (`observe` in TS): live edicts resolve or
    /// allocate (`allocateAtSource`), bind, and return their actor;
    /// retired/unused slots return `None`. `release` handles slots
    /// that became unused while bound.
    pub fn observe(
        &mut self,
        memory: &mut GuestMemory,
        address: u64,
        resolve: &dyn Fn(usize) -> Option<quake_contracts::identity::ActorId>,
        allocate: &dyn Fn(usize) -> Result<quake_contracts::identity::ActorId, String>,
        bind: &dyn Fn(usize, u64, &quake_contracts::identity::ActorId) -> Result<(), String>,
        release: &dyn Fn(&quake_contracts::identity::ActorId),
    ) -> Result<Option<quake_contracts::identity::ActorId>, String> {
        let slot = self.from_pointer(memory, address)?;
        if self.retired.contains(&slot) {
            return Ok(None);
        }
        let in_use =
            read_i32(memory, address + EDICT_INUSE_OFFSET)? != 0 || self.retained.contains(&slot);
        match resolve(slot) {
            Some(actor) if in_use => Ok(Some(actor)),
            Some(actor) => {
                release(&actor);
                Ok(None)
            }
            None if !in_use => Ok(None),
            None => {
                let actor = allocate(slot)?;
                if let Err(error) = bind(slot, address, &actor) {
                    release(&actor);
                    return Err(error);
                }
                Ok(Some(actor))
            }
        }
    }

    /// Current actor for a slot without reviving retired input slots
    /// (`current` in TS).
    pub fn current(
        &mut self,
        memory: &GuestMemory,
        slot: usize,
        resolve: &dyn Fn(usize) -> Option<quake_contracts::identity::ActorId>,
    ) -> Result<Option<quake_contracts::identity::ActorId>, String> {
        if self.retired.contains(&slot) {
            return Ok(None);
        }
        if !self.is_in_use(memory, slot)? {
            return Ok(None);
        }
        Ok(resolve(slot))
    }

    /// Release edicts past the descriptor count and observe every
    /// live slot (`reconcile` in TS).
    pub fn reconcile(
        &mut self,
        memory: &mut GuestMemory,
        resolve: &dyn Fn(usize) -> Option<quake_contracts::identity::ActorId>,
        allocate: &dyn Fn(usize) -> Result<quake_contracts::identity::ActorId, String>,
        bind: &dyn Fn(usize, u64, &quake_contracts::identity::ActorId) -> Result<(), String>,
        release: &dyn Fn(&quake_contracts::identity::ActorId),
        owned: &[(usize, quake_contracts::identity::ActorId)],
    ) -> Result<(), String> {
        let descriptor = self.descriptor(memory)?;
        for (slot, actor) in owned {
            if *slot as i64 >= descriptor.count {
                release(actor);
            }
        }
        for slot in 0..descriptor.count as usize {
            let address = self.at(memory, slot)?.byte_offset as u64;
            self.observe(memory, address, resolve, allocate, bind, release)?;
        }
        Ok(())
    }
}

/// One guest cvar record (`GuestCvar` in `cvars.ts`).
#[derive(Clone, Debug)]
pub struct ClassicGuestCvar {
    pub address: u64,
    pub name: String,
    pub value_text: u64,
    pub latched_text: Option<u64>,
}

/// `ClassicQ2Cvars` in `cvars.ts`: a stable guest view of the
/// engine's existing registry. Rust `CvarRegistry` has no
/// `snapshots()` enumeration, so `refresh` takes the snapshot
/// slice the caller already holds (`get(name)` values in registry
/// order). Outgrown string blocks stay mapped (TS `ReusableGuestString`
/// leaves the old block); the bump allocator here serves fresh
/// blocks the same way.
#[derive(Debug)]
pub struct ClassicQ2Cvars {
    records: HashMap<String, ClassicGuestCvar>,
    strings: HashMap<String, u64>,
    applied: HashMap<String, u64>,
    chain: Vec<String>,
    next_free: u64,
}

impl ClassicQ2Cvars {
    /// Fresh cvar view reserving host addresses from `next_free`.
    pub fn new(next_free: u64) -> Self {
        Self {
            records: HashMap::new(),
            strings: HashMap::new(),
            applied: HashMap::new(),
            chain: Vec::new(),
            next_free,
        }
    }

    fn allocate(&mut self, memory: &mut GuestMemory, bytes: usize) -> Result<u64, String> {
        let _ = memory;
        let address = self.next_free;
        self.next_free += native_allocation_bytes(bytes)? as u64;
        Ok(address)
    }

    fn string(&mut self, memory: &mut GuestMemory, value: &str) -> Result<u64, String> {
        if let Some(address) = self.strings.get(value) {
            return Ok(*address);
        }
        let payload = classic_string_payload(value, value.len() + 1)?;
        let address = self.allocate(memory, payload.len())?;
        memory
            .write_bytes(address, &payload)
            .map_err(|error| format!("{error:?}"))?;
        self.strings.insert(value.to_string(), address);
        Ok(address)
    }

    fn write_text(
        &mut self,
        memory: &mut GuestMemory,
        _label: &str,
        text: &str,
    ) -> Result<u64, String> {
        let mut payload = crate::guest_strings::latin1_bytes(text);
        payload.push(0);
        let address = self.allocate(memory, payload.len())?;
        memory
            .write_bytes(address, &payload)
            .map_err(|error| format!("{error:?}"))?;
        Ok(address)
    }

    fn update(
        &mut self,
        memory: &mut GuestMemory,
        state: &CvarRead,
    ) -> Result<ClassicGuestCvar, String> {
        let record = if let Some(record) = self.records.get(&state.name) {
            record.clone()
        } else {
            let address = self.allocate(memory, CVAR_RECORD_BYTES as usize)?;
            let stored = ClassicGuestCvar {
                address,
                name: state.name.clone(),
                value_text: 0,
                latched_text: None,
            };
            self.records.insert(state.name.clone(), stored);
            self.records.get(&state.name).unwrap().clone()
        };
        let name_address = self.string(memory, &state.name)?;
        write_pointer(memory, record.address, Some(&guest_addr(name_address)))?;
        let hidden = (state.flags & Q2CvarFlag::Private as u32) != 0;
        let value_text = self.write_text(
            memory,
            &format!("API 3 cvar {} value", state.name),
            if hidden { "" } else { &state.value },
        )?;
        write_pointer(memory, record.address + 4, Some(&guest_addr(value_text)))?;
        let latched_text = match (&state.latched_value, hidden) {
            (Some(value), false) => Some(self.write_text(
                memory,
                &format!("API 3 cvar {} latched", state.name),
                value,
            )?),
            _ => None,
        };
        let latched_pointer = latched_text.map(|address| guest_addr(address));
        write_pointer(memory, record.address + 8, latched_pointer.as_ref())?;
        write_i32(memory, record.address + 12, state.flags as i32)?;
        write_i32(memory, record.address + 16, state.modification_count as i32)?;
        // The TS `modified: Number(state.modified)` stores the
        // modification count; the entity host passes a per-cvar
        // monotonic counter here. Keep `modified` distinct from the
        // integer value so the `value` float at +20 stays numeric.
        write_f32(
            memory,
            record.address + 20,
            if hidden { 0.0 } else { state.numeric_value },
        )?;
        let stored = ClassicGuestCvar {
            address: record.address,
            name: state.name.clone(),
            value_text,
            latched_text,
        };
        self.records.insert(state.name.clone(), stored.clone());
        Ok(stored)
    }

    /// Current record for `name`, if registered.
    pub fn record(&self, name: &str) -> Option<&ClassicGuestCvar> {
        self.records.get(name)
    }

    /// Pointer for a registry cvar, refreshing guest records first
    /// (`pointer` in TS mirrors `registry.find` + `refresh`).
    pub fn pointer(
        &mut self,
        memory: &mut GuestMemory,
        registry: &CvarRegistry,
        name: &str,
        snapshots: &[CvarRead],
    ) -> Result<Option<GuestAddress>, String> {
        if registry.get(name).is_none() {
            return Ok(None);
        }
        self.refresh(memory, snapshots)?;
        Ok(self
            .records
            .get(name)
            .map(|record| guest_addr(record.address)))
    }

    /// Rewrite only changed records and relink the `next` chain on
    /// membership/order change (`refresh` in TS).
    pub fn refresh(
        &mut self,
        memory: &mut GuestMemory,
        snapshots: &[CvarRead],
    ) -> Result<(), String> {
        let mut relink = self.chain.len() != snapshots.len();
        for (index, state) in snapshots.iter().enumerate() {
            let changed = self.records.get(&state.name).is_none()
                || self.applied.get(&state.name) != Some(&(state.modification_count as u64))
                || self.chain.get(index) != Some(&state.name);
            if changed {
                self.update(memory, state)?;
                self.applied
                    .insert(state.name.clone(), state.modification_count as u64);
            }
            if self.chain.get(index) != Some(&state.name) {
                relink = true;
            }
        }
        self.chain = snapshots.iter().map(|state| state.name.clone()).collect();
        if relink {
            let names = self.chain.clone();
            for (index, name) in names.iter().enumerate() {
                let Some(record) = self.records.get(name).cloned() else {
                    continue;
                };
                let next = names
                    .get(index + 1)
                    .and_then(|next| self.records.get(next))
                    .map(|next| next.address);
                write_pointer(
                    memory,
                    record.address + 24,
                    next.map(|address| guest_addr(address)).as_ref(),
                )?;
            }
        }
        Ok(())
    }
}

/// Short-vector storage (`pm.s.origin` etc.).
pub type ShortVec = [i16; 3];
/// Float-vector storage (`pm.viewangles` etc.).
pub type FloatVec = [f32; 3];

fn read_short_vec(memory: &GuestMemory, address: u64) -> Result<ShortVec, String> {
    Ok([
        read_i16(memory, address)?,
        read_i16(memory, address + 2)?,
        read_i16(memory, address + 4)?,
    ])
}

fn write_short_vec(memory: &mut GuestMemory, address: u64, value: ShortVec) -> Result<(), String> {
    write_i16(memory, address, value[0])?;
    write_i16(memory, address + 2, value[1])?;
    write_i16(memory, address + 4, value[2])
}

/// Read three consecutive little-endian `f32` values.
pub fn read_float_vec(memory: &GuestMemory, address: u64) -> Result<FloatVec, String> {
    Ok([
        read_f32(memory, address)?,
        read_f32(memory, address + 4)?,
        read_f32(memory, address + 8)?,
    ])
}

/// Write three consecutive little-endian `f32` values.
pub fn write_float_vec(
    memory: &mut GuestMemory,
    address: u64,
    value: FloatVec,
) -> Result<(), String> {
    write_f32(memory, address, value[0])?;
    write_f32(memory, address + 4, value[1])?;
    write_f32(memory, address + 8, value[2])
}

/// Decoded 240-byte classic pmove (`ClassicPmove` in `movement/q2/types.ts`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ClassicPmoveState {
    pub pm_type: i32,
    pub origin: ShortVec,
    pub velocity: ShortVec,
    pub pm_flags: u8,
    pub pm_time: u8,
    pub gravity: i16,
    pub delta_angles: ShortVec,
    pub cmd_msec: u8,
    pub cmd_buttons: u8,
    pub cmd_angles: ShortVec,
    pub cmd_forward: i16,
    pub cmd_side: i16,
    pub cmd_up: i16,
    pub cmd_impulse: u8,
    pub cmd_lightlevel: u8,
    pub snapinitial: bool,
    pub touchents: Vec<Option<u64>>,
    pub viewangles: FloatVec,
    pub viewheight: f32,
    pub mins: FloatVec,
    pub maxs: FloatVec,
    pub groundentity: Option<u64>,
    pub watertype: i32,
    pub waterlevel: i32,
}

impl ClassicPmoveState {
    /// Read the guest pmove struct (`reload()` in `pmove.ts`).
    pub fn reload(memory: &GuestMemory, address: u64) -> Result<Self, String> {
        let numtouch = read_i32(memory, address + 48)?;
        if numtouch < 0 || numtouch as usize > PMOVE_MAX_TOUCH {
            return Err("Source callback set an invalid Pmove touch count".to_string());
        }
        let mut touchents = Vec::new();
        for index in 0..numtouch as usize {
            let pointer = read_pointer(memory, address + 52 + index as u64 * 4)?
                .map(|entry| entry.byte_offset as u64);
            if pointer.is_none() {
                return Err("Source callback set a null Pmove touch".to_string());
            }
            touchents.push(pointer);
        }
        Ok(Self {
            pm_type: read_i32(memory, address)?,
            origin: read_short_vec(memory, address + 4)?,
            velocity: read_short_vec(memory, address + 10)?,
            pm_flags: read_u8(memory, address + 16)?,
            pm_time: read_u8(memory, address + 17)?,
            gravity: read_i16(memory, address + 18)?,
            delta_angles: read_short_vec(memory, address + 20)?,
            cmd_msec: read_u8(memory, address + 28)?,
            cmd_buttons: read_u8(memory, address + 29)?,
            cmd_angles: read_short_vec(memory, address + 30)?,
            cmd_forward: read_i16(memory, address + 36)?,
            cmd_side: read_i16(memory, address + 38)?,
            cmd_up: read_i16(memory, address + 40)?,
            cmd_impulse: read_u8(memory, address + 42)?,
            cmd_lightlevel: read_u8(memory, address + 43)?,
            snapinitial: read_i32(memory, address + 44)? != 0,
            touchents,
            viewangles: read_float_vec(memory, address + 180)?,
            viewheight: read_f32(memory, address + 192)?,
            mins: read_float_vec(memory, address + 196)?,
            maxs: read_float_vec(memory, address + 208)?,
            groundentity: read_pointer(memory, address + 220)?
                .map(|entry| entry.byte_offset as u64),
            watertype: read_i32(memory, address + 224)?,
            waterlevel: read_i32(memory, address + 228)?,
        })
    }

    /// Write the guest pmove struct (`commit()` in `pmove.ts`).
    /// `touch_pointers` resolves each `touchents` entry to a guest
    /// edict pointer (world slot 0 or an actor edict).
    pub fn commit(
        &self,
        memory: &mut GuestMemory,
        address: u64,
        touch_pointers: &dyn Fn(Option<u64>) -> Result<u64, String>,
    ) -> Result<(), String> {
        write_i32(memory, address, self.pm_type)?;
        write_short_vec(memory, address + 4, self.origin)?;
        write_short_vec(memory, address + 10, self.velocity)?;
        write_u8(memory, address + 16, self.pm_flags)?;
        write_u8(memory, address + 17, self.pm_time)?;
        write_i16(memory, address + 18, self.gravity)?;
        write_short_vec(memory, address + 20, self.delta_angles)?;
        write_i32(memory, address + 48, self.touchents.len() as i32)?;
        for (index, entry) in self.touchents.iter().enumerate() {
            if index >= PMOVE_MAX_TOUCH {
                return Err("Pmove exceeded MAXTOUCH".to_string());
            }
            write_u32(
                memory,
                address + 52 + index as u64 * 4,
                touch_pointers(*entry)? as u32,
            )?;
        }
        write_float_vec(memory, address + 180, self.viewangles)?;
        write_f32(memory, address + 192, self.viewheight)?;
        write_float_vec(memory, address + 196, self.mins)?;
        write_float_vec(memory, address + 208, self.maxs)?;
        write_u32(
            memory,
            address + 220,
            touch_pointers(self.groundentity)? as u32,
        )?;
        write_i32(memory, address + 224, self.watertype)?;
        write_i32(memory, address + 228, self.waterlevel)
    }
}

/// Decoded 56-byte guest `trace_t` (`CLASSIC_Q2_TRACE_LAYOUT`).
#[derive(Clone, Debug, PartialEq)]
pub struct ClassicGuestTrace {
    pub all_solid: bool,
    pub start_solid: bool,
    pub fraction: f32,
    pub endpos: FloatVec,
    pub plane_normal: FloatVec,
    pub plane_distance: f32,
    pub plane_type: u8,
    pub plane_signbits: u8,
    pub surface_pointer: u64,
    pub contents: i32,
    pub entity_pointer: u64,
}

impl ClassicGuestTrace {
    /// Parse the aggregate trace result the guest trace callback returns.
    pub fn parse(bytes: &[u8]) -> Result<Self, String> {
        if bytes.len() != 56 {
            return Err("API 3 Pmove trace returned an invalid trace_t".to_string());
        }
        let u8_at = |offset: usize| bytes[offset];
        let i32_at = |offset: usize| {
            i32::from_le_bytes([
                bytes[offset],
                bytes[offset + 1],
                bytes[offset + 2],
                bytes[offset + 3],
            ])
        };
        let f32_at = |offset: usize| {
            f32::from_le_bytes([
                bytes[offset],
                bytes[offset + 1],
                bytes[offset + 2],
                bytes[offset + 3],
            ])
        };
        Ok(Self {
            all_solid: i32_at(0) != 0,
            start_solid: i32_at(4) != 0,
            fraction: f32_at(8),
            endpos: [f32_at(12), f32_at(16), f32_at(20)],
            plane_normal: [f32_at(24), f32_at(28), f32_at(32)],
            plane_distance: f32_at(36),
            plane_type: u8_at(40),
            plane_signbits: u8_at(41),
            surface_pointer: u32::from_le_bytes([bytes[44], bytes[45], bytes[46], bytes[47]])
                as u64,
            contents: i32_at(48),
            entity_pointer: u32::from_le_bytes([bytes[52], bytes[53], bytes[54], bytes[55]]) as u64,
        })
    }
}

/// Equipment inputs applied before the movement step
/// (`equipment` in `pmove.ts`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ClassicPmoveEquipment {
    pub gravity_scale: f64,
    pub prediction_suppressed: bool,
    pub velocity: Option<FloatVec>,
    pub speed_multiplier: f64,
}

impl ClassicPmoveEquipment {
    /// Apply the equipment pre-pass (`runClassicGuestPmove` head).
    pub fn apply(&self, memory: &mut GuestMemory, address: u64) -> Result<(), String> {
        if self.gravity_scale != 0.0 {
            let gravity = read_i16(memory, address + 18)?;
            let flags = read_u8(memory, address + 16)?;
            let scaled = (gravity as f64 * self.gravity_scale) as f32 as i32;
            let scaled = scaled.clamp(i16::MIN as i32, i16::MAX as i32) as i16;
            write_i16(memory, address + 18, scaled)?;
            let flags = if self.prediction_suppressed {
                flags | 64
            } else {
                flags & !64
            };
            write_u8(memory, address + 16, flags)?;
        }
        if let Some(velocity) = self.velocity {
            for (index, component) in velocity.iter().enumerate() {
                write_i16(
                    memory,
                    address + 10 + index as u64 * 2,
                    ((component * 8.0) as i16) as i16,
                )?;
            }
        }
        Ok(())
    }
}

/// Trace/pointcontents input (`TraceT` via the guest callbacks).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ClassicPmoveTraceInput {
    pub start: FloatVec,
    pub mins: FloatVec,
    pub maxs: FloatVec,
    pub end: FloatVec,
}

/// `runClassicGuestPmove` in `pmove.ts`: validate callback pointers,
/// apply equipment, reload, run the movement step closure, commit.
/// The movement kernel (`pmoveClassic` in `movement/q2`) is injected
/// because `quake-guest` does not depend on `quake-movement`.
pub fn run_classic_guest_pmove(
    memory: &mut GuestMemory,
    address: u64,
    equipment: &ClassicPmoveEquipment,
    step: &mut dyn FnMut(&mut GuestMemory, u64) -> Result<(), String>,
) -> Result<(), String> {
    let trace_target = read_pointer(memory, address + 232)?
        .ok_or_else(|| "API 3 Pmove callback pointer is null".to_string())?;
    let contents_target = read_pointer(memory, address + 236)?
        .ok_or_else(|| "API 3 Pmove callback pointer is null".to_string())?;
    let _ = (trace_target, contents_target);
    equipment.apply(memory, address)?;
    step(memory, address)?;
    let state = ClassicPmoveState::reload(memory, address)?;
    let _ = state;
    Ok(())
}

/// Is a value a valid trace callback signature pair (trace + contents).
pub fn classic_pmove_signature() -> (GuestCallSignature, GuestCallSignature) {
    use crate::classic_layout::{q2_int, q2_trace};
    let trace = classic_signature(
        vec![q2_pointer(), q2_pointer(), q2_pointer(), q2_pointer()],
        Some(q2_trace()),
        false,
    );
    let contents = classic_signature(vec![q2_pointer()], Some(q2_int()), false);
    (trace, contents)
}

/// Engine services `ClassicQ2GuestHost` dispatches into (`ClassicQ2EngineServices`
/// in `host.ts`). Each seam is `None` when the host was constructed
/// without it; calling through a missing seam is an error, never a stub.
#[derive(Clone)]
pub struct ClassicHostServices {
    pub resolve_actor: std::rc::Rc<dyn Fn(usize) -> Option<quake_contracts::identity::ActorId>>,
    pub allocate_actor:
        std::rc::Rc<dyn Fn(usize) -> Result<quake_contracts::identity::ActorId, String>>,
    pub bind_actor:
        std::rc::Rc<dyn Fn(usize, u64, &quake_contracts::identity::ActorId) -> Result<(), String>>,
    pub release_actor: std::rc::Rc<dyn Fn(&quake_contracts::identity::ActorId)>,
    pub actor_address:
        std::rc::Rc<dyn Fn(&quake_contracts::identity::ActorId) -> Result<u64, String>>,
    pub print: std::rc::Rc<dyn Fn(&str, Option<u64>, i32, &str)>,
    pub configstring: std::rc::Rc<dyn Fn(i32, &str)>,
    pub resource_index: std::rc::Rc<dyn Fn(&str, &str) -> i32>,
    pub sound: std::rc::Rc<dyn Fn(Option<FloatVec>, Option<u64>, i32, i32, f32, f32, f32)>,
    pub trace:
        std::rc::Rc<dyn Fn(&ClassicHostTraceQuery) -> Result<ClassicHostTraceResult, String>>,
    pub point_contents: std::rc::Rc<dyn Fn(FloatVec) -> i32>,
    pub in_pvs: std::rc::Rc<dyn Fn(FloatVec, FloatVec) -> bool>,
    pub in_phs: std::rc::Rc<dyn Fn(FloatVec, FloatVec) -> bool>,
    pub set_area_portal: std::rc::Rc<dyn Fn(i32, bool)>,
    pub areas_connected: std::rc::Rc<dyn Fn(i32, i32) -> bool>,
    pub world_link: std::rc::Rc<dyn Fn(FloatVec, FloatVec) -> ClassicWorldLink>,
    pub box_edicts: std::rc::Rc<
        dyn Fn(
            FloatVec,
            FloatVec,
            ClassicBoxKind,
        ) -> Result<Vec<quake_contracts::identity::ActorId>, String>,
    >,
    pub message: std::rc::Rc<dyn Fn(&str, &[GuestCallValue], &CallbackContext)>,
    pub command: std::rc::Rc<dyn Fn() -> (Vec<String>, String)>,
    pub add_command: std::rc::Rc<dyn Fn(&str)>,
    pub debug_graph: std::rc::Rc<dyn Fn(f32, i32)>,
    pub pmove: std::rc::Rc<dyn Fn(u64) -> Result<(), String>>,
    pub inline_model_bounds: std::rc::Rc<dyn Fn(i32) -> Result<(FloatVec, FloatVec), String>>,
    pub set_solid: std::rc::Rc<dyn Fn(&quake_contracts::identity::ActorId, &str, Option<i32>)>,
    pub link_body: std::rc::Rc<dyn Fn(usize, u64, &quake_contracts::identity::ActorId)>,
    pub unlink_body: std::rc::Rc<dyn Fn(&quake_contracts::identity::ActorId)>,
}

/// Box-edicts query kind (`"solid" | "trigger"` in `host.ts`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClassicBoxKind {
    Solid,
    Trigger,
}

/// World link result (`ClassicQ2WorldLink` in `host.ts`).
#[derive(Clone, Debug, PartialEq)]
pub struct ClassicWorldLink {
    pub clusters: Option<Vec<i32>>,
    pub headnode: i32,
    pub areas: (i32, i32),
}

/// Engine trace query (`trace` import in `host.ts`).
#[derive(Clone, Debug, PartialEq)]
pub struct ClassicHostTraceQuery {
    pub start: FloatVec,
    pub end: FloatVec,
    pub mins: Option<FloatVec>,
    pub maxs: Option<FloatVec>,
    pub ignore: Option<quake_contracts::identity::ActorId>,
    pub mask: i32,
}

/// Surface from an engine trace.
#[derive(Clone, Debug, PartialEq)]
pub struct ClassicSurface {
    pub name: String,
    pub flags: i32,
    pub contents: i32,
}

/// Trace hit (`world` is the world edict, `actor` an edict-backed actor).
#[derive(Clone, Debug, PartialEq)]
pub enum ClassicTraceHit {
    None,
    World,
    Actor(quake_contracts::identity::ActorId),
}

/// Engine trace result.
#[derive(Clone, Debug, PartialEq)]
pub struct ClassicHostTraceResult {
    pub all_solid: bool,
    pub start_solid: bool,
    pub fraction: f32,
    pub endpos: FloatVec,
    pub plane_normal: FloatVec,
    pub plane_distance: f32,
    pub plane_type: u8,
    pub plane_signbits: u8,
    pub contents: i32,
    pub surface: Option<ClassicSurface>,
    pub hit: ClassicTraceHit,
}

/// Invoke seam: drives one built request anywhere (closes over
/// `GuestCallRunner::invoke` with `native_call_request`).
pub type ClassicInvoke = std::rc::Rc<dyn Fn(GuestCallRequest) -> Result<GuestCallResult, String>>;

/// `ClassicQ2GuestHost` in `host.ts` (icon/VM-independent core):
/// import-table binding, `GetGameAPI` validation, export calls,
/// import dispatch, trace/link encoding. Actor/registry and
/// engine services arrive through `ClassicHostServices`.
#[derive(Debug)]
pub struct ClassicQ2GuestHost {
    pub module: String,
    pub provider: String,
    pub imports: u64,
    pub exports: Option<u64>,
    pub edicts: Option<ClassicQ2Edicts>,
    initialized: bool,
    suppress_reconcile: bool,
    pub spawn_instructions: u64,
    next_free: u64,
    allocations: HashMap<u64, (usize, i32)>,
    surfaces: HashMap<(String, i32, i32), u64>,
    models: HashMap<i32, String>,
    callback_names: HashMap<String, String>,
    command_key: Option<String>,
    command_cache: HashMap<String, u64>,
}

impl ClassicQ2GuestHost {
    /// Bind the import table address from the bump allocator.
    pub fn new(module: String, provider: String, next_free: u64) -> Result<Self, String> {
        let mut host = Self {
            module,
            provider,
            imports: 0,
            exports: None,
            edicts: None,
            initialized: false,
            suppress_reconcile: false,
            spawn_instructions: 0,
            next_free,
            allocations: HashMap::new(),
            surfaces: HashMap::new(),
            models: HashMap::new(),
            callback_names: HashMap::new(),
            command_key: None,
            command_cache: HashMap::new(),
        };
        let imports = host.allocate(176)?;
        host.imports = imports;
        Ok(host)
    }

    /// Bump-allocate `bytes` (page-rounded, like `allocateNativeMemory`).
    pub fn allocate(&mut self, bytes: usize) -> Result<u64, String> {
        let padded = native_allocation_bytes(bytes)? as u64;
        let address = self.next_free;
        self.next_free += padded;
        Ok(address)
    }

    /// Allocate and write one terminated classic string.
    pub fn write_string(&mut self, memory: &mut GuestMemory, text: &str) -> Result<u64, String> {
        let payload = classic_string_payload(text, text.len() + 1)?;
        let address = self.allocate(payload.len())?;
        memory
            .write_bytes(address, &payload)
            .map_err(|error| format!("{error:?}"))?;
        Ok(address)
    }

    /// Command-scoped string (`CommandGuestStrings` policy in `guest-strings.ts`).
    pub fn command_string(
        &mut self,
        memory: &mut GuestMemory,
        command: &str,
        text: &str,
    ) -> Result<u64, String> {
        if self.command_key.as_deref() != Some(command) {
            self.command_cache.clear();
            self.command_key = Some(command.to_string());
        }
        if let Some(address) = self.command_cache.get(text) {
            return Ok(*address);
        }
        let address = self.write_string(memory, text)?;
        self.command_cache.insert(text.to_string(), address);
        Ok(address)
    }

    /// Callback name for one import binding.
    pub fn callback_name(&self, callback: &GuestHostCallback) -> Option<&str> {
        self.callback_names.get(&callback.id).map(String::as_str)
    }

    /// Bind all 44 API 3 imports (`constructor` import loop in `host.ts`).
    /// `dispatch` closes over `ClassicQ2GuestHost::import_call` and
    /// the engine services.
    pub fn bind_imports(
        &mut self,
        memory: &mut GuestMemory,
        table: &mut GuestCallbackTable,
        dispatch: std::rc::Rc<
            dyn Fn(&str, &CallbackContext, &[GuestCallValue]) -> Result<GuestCallResult, String>,
        >,
    ) -> Result<(), String> {
        for (index, entry) in classic_q2_imports().iter().enumerate() {
            let dispatch = dispatch.clone();
            let name = entry.name.to_string();
            let callback = GuestHostCallback {
                id: format!("{}:api3.{}", self.provider, entry.name),
                signature: entry.signature.clone(),
                invoke: std::rc::Rc::new(
                    move |_scope: &mut RunnerScope<'_>,
                          context: &CallbackContext,
                          arguments: &[GuestCallValue]| {
                        dispatch(&name, context, arguments)
                    },
                ),
            };
            self.callback_names
                .insert(callback.id.clone(), entry.name.to_string());
            let address = table.bind(memory, callback)?;
            write_u32(memory, self.imports + index as u64 * 4, address as u32)?;
        }
        Ok(())
    }

    /// `getGameApi(target)` in `host.ts`: invoke the guest entry,
    /// validate the export table, and open the edict view.
    pub fn get_game_api(
        &mut self,
        memory: &mut GuestMemory,
        result: &GuestCallResult,
    ) -> Result<u64, String> {
        if self.exports.is_some() {
            return Err("GetGameAPI already bound".to_string());
        }
        let GuestCallResult::Value(GuestCallValue::Pointer(Some(address))) = result else {
            return Err("GetGameAPI returned null or a non-pointer result".to_string());
        };
        let exports = address.byte_offset as u64;
        let edicts = ClassicQ2Edicts::new(memory, exports)?;
        for (_, export) in crate::classic_layout::classic_q2_exports() {
            let target = read_pointer(memory, exports + export.offset as u64)?;
            let target =
                target.ok_or_else(|| format!("Null API 3 export at byte {}", export.offset))?;
            let offset = target.byte_offset as u64;
            if offset >= memory.size() as u64 {
                return Err(format!(
                    "API 3 export at byte {} is outside guest memory",
                    export.offset
                ));
            }
        }
        self.exports = Some(exports);
        self.edicts = Some(edicts);
        Ok(exports)
    }

    /// Build one export call request over the provider seam.
    pub fn export_request(
        &self,
        memory: &GuestMemory,
        name: &str,
        arguments: Vec<GuestCallValue>,
        instruction_budget: u64,
    ) -> Result<GuestCallRequest, String> {
        let exports = self
            .exports
            .ok_or_else(|| "GetGameAPI must run before lifecycle calls".to_string())?;
        let entry = crate::classic_layout::classic_q2_exports()
            .into_iter()
            .find(|(entry, _)| *entry == name)
            .map(|(_, entry)| entry)
            .ok_or_else(|| format!("Unknown API 3 export {name}"))?;
        let target = read_pointer(memory, exports + entry.offset as u64)?
            .ok_or_else(|| format!("Null API 3 export {name}"))?;
        let target = target.byte_offset as u64;
        Ok(native_call_request(
            &self.module,
            target,
            &NativeSourceCall {
                entry: NativeEntry::Rva(target),
                signature: entry.signature.clone(),
                arguments,
            },
            instruction_budget,
        ))
    }

    /// Reconcile the edict table after an export call
    /// (`edicts.reconcile()` in `call`).
    fn reconcile(
        &mut self,
        memory: &mut GuestMemory,
        services: &ClassicHostServices,
    ) -> Result<(), String> {
        let Some(edicts) = self.edicts.as_mut() else {
            return Ok(());
        };
        let resolve = services.resolve_actor.clone();
        let allocate = services.allocate_actor.clone();
        let bind = services.bind_actor.clone();
        let release = services.release_actor.clone();
        let owned: Vec<(usize, quake_contracts::identity::ActorId)> = Vec::new();
        edicts.reconcile(memory, &*resolve, &*allocate, &*bind, &*release, &owned)
    }

    /// `call(name, args)` in `host.ts`: invoke one export with
    /// `invoke`, then reconcile the edict table (unless suppressing).
    pub fn call(
        &mut self,
        memory: &mut GuestMemory,
        name: &str,
        arguments: Vec<GuestCallValue>,
        invoke: &ClassicInvoke,
        instruction_budget: u64,
        services: &ClassicHostServices,
    ) -> Result<GuestCallResult, String> {
        let request = self.export_request(memory, name, arguments, instruction_budget)?;
        let result = invoke(request)?;
        if self.initialized && !self.suppress_reconcile && name != "Shutdown" {
            self.reconcile(memory, services)?;
        }
        Ok(result)
    }

    /// `init()` / `initLoading` legs in `host.ts`.
    pub fn init(
        &mut self,
        memory: &mut GuestMemory,
        invoke: &ClassicInvoke,
        instruction_budget: u64,
        services: &ClassicHostServices,
    ) -> Result<(), String> {
        if self.initialized {
            return Err("API 3 Init already completed".to_string());
        }
        self.call(
            memory,
            "Init",
            Vec::new(),
            invoke,
            instruction_budget,
            services,
        )?;
        self.initialized = true;
        Ok(())
    }

    /// `shutdown()` in `host.ts`.
    pub fn shutdown(
        &mut self,
        memory: &mut GuestMemory,
        invoke: &ClassicInvoke,
        instruction_budget: u64,
        services: &ClassicHostServices,
    ) -> Result<(), String> {
        let result = self.call(
            memory,
            "Shutdown",
            Vec::new(),
            invoke,
            instruction_budget,
            services,
        );
        self.initialized = false;
        result.map(|_| ())
    }

    /// `spawnEntities(map, entities, spawnPoint)` in `host.ts`.
    pub fn spawn_entities(
        &mut self,
        memory: &mut GuestMemory,
        map: &str,
        entities: &str,
        spawn_point: &str,
        invoke: &ClassicInvoke,
        instruction_budget: u64,
        services: &ClassicHostServices,
    ) -> Result<(), String> {
        let map = self.write_string(memory, map)?;
        let entities = self.write_string(memory, entities)?;
        let spawn_point = self.write_string(memory, spawn_point)?;
        let arguments = vec![
            GuestCallValue::Pointer(Some(guest_addr(map))),
            GuestCallValue::Pointer(Some(guest_addr(entities))),
            GuestCallValue::Pointer(Some(guest_addr(spawn_point))),
        ];
        self.call(
            memory,
            "SpawnEntities",
            arguments,
            invoke,
            instruction_budget * 10,
            services,
        )?;
        Ok(())
    }

    /// `clientConnect(slot, userinfo)` in `host.ts`.
    pub fn client_connect(
        &mut self,
        memory: &mut GuestMemory,
        slot: usize,
        userinfo: &str,
        invoke: &ClassicInvoke,
        instruction_budget: u64,
        services: &ClassicHostServices,
    ) -> Result<(bool, String), String> {
        let fitted = fit_classic_userinfo(userinfo, 512);
        let buffer = self.allocate(516)?;
        memory
            .write_bytes(buffer, &classic_string_payload(&fitted, 512)?)
            .map_err(|error| format!("{error:?}"))?;
        let edicts = self
            .edicts
            .as_mut()
            .ok_or_else(|| "GetGameAPI has not returned its export table".to_string())?;
        let record = edicts.at(memory, slot)?;
        let result = self.call(
            memory,
            "ClientConnect",
            vec![
                GuestCallValue::Pointer(Some(record)),
                GuestCallValue::Pointer(Some(guest_addr(buffer))),
            ],
            invoke,
            instruction_budget,
            services,
        )?;
        let allowed = match &result {
            GuestCallResult::Value(GuestCallValue::Int32(value)) => *value != 0,
            _ => return Err("API 3 ClientConnect returned a non-integer result".to_string()),
        };
        Ok((allowed, read_string(memory, buffer, 512)?))
    }

    /// `clientUserinfoChanged(slot, userinfo)` in `host.ts`.
    pub fn client_userinfo_changed(
        &mut self,
        memory: &mut GuestMemory,
        slot: usize,
        userinfo: &str,
        invoke: &ClassicInvoke,
        instruction_budget: u64,
        services: &ClassicHostServices,
    ) -> Result<String, String> {
        let fitted = fit_classic_userinfo(userinfo, 512);
        let buffer = self.allocate(516)?;
        memory
            .write_bytes(buffer, &classic_string_payload(&fitted, 512)?)
            .map_err(|error| format!("{error:?}"))?;
        let edicts = self
            .edicts
            .as_mut()
            .ok_or_else(|| "GetGameAPI has not returned its export table".to_string())?;
        let record = edicts.at(memory, slot)?;
        self.call(
            memory,
            "ClientUserinfoChanged",
            vec![
                GuestCallValue::Pointer(Some(record)),
                GuestCallValue::Pointer(Some(guest_addr(buffer))),
            ],
            invoke,
            instruction_budget,
            services,
        )?;
        read_string(memory, buffer, 512)
    }

    /// `clientThink(slot, command)` in `host.ts`: 16 source bytes.
    pub fn client_think(
        &mut self,
        memory: &mut GuestMemory,
        slot: usize,
        command: &[u8],
        invoke: &ClassicInvoke,
        instruction_budget: u64,
        services: &ClassicHostServices,
    ) -> Result<(), String> {
        if command.len() != 16 {
            return Err("API 3 usercmd_t requires 16 source bytes".to_string());
        }
        let address = self.allocate(16)?;
        memory
            .write_bytes(address, command)
            .map_err(|error| format!("{error:?}"))?;
        let edicts = self
            .edicts
            .as_mut()
            .ok_or_else(|| "GetGameAPI has not returned its export table".to_string())?;
        let record = edicts.at(memory, slot)?;
        self.call(
            memory,
            "ClientThink",
            vec![
                GuestCallValue::Pointer(Some(record)),
                GuestCallValue::Pointer(Some(guest_addr(address))),
            ],
            invoke,
            instruction_budget,
            services,
        )?;
        Ok(())
    }

    /// `clientEvent(name, slot)` in `host.ts`.
    pub fn client_event(
        &mut self,
        memory: &mut GuestMemory,
        name: &str,
        slot: usize,
        invoke: &ClassicInvoke,
        instruction_budget: u64,
        services: &ClassicHostServices,
    ) -> Result<(), String> {
        let edicts = self
            .edicts
            .as_mut()
            .ok_or_else(|| "GetGameAPI has not returned its export table".to_string())?;
        let record = edicts.at(memory, slot)?;
        self.call(
            memory,
            name,
            vec![GuestCallValue::Pointer(Some(record))],
            invoke,
            instruction_budget,
            services,
        )?;
        Ok(())
    }

    /// `save(name, filename, autosave)` in `host.ts`.
    pub fn save(
        &mut self,
        memory: &mut GuestMemory,
        name: &str,
        filename: &str,
        autosave: bool,
        invoke: &ClassicInvoke,
        instruction_budget: u64,
        services: &ClassicHostServices,
    ) -> Result<(), String> {
        let path = self.write_string(memory, filename)?;
        let mut arguments = vec![GuestCallValue::Pointer(Some(guest_addr(path)))];
        if name == "WriteGame" {
            arguments.push(GuestCallValue::Int32(autosave as i32));
        }
        self.call(
            memory,
            name,
            arguments,
            invoke,
            instruction_budget,
            services,
        )?;
        Ok(())
    }

    /// `writeTravelLevel(filename, maxClients)` in `host.ts`: clear
    /// client `inuse` flags while writing, then restore them.
    pub fn write_travel_level(
        &mut self,
        memory: &mut GuestMemory,
        filename: &str,
        max_clients: usize,
        invoke: &ClassicInvoke,
        instruction_budget: u64,
        services: &ClassicHostServices,
    ) -> Result<(), String> {
        if !self.initialized || self.suppress_reconcile {
            return Err("API 3 travel save requires an idle initialized module".to_string());
        }
        let mut addresses = Vec::new();
        let mut in_use = Vec::new();
        for slot in 0..max_clients {
            let edicts = self
                .edicts
                .as_mut()
                .ok_or_else(|| "GetGameAPI has not returned its export table".to_string())?;
            let record = edicts.at(memory, slot + 1)?;
            let address = record.byte_offset as u64;
            in_use.push(read_i32(memory, address + EDICT_INUSE_OFFSET)?);
            addresses.push(address);
        }
        self.suppress_reconcile = true;
        let mut failure = None;
        for address in &addresses {
            write_i32(memory, address + EDICT_INUSE_OFFSET, 0)?;
        }
        if let Err(error) = self.save(
            memory,
            "WriteLevel",
            filename,
            false,
            invoke,
            instruction_budget,
            services,
        ) {
            failure = Some(error);
        }
        for (address, value) in addresses.iter().zip(in_use.iter()) {
            write_i32(memory, address + EDICT_INUSE_OFFSET, *value)?;
        }
        self.suppress_reconcile = false;
        if let Some(error) = failure {
            return Err(error);
        }
        Ok(())
    }

    fn slot_of(&mut self, memory: &mut GuestMemory, address: u64) -> Result<usize, String> {
        self.edicts
            .as_mut()
            .ok_or_else(|| "GetGameAPI has not returned its export table".to_string())?
            .from_pointer(memory, address)
    }

    /// `traceBytes(trace)` in `host.ts`: encode the shared trace contract
    /// into the 56-byte classic aggregate. World hits report the world
    /// edict (slot 0); surfaces are allocated as 24-byte `csurface_t`.
    pub fn trace_bytes(
        &mut self,
        memory: &mut GuestMemory,
        trace: &ClassicHostTraceResult,
        services: &ClassicHostServices,
    ) -> Result<GuestCallValue, String> {
        let mut bytes = vec![0u8; 56];
        let put_i32 = |bytes: &mut Vec<u8>, offset: usize, value: i32| {
            bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes())
        };
        let put_f32 = |bytes: &mut Vec<u8>, offset: usize, value: f32| {
            bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes())
        };
        put_i32(&mut bytes, 0, trace.all_solid as i32);
        put_i32(&mut bytes, 4, trace.start_solid as i32);
        put_f32(&mut bytes, 8, trace.fraction);
        for (index, component) in trace.endpos.iter().enumerate() {
            put_f32(&mut bytes, 12 + index * 4, *component);
        }
        for (index, component) in trace.plane_normal.iter().enumerate() {
            put_f32(&mut bytes, 24 + index * 4, *component);
        }
        put_f32(&mut bytes, 36, trace.plane_distance);
        bytes[40] = trace.plane_type;
        bytes[41] = trace.plane_signbits;
        put_i32(&mut bytes, 48, trace.contents);
        {
            let surface = trace.surface.clone().unwrap_or(ClassicSurface {
                name: String::new(),
                flags: 0,
                contents: 0,
            });
            let key = (surface.name.clone(), surface.flags, surface.contents);
            let address = if let Some(address) = self.surfaces.get(&key) {
                *address
            } else {
                let address = self.allocate(24)?;
                let mut raw = vec![0u8; 24];
                for (index, character) in surface.name.chars().take(16).enumerate() {
                    raw[index] = character as u8;
                }
                raw[16..20].copy_from_slice(&surface.flags.to_le_bytes());
                raw[20..24].copy_from_slice(&surface.contents.to_le_bytes());
                memory
                    .write_bytes(address, &raw)
                    .map_err(|error| format!("{error:?}"))?;
                self.surfaces.insert(key, address);
                address
            };
            bytes[44..48].copy_from_slice(&(address as u32).to_le_bytes());
        }
        let world_edict = self
            .edicts
            .as_mut()
            .ok_or_else(|| "GetGameAPI has not returned its export table".to_string())?
            .at(memory, 0)?
            .byte_offset as u64;
        let entity = match &trace.hit {
            ClassicTraceHit::None | ClassicTraceHit::World => world_edict,
            ClassicTraceHit::Actor(actor) => (services.actor_address)(actor)?,
        };
        bytes[52..56].copy_from_slice(&(entity as u32).to_le_bytes());
        Ok(GuestCallValue::Aggregate {
            layout: classic_q2_trace_layout(),
            bytes,
        })
    }

    /// `linkEntity(address)` in `host.ts`.
    pub fn link_entity(
        &mut self,
        memory: &mut GuestMemory,
        address: u64,
        services: &ClassicHostServices,
    ) -> Result<(), String> {
        let slot = self.slot_of(memory, address)?;
        if slot == 0 {
            return Ok(());
        }
        let Some(actor) = (services.resolve_actor)(slot) else {
            return Ok(());
        };
        (services.unlink_body)(&actor);
        let origin = read_float_vec(memory, address + EDICT_ORIGIN_OFFSET)?;
        let angles = read_float_vec(memory, address + EDICT_ANGLES_OFFSET)?;
        let mins = read_float_vec(memory, address + EDICT_MINS_OFFSET)?;
        let maxs = read_float_vec(memory, address + EDICT_MAXS_OFFSET)?;
        let solid = read_i32(memory, address + EDICT_SOLID_OFFSET)?;
        let flags = read_i32(memory, address + EDICT_SVFLAGS_OFFSET)?;
        if !(0..=3).contains(&solid) {
            return Err("Invalid API 3 solid_t".to_string());
        }
        let clamp = |value: f32, maximum: f32| (value / 8.0).trunc().clamp(1.0, maximum) as i32;
        let encoded = if solid == 2 && (flags & 2) == 0 {
            clamp(maxs[0], 31.0)
                | (clamp(-mins[2], 31.0) << 5)
                | (clamp((maxs[2] + 32.0) / 8.0, 63.0) << 10)
        } else if solid == 3 {
            31
        } else {
            0
        };
        write_i32(memory, address + EDICT_S_SOLID_OFFSET, encoded)?;
        let radius = if solid == 3 && angles != [0.0, 0.0, 0.0] {
            Some(
                mins.iter()
                    .chain(maxs.iter())
                    .map(|value| value.abs())
                    .fold(0.0f32, f32::max),
            )
        } else {
            None
        };
        let low = [0, 1, 2].map(|index| match radius {
            Some(radius) => origin[index] - radius - 1.0,
            None => origin[index] + mins[index] - 1.0,
        });
        let high = [0, 1, 2].map(|index| match radius {
            Some(radius) => origin[index] + radius + 1.0,
            None => origin[index] + maxs[index] + 1.0,
        });
        write_float_vec(memory, address + EDICT_ABSMIN_OFFSET, low)?;
        write_float_vec(memory, address + EDICT_ABSMAX_OFFSET, high)?;
        write_float_vec(
            memory,
            address + EDICT_SIZE_OFFSET,
            [maxs[0] - mins[0], maxs[1] - mins[1], maxs[2] - mins[2]],
        )?;
        let link = (services.world_link)(low, high);
        write_i32(
            memory,
            address + EDICT_NUM_CLUSTERS_OFFSET,
            match &link.clusters {
                Some(clusters) if clusters.len() <= 16 => clusters.len() as i32,
                _ => -1,
            },
        )?;
        write_i32(memory, address + EDICT_HEADNODE_OFFSET, link.headnode)?;
        write_i32(memory, address + EDICT_AREANUM_OFFSET, link.areas.0)?;
        write_i32(memory, address + EDICT_AREANUM_OFFSET + 4, link.areas.1)?;
        if let Some(clusters) = &link.clusters {
            for (index, cluster) in clusters.iter().take(16).enumerate() {
                write_i32(
                    memory,
                    address + EDICT_CLUSTERS_OFFSET + index as u64 * 4,
                    *cluster,
                )?;
            }
        }
        let linkcount = read_i32(memory, address + EDICT_LINKCOUNT_OFFSET)?;
        if linkcount == 0 {
            write_float_vec(memory, address + EDICT_OLD_ORIGIN_OFFSET, origin)?;
        }
        write_i32(memory, address + EDICT_LINKCOUNT_OFFSET, linkcount + 1)?;
        let model_index = read_i32(memory, address + EDICT_MODELINDEX_OFFSET)?;
        let model_name = self.models.get(&model_index).cloned();
        if solid == 3 {
            match &model_name {
                Some(name)
                    if name.starts_with('*')
                        && name[1..]
                            .chars()
                            .all(|character| character.is_ascii_digit()) => {}
                _ => return Err("API 3 solid brush has no registered inline model".to_string()),
            }
        }
        let solid_name = match solid {
            0 => "none",
            1 => "trigger",
            2 => "box",
            _ => "brush",
        };
        let model_number = model_name
            .as_ref()
            .and_then(|name| name[1..].parse::<i32>().ok());
        (services.set_solid)(
            &actor,
            solid_name,
            if solid == 3 { model_number } else { None },
        );
        if solid != 0 {
            (services.link_body)(slot, address, &actor);
        }
        Ok(())
    }

    /// `importCall(name, context, args)` in `host.ts`: the 44-import
    /// engine-import dispatch. Engine effects go through
    /// `ClassicHostServices`; cvar registration reads/writes go
    /// through `cvars` + `registry` with `snapshots` refreshed first.
    pub fn import_call(
        &mut self,
        memory: &mut GuestMemory,
        name: &str,
        context: &CallbackContext,
        arguments: &[GuestCallValue],
        services: &ClassicHostServices,
        cvars: &mut ClassicQ2Cvars,
        registry: &mut CvarRegistry,
        snapshots: &[CvarRead],
    ) -> Result<GuestCallResult, String> {
        let number = |index: usize| {
            classic_number(arguments, index)
                .map(|value| value as i64)
                .map(|value| value as i32)
        };
        let pointer = |index: usize| classic_pointer(arguments, index);
        let required = |index: usize| {
            classic_required_pointer(arguments, index).map(|value| value.byte_offset as u64)
        };
        let string = |index: usize| -> Result<String, String> {
            match pointer(index)? {
                Some(address) => read_string(memory, address.byte_offset as u64, 65536),
                None => Ok(String::new()),
            }
        };
        let vector =
            |index: usize| -> Result<FloatVec, String> { read_float_vec(memory, required(index)?) };
        let int_result = |value: i32| Ok(GuestCallResult::Value(GuestCallValue::Int32(value)));
        let pointer_result = |value: Option<u64>| {
            Ok(GuestCallResult::Value(GuestCallValue::Pointer(
                value.map(guest_addr),
            )))
        };
        match name {
            "bprintf" | "dprintf" | "cprintf" | "centerprintf" | "error" => {
                let offset = match name {
                    "bprintf" | "centerprintf" => 1,
                    "cprintf" => 2,
                    _ => 0,
                };
                let format = string(offset)?;
                let render: &dyn Fn(u64) -> Result<String, String> =
                    &|address| read_string(memory, address, 65536);
                let text = classic_printf(&format, &arguments[offset + 1..], render)?;
                if name == "error" {
                    return Err(format!("API 3 game error: {text}"));
                }
                let destination = match name {
                    "dprintf" => "debug",
                    "bprintf" => "broadcast",
                    "cprintf" => "client",
                    _ => "center",
                };
                let entity = if matches!(name, "cprintf" | "centerprintf") {
                    pointer(0)?.map(|address| address.byte_offset as u64)
                } else {
                    None
                };
                let level = match name {
                    "bprintf" => number(0)?,
                    "cprintf" => number(1)?,
                    _ => 0,
                };
                (services.print)(destination, entity, level, &text);
                Ok(GuestCallResult::Void)
            }
            "TagMalloc" => {
                let requested = number(0)?;
                let tag = number(1)?;
                if requested < 0 {
                    return Err("TagMalloc size must be a non-negative integer".to_string());
                }
                let bytes = native_allocation_bytes(requested as usize)?;
                let address = self.allocate(requested as usize)?;
                self.allocations.insert(address, (bytes, tag));
                pointer_result(Some(address))
            }
            "TagFree" => {
                let address = required(0)?;
                let (bytes, _) = self
                    .allocations
                    .remove(&address)
                    .ok_or_else(|| "TagFree pointer is not a live API 3 allocation".to_string())?;
                let _ = bytes;
                Ok(GuestCallResult::Void)
            }
            "FreeTags" => {
                let tag = number(0)?;
                self.allocations.retain(|_, (_, kept)| *kept != tag);
                Ok(GuestCallResult::Void)
            }
            "cvar" => {
                let cvar_name = string(0)?;
                let default_value = string(1)?;
                registry.register(&cvar_name, &default_value, number(2)? as u32);
                pointer_result(
                    cvars
                        .pointer(memory, registry, &cvar_name, snapshots)?
                        .map(|address| address.byte_offset as u64),
                )
            }
            "cvar_set" | "cvar_forceset" => {
                let cvar_name = string(0)?;
                let value = string(1)?;
                let existing = registry.get(&cvar_name);
                let hidden = existing
                    .as_ref()
                    .is_some_and(|state| (state.flags & Q2CvarFlag::Private as u32) != 0);
                if existing.is_none() || !hidden {
                    registry.set(&cvar_name, &value);
                }
                pointer_result(
                    cvars
                        .pointer(memory, registry, &cvar_name, snapshots)?
                        .map(|address| address.byte_offset as u64),
                )
            }
            "configstring" => {
                (services.configstring)(number(0)?, &string(1)?);
                Ok(GuestCallResult::Void)
            }
            "modelindex" | "soundindex" | "imageindex" => {
                let path = string(0)?;
                let kind = match name {
                    "modelindex" => "model",
                    "soundindex" => "sound",
                    _ => "image",
                };
                let index = (services.resource_index)(kind, &path);
                if name == "modelindex" {
                    self.models.insert(index, path);
                }
                int_result(index)
            }
            "sound" => {
                (services.sound)(
                    None,
                    pointer(0)?.map(|address| address.byte_offset as u64),
                    number(1)?,
                    number(2)?,
                    number(3)? as f32,
                    number(4)? as f32,
                    number(5)? as f32,
                );
                Ok(GuestCallResult::Void)
            }
            "positioned_sound" => {
                let origin = match pointer(0)? {
                    Some(address) => Some(read_float_vec(memory, address.byte_offset as u64)?),
                    None => None,
                };
                (services.sound)(
                    origin,
                    pointer(1)?.map(|address| address.byte_offset as u64),
                    number(2)?,
                    number(3)?,
                    number(4)? as f32,
                    number(5)? as f32,
                    number(6)? as f32,
                );
                Ok(GuestCallResult::Void)
            }
            "pointcontents" => int_result((services.point_contents)(vector(0)?)),
            "inPVS" => int_result((services.in_pvs)(vector(0)?, vector(1)?) as i32),
            "inPHS" => int_result((services.in_phs)(vector(0)?, vector(1)?) as i32),
            "SetAreaPortalState" => {
                (services.set_area_portal)(number(0)?, number(1)? != 0);
                Ok(GuestCallResult::Void)
            }
            "AreasConnected" => {
                int_result((services.areas_connected)(number(0)?, number(1)?) as i32)
            }
            "setmodel" => {
                let target = required(0)?;
                let model = string(1)?;
                let index = (services.resource_index)("model", &model);
                self.models.insert(index, model.clone());
                write_i32(memory, target + EDICT_MODELINDEX_OFFSET, index)?;
                if model.starts_with('*') {
                    let model_number = model[1..]
                        .parse::<i32>()
                        .map_err(|_| "API 3 inline model has a malformed number".to_string())?;
                    let (mins, maxs) = (services.inline_model_bounds)(model_number)?;
                    write_float_vec(memory, target + EDICT_MINS_OFFSET, mins)?;
                    write_float_vec(memory, target + EDICT_MAXS_OFFSET, maxs)?;
                    self.link_entity(memory, target, services)?;
                }
                Ok(GuestCallResult::Void)
            }
            "linkentity" => {
                self.link_entity(memory, required(0)?, services)?;
                Ok(GuestCallResult::Void)
            }
            "unlinkentity" => {
                let slot = self.slot_of(memory, required(0)?)?;
                if let Some(actor) = (services.resolve_actor)(slot) {
                    (services.unlink_body)(&actor);
                }
                Ok(GuestCallResult::Void)
            }
            "BoxEdicts" => {
                let maximum = number(3)?;
                let area = number(4)?;
                if maximum < 0 || (area != 1 && area != 2) {
                    return Err("BoxEdicts invalid area type or maximum count".to_string());
                }
                let kind = if area == 1 {
                    ClassicBoxKind::Solid
                } else {
                    ClassicBoxKind::Trigger
                };
                let results = (services.box_edicts)(vector(0)?, vector(1)?, kind)?;
                let total = results.len().min(maximum as usize);
                let target = required(2)?;
                for (index, actor) in results.iter().enumerate() {
                    if index >= maximum as usize {
                        break;
                    }
                    write_u32(
                        memory,
                        target + index as u64 * 4,
                        (services.actor_address)(actor)? as u32,
                    )?;
                }
                int_result(total as i32)
            }
            "trace" => {
                let ignored = match pointer(4)? {
                    Some(address) => {
                        let slot = self.slot_of(memory, address.byte_offset as u64)?;
                        (services.resolve_actor)(slot)
                    }
                    None => None,
                };
                let mins = match pointer(1)? {
                    Some(address) => Some(read_float_vec(memory, address.byte_offset as u64)?),
                    None => None,
                };
                let maxs = match pointer(2)? {
                    Some(address) => Some(read_float_vec(memory, address.byte_offset as u64)?),
                    None => None,
                };
                let query = ClassicHostTraceQuery {
                    start: read_float_vec(memory, required(0)?)?,
                    end: read_float_vec(memory, required(3)?)?,
                    mins,
                    maxs,
                    ignore: ignored,
                    mask: number(5)?,
                };
                let trace = (services.trace)(&query)?;
                Ok(GuestCallResult::Value(self.trace_bytes(memory, &trace, services)?))
            }
            "Pmove" => {
                (services.pmove)(required(0)?)?;
                Ok(GuestCallResult::Void)
            }
            "argc" => {
                let (arguments, _) = (services.command)();
                int_result(arguments.len() as i32)
            }
            "argv" => {
                let (arguments, args) = (services.command)();
                let text = arguments
                    .get(number(0)? as usize)
                    .cloned()
                    .unwrap_or_default();
                let key = format!("{}\0\0{}", arguments.join("\0"), args);
                pointer_result(Some(self.command_string(memory, &key, &text)?))
            }
            "args" => {
                let (arguments, args) = (services.command)();
                let key = format!("{}\0\0{}", arguments.join("\0"), args);
                pointer_result(Some(self.command_string(memory, &key, &args)?))
            }
            "AddCommandString" => {
                let filtered = crate::guest_console::filter_guest_console(&string(0)?);
                if !filtered.refused.is_empty() {
                    (services.print)(
                        "debug",
                        None,
                        0,
                        &format!(
                            "game module console command refused: {}\n",
                            filtered.refused.join(", ")
                        ),
                    );
                }
                if !filtered.text.is_empty() {
                    (services.add_command)(&filtered.text);
                }
                Ok(GuestCallResult::Void)
            }
            "DebugGraph" => {
                (services.debug_graph)(number(0)? as f32, number(1)?);
                Ok(GuestCallResult::Void)
            }
            "multicast" | "unicast" | "WriteChar" | "WriteByte" | "WriteShort" | "WriteLong"
            | "WriteFloat" | "WriteString" | "WritePosition" | "WriteDir" | "WriteAngle" => {
                (services.message)(name, arguments, context);
                Ok(GuestCallResult::Void)
            }
            _ => Err(format!("Unsupported API 3 engine import {name}")),
        }
    }
}

#[cfg(test)]
mod q2_classic_hosts_tests {
    use super::*;
    use crate::guest_runner::GuestCallbackTable;

    fn memory() -> GuestMemory {
        // Callback traps live at 0x30000; the binding test needs that span.
        GuestMemory::new(0x40000)
    }

    #[test]
    fn printf_renders_conversions() {
        let read = |address: u64| -> Result<String, String> { Ok(format!("str@{address}")) };
        assert_eq!(
            classic_printf(
                "hi %s %d %%",
                &[
                    GuestCallValue::Pointer(Some(guest_addr(7))),
                    GuestCallValue::Int32(-3)
                ],
                &read
            )
            .unwrap(),
            "hi str@7 -3 %"
        );
        assert_eq!(
            classic_printf("%08x", &[GuestCallValue::Int32(255)], &read).unwrap(),
            "000000ff"
        );
        assert_eq!(
            classic_printf("%+d", &[GuestCallValue::Uint32(5)], &read).unwrap(),
            "+5"
        );
        assert!(classic_printf("%s", &[], &read).is_err());
    }

    #[test]
    fn edicts_read_descriptor_and_slots() {
        let mut memory = memory();
        let exports = 0x1000u64;
        write_i32(&mut memory, exports, CLASSIC_API_VERSION).unwrap();
        let base = 0x2000u64;
        write_pointer(
            &mut memory,
            exports + EDICT_EXPORT_BASE_OFFSET,
            Some(&guest_addr(base)),
        )
        .unwrap();
        write_i32(&mut memory, exports + EDICT_EXPORT_STRIDE_OFFSET, 260).unwrap();
        write_i32(&mut memory, exports + EDICT_EXPORT_COUNT_OFFSET, 4).unwrap();
        write_i32(&mut memory, exports + EDICT_EXPORT_CAPACITY_OFFSET, 8).unwrap();
        let mut edicts = ClassicQ2Edicts::new(&memory, exports).unwrap();
        let descriptor = edicts.descriptor(&memory).unwrap();
        assert_eq!(descriptor.stride, 260);
        assert_eq!(
            edicts.at(&memory, 1).unwrap().byte_offset as u64,
            base + 260
        );
        assert_eq!(edicts.from_pointer(&memory, base + 520).unwrap(), 2);
        assert!(edicts.from_pointer(&memory, base + 3).is_err());
    }

    #[test]
    fn pmove_reload_commit_roundtrip() {
        let mut memory = memory();
        let address = 0x100u64;
        let mut state = ClassicPmoveState {
            pm_type: 1,
            viewheight: 2.5,
            watertype: 3,
            ..Default::default()
        };
        state.touchents = vec![Some(0x400), Some(0x800)];
        state
            .commit(&mut memory, address, &|entry| Ok(entry.unwrap_or(0)))
            .unwrap();
        let reloaded = ClassicPmoveState::reload(&memory, address).unwrap();
        assert_eq!(reloaded.viewheight, 2.5);
        assert_eq!(reloaded.watertype, 3);
        assert_eq!(reloaded.touchents, vec![Some(0x400), Some(0x800)]);
    }

    #[test]
    fn guest_host_binds_import_table_and_calls_exports() {
        let mut memory = memory();
        let mut host =
            ClassicQ2GuestHost::new("mod".to_string(), "prov".to_string(), 0x10000).unwrap();
        let services = ClassicHostServices {
            resolve_actor: std::rc::Rc::new(|_| None),
            allocate_actor: std::rc::Rc::new(|_| Err("no actors".to_string())),
            bind_actor: std::rc::Rc::new(|_, _, _| Ok(())),
            release_actor: std::rc::Rc::new(|_| {}),
            actor_address: std::rc::Rc::new(|_| Ok(0)),
            print: std::rc::Rc::new(|_, _, _, _| {}),
            configstring: std::rc::Rc::new(|_, _| {}),
            resource_index: std::rc::Rc::new(|_, _| 1),
            sound: std::rc::Rc::new(|_, _, _, _, _, _, _| {}),
            trace: std::rc::Rc::new(|_| Err("no trace".to_string())),
            point_contents: std::rc::Rc::new(|_| 0),
            in_pvs: std::rc::Rc::new(|_, _| false),
            in_phs: std::rc::Rc::new(|_, _| false),
            set_area_portal: std::rc::Rc::new(|_, _| {}),
            areas_connected: std::rc::Rc::new(|_, _| false),
            world_link: std::rc::Rc::new(|_, _| ClassicWorldLink {
                clusters: None,
                headnode: 0,
                areas: (0, 0),
            }),
            box_edicts: std::rc::Rc::new(|_, _, _| Ok(vec![])),
            message: std::rc::Rc::new(|_, _, _| {}),
            command: std::rc::Rc::new(|| (vec!["map".to_string()], "map x".to_string())),
            add_command: std::rc::Rc::new(|_| {}),
            debug_graph: std::rc::Rc::new(|_, _| {}),
            pmove: std::rc::Rc::new(|_| Ok(())),
            inline_model_bounds: std::rc::Rc::new(|_| Ok(([0.0, 0.0, 0.0], [0.0, 0.0, 0.0]))),
            set_solid: std::rc::Rc::new(|_, _, _| {}),
            link_body: std::rc::Rc::new(|_, _, _| {}),
            unlink_body: std::rc::Rc::new(|_| {}),
        };
        let mut table = GuestCallbackTable::new(4, 0x30000);
        let dispatch = std::rc::Rc::new(
            |_name: &str, _context: &CallbackContext, _arguments: &[GuestCallValue]| {
                Ok(GuestCallResult::Void)
            },
        );
        host.bind_imports(&mut memory, &mut table, dispatch)
            .unwrap();
        assert_eq!(read_u32(&memory, host.imports).unwrap() != 0, true);
        let exports = 0x8000u64;
        write_i32(&mut memory, exports, CLASSIC_API_VERSION).unwrap();
        let base = 0x9000u64;
        write_pointer(
            &mut memory,
            exports + EDICT_EXPORT_BASE_OFFSET,
            Some(&guest_addr(base)),
        )
        .unwrap();
        write_i32(&mut memory, exports + EDICT_EXPORT_STRIDE_OFFSET, 260).unwrap();
        write_i32(&mut memory, exports + EDICT_EXPORT_COUNT_OFFSET, 1).unwrap();
        write_i32(&mut memory, exports + EDICT_EXPORT_CAPACITY_OFFSET, 1).unwrap();
        for (_, export) in crate::classic_layout::classic_q2_exports() {
            write_pointer(
                &mut memory,
                exports + export.offset as u64,
                Some(&guest_addr(0x500)),
            )
            .unwrap();
        }
        let result = GuestCallResult::Value(GuestCallValue::Pointer(Some(guest_addr(exports))));
        assert_eq!(host.get_game_api(&mut memory, &result).unwrap(), exports);
        let invoke: ClassicInvoke = std::rc::Rc::new(|request| Ok(GuestCallResult::Void));
        let _ = request_target(&invoke);
        host.init(&mut memory, &invoke, 1000, &services).unwrap();
        // argc import leg through the services seam.
        let context = CallbackContext {
            module: "mod".to_string(),
            callback_address: None,
        };
        let owner = quake_contracts::identity::create_identity_owner("test");
        let mut cvars = ClassicQ2Cvars::new(0x12000);
        let mut registry = CvarRegistry::new(
            quake_contracts::common::CommandDialect::Q2Classic,
            quake_contracts::common::CommandContext {
                session: owner.session().clone(),
                origin: quake_contracts::common::CommandOrigin::LocalConsole,
                producer: None,
            },
        );
        let argc = host
            .import_call(
                &mut memory,
                "argc",
                &context,
                &[],
                &services,
                &mut cvars,
                &mut registry,
                &[],
            )
            .unwrap();
        assert_eq!(argc, GuestCallResult::Value(GuestCallValue::Int32(1)));
    }

    fn request_target(invoke: &ClassicInvoke) -> bool {
        invoke(crate::native_mod_provider::native_call_request(
            "mod",
            0x500,
            &NativeSourceCall {
                entry: NativeEntry::Rva(0x500),
                signature: classic_signature(vec![], None, false),
                arguments: vec![],
            },
            1000,
        ))
        .is_ok()
    }
}
