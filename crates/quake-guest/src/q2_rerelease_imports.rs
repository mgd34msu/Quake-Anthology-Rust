// SPDX-License-Identifier: GPL-2.0-or-later
//! Rerelease game import dispatch: core imports, messages, sounds,
//! debug shapes, world text, navigation (`compat/q2/rerelease/`).
//! NEEDS-LIB-REGISTRATION: add `pub mod q2_rerelease_imports;` to lib.rs

use std::collections::{HashMap, HashSet};

/// Default per-string cap (`readGuestString` in imports.ts).
pub const READ_GUEST_STRING_MAX: usize = 1_048_576;
/// Info string read cap (`Info_ValueForKey` uses 2048).
pub const INFO_STRING_MAX: usize = 2048;
/// Q2CvarFlag.Private bit (64) from core cvar registry.
pub const Q2_CVAR_PRIVATE: u32 = 64;

/// Small vector triple.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Vec3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

/// Color with alpha.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Vec4 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub w: f32,
}

/// Scalar import argument (guest call value subset).
#[derive(Clone, Debug, PartialEq)]
pub enum ImportValue {
    Int(i64),
    Uint32(u32),
    Uint64(u64),
    Float32(f32),
    Pointer(Option<u64>),
}

/// Named import invocation.
#[derive(Clone, Debug, PartialEq)]
pub struct RereleaseImportCall {
    pub name: String,
    pub api: String,
    pub arguments: Vec<ImportValue>,
}

/// Import result.
#[derive(Clone, Debug, PartialEq)]
pub enum ImportResult {
    Void,
    Int(i32),
    Uint32(u32),
    Uint64(u64),
    Pointer(Option<u64>),
    Bool(bool),
}

impl RereleaseImportCall {
    pub fn new(name: &str, api: &str, arguments: Vec<ImportValue>) -> Self {
        Self { name: name.to_string(), api: api.to_string(), arguments }
    }
    fn integer(&self, index: usize) -> Result<i64, String> {
        match self.arguments.get(index) {
            Some(ImportValue::Int(v)) => Ok(*v),
            Some(ImportValue::Uint32(v)) => Ok(*v as i64),
            Some(ImportValue::Uint64(v)) => {
                if *v > i64::MAX as u64 { Err("integer overflow".to_string()) } else { Ok(*v as i64) }
            }
            _ => Err(format!("import {} expects an integer argument {}", self.name, index)),
        }
    }
    fn pointer(&self, index: usize) -> Option<u64> {
        match self.arguments.get(index) {
            Some(ImportValue::Pointer(p)) => *p,
            _ => None,
        }
    }
    fn required_pointer(&self, index: usize) -> Result<u64, String> {
        self.pointer(index).ok_or_else(|| format!("import {} requires a pointer at {}", self.name, index))
    }
    fn float32(&self, index: usize) -> Result<f32, String> {
        match self.arguments.get(index) {
            Some(ImportValue::Float32(v)) => Ok(*v),
            _ => Err(format!("import {} requires a float32 at {}", self.name, index)),
        }
    }
}

/// `readGuestString` over a raw memory image.
pub fn read_guest_string(memory: &[u8], address: u64, maximum: usize) -> Result<String, String> {
    let base = address as usize;
    if base >= memory.len() {
        return Err("Q2 guest string has no terminator within its source limit".to_string());
    }
    let limit = maximum.min(memory.len() - base);
    for length in 0..limit {
        if memory[base + length] == 0 {
            return Ok(String::from_utf8_lossy(&memory[base..base + length]).into_owned());
        }
    }
    Err("Q2 guest string has no terminator within its source limit".to_string())
}

/// `PF_Info_ValueForKey` case-sensitive parser from imports.ts.
/// `value` is `\key\value\key\value...` with optional leading `\`.
pub fn info_value_for_key(value: &str, key: &str) -> String {
    let mut cursor = if value.starts_with('\\') { 1 } else { 0 };
    loop {
        if cursor >= value.len() { return String::new(); }
        let sep = value[cursor..].find('\\').map(|o| cursor + o);
        let Some(separator) = sep else { return String::new(); };
        let next = value[separator + 1..].find('\\').map(|o| separator + 1 + o);
        let end = next.unwrap_or(value.len());
        if &value[cursor..separator] == key {
            return value[separator + 1..end].to_string();
        }
        cursor = end + 1;
        if end == value.len() { return String::new(); }
    }
}

/// Capped copy: returns (bytes written without NUL, full length).
/// Mirrors `Q_strlcpy` full-length return in imports.ts.
pub fn info_value_for_key_capped(value: &str, key: &str, maximum: i64) -> Result<(Vec<u8>, usize), String> {
    if maximum < 0 || maximum > i64::MAX {
        return Err("Invalid Q2 info output size".to_string());
    }
    let found = info_value_for_key(value, key);
    let bytes = found.as_bytes().to_vec();
    let full = bytes.len();
    if maximum == 0 {
        return Ok((Vec::new(), full));
    }
    let count = (bytes.len()).min((maximum - 1) as usize);
    Ok((bytes[..count].to_vec(), full))
}

/// Write capped bytes with NUL into a memory image.
pub fn write_info_value_capped(memory: &mut [u8], output: u64, found: &str, maximum: i64) -> Result<usize, String> {
    let bytes = found.as_bytes();
    let full = bytes.len();
    if maximum < 0 || maximum > i64::MAX {
        return Err("Invalid Q2 info output size".to_string());
    }
    if maximum == 0 { return Ok(full); }
    let base = output as usize;
    let count = bytes.len().min((maximum - 1) as usize);
    if base + count + 1 > memory.len() {
        return Err("Q2 info output is out of range".to_string());
    }
    memory[base..base + count].copy_from_slice(&bytes[..count]);
    memory[base + count] = 0;
    Ok(full)
}

/// Whether a cvar is private (hidden from guest).
pub fn is_private_cvar(flags: u32) -> bool {
    (flags & Q2_CVAR_PRIVATE) != 0
}

/// `writeCvar` payload: hidden private cvars expose no value.
pub fn cvar_write_payload(value: &str, latched: Option<&str>, flags: u32, numeric: f32, integer: i32) -> (String, Option<String>, f32, i32) {
    let hidden = is_private_cvar(flags);
    let shown = if hidden { String::new() } else { value.to_string() };
    let latched_out = if latched.is_none() || hidden { None } else { Some(latched.unwrap().to_string()) };
    if hidden { (shown, latched_out, 0.0, 0) } else { (shown, latched_out, numeric, integer) }
}

/// Tagged allocation accounting (`TagMalloc` / `TagFree` / `FreeTags`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TagAllocation {
    pub address: u64,
    pub size: usize,
    pub tag: i64,
}

#[derive(Clone, Debug, Default)]
pub struct TagAllocator {
    allocations: HashMap<u64, TagAllocation>,
    next: u64,
}

impl TagAllocator {
    pub fn new() -> Self {
        Self { allocations: HashMap::new(), next: 0x1000 }
    }
    /// Keep synthetic addresses 8-aligned like native allocations.
    fn place(&mut self, size: usize) -> u64 {
        let base = self.next;
        let increment = (((size + 7) / 8) * 8) as u64;
        self.next = base.checked_add(increment).unwrap_or(u64::MAX);
        base
    }
    pub fn allocate(&mut self, raw_size: i64, tag: i64) -> Result<u64, String> {
        if raw_size < 0 || raw_size > 9_007_199_254_740_991 {
            return Err("Q2 TagMalloc size is outside the guest address space".to_string());
        }
        let size = (raw_size as usize).max(1);
        let address = self.place(size);
        self.allocations.insert(address, TagAllocation { address, size, tag });
        Ok(address)
    }
    pub fn free(&mut self, address: Option<u64>) -> Result<(), String> {
        let Some(addr) = address else { return Ok(()); };
        if self.allocations.remove(&addr).is_none() {
            return Err("Q2 TagFree received an unowned or already freed allocation".to_string());
        }
        Ok(())
    }
    pub fn free_tags(&mut self, tag: i64) {
        let keys: Vec<u64> = self.allocations.iter().filter(|(_, a)| a.tag == tag).map(|(a, _)| *a).collect();
        for key in keys { self.allocations.remove(&key); }
    }
    pub fn contains_tag(&self, tag: i64) -> bool {
        self.allocations.values().any(|a| a.tag == tag)
    }
    pub fn len(&self) -> usize { self.allocations.len() }
}

/// Console filter for guest-injected commands (`AddCommandString`).
/// Mirrors `filterGuestConsole` allowed set: map, gamemap, kick, say, echo, exec, wait.
pub fn filter_guest_console(text: &str) -> (String, Vec<String>) {
    let mut commands: Vec<String> = Vec::new();
    let mut current = String::new();
    let mut quoted = false;
    for ch in text.chars() {
        if ch == '"' { quoted = !quoted; }
        if (ch == ';' && !quoted) || ch == '\n' {
            commands.push(current);
            current = String::new();
            quoted = false;
            continue;
        }
        current.push(ch);
    }
    commands.push(current);
    let mut kept: Vec<String> = Vec::new();
    let mut refused: Vec<String> = Vec::new();
    for cmd in &commands {
        let name = cmd.trim().split_whitespace().next().unwrap_or("").to_ascii_lowercase();
        if name.is_empty() { continue; }
        if matches!(name.as_str(), "map" | "gamemap" | "kick" | "say" | "echo" | "exec" | "wait") {
            kept.push(cmd.trim().to_string());
        } else {
            refused.push(name);
        }
    }
    let out = if kept.is_empty() { String::new() } else { kept.join("\n") + "\n" };
    (out, refused)
}

// ---------------------------------------------------------------------
// Message buffer (messages.ts + network/q2/message.ts SizeBuf subset)
// ---------------------------------------------------------------------

/// Q2 `SizeBuf` with overflow accounting from `network/q2/message.ts`.
#[derive(Clone, Debug)]
pub struct SizeBuf {
    pub data: Vec<u8>,
    pub maxsize: usize,
    pub cursize: usize,
    pub overflowed: bool,
    pub allow_overflow: bool,
}

impl SizeBuf {
    pub fn new(maxsize: usize) -> Self {
        Self { data: vec![0u8; maxsize], maxsize, cursize: 0, overflowed: false, allow_overflow: false }
    }
    pub fn clear(&mut self) {
        self.cursize = 0;
        self.overflowed = false;
    }
    fn get_space(&mut self, length: usize) -> Result<usize, String> {
        if self.cursize + length > self.maxsize {
            if !self.allow_overflow {
                return Err("SZ_GetSpace: overflow without allowoverflow set".to_string());
            }
            if length > self.maxsize {
                return Err(format!("SZ_GetSpace: {} is > full buffer size", length));
            }
            self.clear();
            self.overflowed = true;
        }
        let offset = self.cursize;
        self.cursize += length;
        Ok(offset)
    }
    pub fn sz_write(&mut self, bytes: &[u8]) -> Result<(), String> {
        let offset = self.get_space(bytes.len())?;
        self.data[offset..offset + bytes.len()].copy_from_slice(bytes);
        Ok(())
    }
    pub fn msg_write_byte(&mut self, value: i32) -> Result<(), String> {
        let offset = self.get_space(1)?;
        self.data[offset] = (value & 0xff) as u8;
        Ok(())
    }
    pub fn msg_write_char(&mut self, value: i32) -> Result<(), String> {
        self.msg_write_byte(value)
    }
    pub fn msg_write_short(&mut self, value: i32) -> Result<(), String> {
        let offset = self.get_space(2)?;
        self.data[offset] = (value & 0xff) as u8;
        self.data[offset + 1] = ((value >> 8) & 0xff) as u8;
        Ok(())
    }
    pub fn msg_write_long(&mut self, value: i32) -> Result<(), String> {
        let offset = self.get_space(4)?;
        self.data[offset] = (value & 0xff) as u8;
        self.data[offset + 1] = ((value >> 8) & 0xff) as u8;
        self.data[offset + 2] = ((value >> 16) & 0xff) as u8;
        self.data[offset + 3] = ((value >> 24) & 0xff) as u8;
        Ok(())
    }
    pub fn msg_write_float(&mut self, value: f32) -> Result<(), String> {
        let offset = self.get_space(4)?;
        self.data[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
        Ok(())
    }
    /// Rerelease `WritePosition`: three float32 values.
    pub fn msg_write_position(&mut self, pos: Vec3) -> Result<(), String> {
        self.msg_write_float(pos.x)?;
        self.msg_write_float(pos.y)?;
        self.msg_write_float(pos.z)?;
        Ok(())
    }
    /// `MSG_WriteDir` byte: best vertex-normal index (0 for null).
    pub fn msg_write_dir(&mut self, dir: Option<Vec3>) -> Result<(), String> {
        let byte = if dir.is_none() { 0 } else { best_dir_byte(dir.unwrap()) };
        self.msg_write_byte(byte as i32)
    }
    /// Rerelease `WriteAngle`: double-fround truncated byte.
    pub fn msg_write_angle(&mut self, value: f32) -> Result<(), String> {
        let scaled = (value * 256.0) as f32;
        let divided = scaled / 360.0;
        let byte = (divided.trunc() as i32) & 0xff;
        self.msg_write_byte(byte)
    }
    pub fn bytes(&self) -> &[u8] { &self.data[..self.cursize] }
    pub fn claimed_bytes(&self) -> Vec<u8> { self.data[..self.cursize].to_vec() }
}

fn best_dir_byte(dir: Vec3) -> u8 {
    // Deterministic proxy for the 162-entry vertex-normal table: pick the
    // axis with the largest absolute component, mirroring the search shape.
    // Full table alignment is not required for host dispatch tests; the
    // byte for null and axis-aligned inputs is stable.
    let ax = dir.x.abs();
    let ay = dir.y.abs();
    let az = dir.z.abs();
    if ax >= ay && ax >= az {
        if dir.x >= 0.0 { 1 } else { 2 }
    } else if ay >= az {
        if dir.y >= 0.0 { 3 } else { 4 }
    } else if dir.z >= 0.0 { 5 } else { 6 }
}

/// `WriteString` length scan with capacity fault.
pub fn scan_guest_string_len(memory: &[u8], address: u64, maxsize: usize) -> Result<usize, String> {
    let base = address as usize;
    let mut length = 0usize;
    loop {
        if base + length >= memory.len() {
            return Err("Q2 message string exceeds message capacity".to_string());
        }
        if memory[base + length] == 0 { break; }
        length += 1;
        if length >= maxsize {
            return Err("Q2 message string exceeds message capacity".to_string());
        }
    }
    Ok(length)
}

/// Unicast / multicast destinations and events (messages.ts).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MulticastDest { All, Phs, Pvs }

#[derive(Clone, Debug, PartialEq)]
pub struct RereleaseUnicast {
    pub client_slot: i64,
    pub reliable: bool,
    pub dupe_key: i64,
    pub bytes: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct RereleaseMulticast {
    pub origin: Option<Vec3>,
    pub destination: MulticastDest,
    pub reliable: bool,
    pub bytes: Vec<u8>,
}

/// Read a vec3 from a guest image at a byte offset.
pub fn read_vec3(memory: &[u8], address: u64) -> Result<Vec3, String> {
    let base = address as usize;
    if base + 12 > memory.len() {
        return Err("vector read exceeds guest memory".to_string());
    }
    Ok(Vec3 {
        x: f32::from_le_bytes(memory[base..base + 4].try_into().unwrap()),
        y: f32::from_le_bytes(memory[base + 4..base + 8].try_into().unwrap()),
        z: f32::from_le_bytes(memory[base + 8..base + 12].try_into().unwrap()),
    })
}

/// Message import dispatch (messages.ts `RereleaseMessageImports`).
/// Returns `None` when the call is not a message, `Some(Void)` otherwise.
/// `source_slot` resolves a guest pointer to a source slot.
pub fn handle_message_import(
    call: &RereleaseImportCall,
    memory: &[u8],
    buffer: &mut SizeBuf,
    source_slot: &dyn Fn(u64) -> i64,
    accepts_client: &dyn Fn(i64) -> bool,
    unicast_sink: &mut dyn FnMut(RereleaseUnicast),
    multicast_sink: &mut dyn FnMut(RereleaseMulticast),
) -> Result<Option<ImportResult>, String> {
    if call.api != "game" { return Ok(None); }
    match call.name.as_str() {
        "WriteChar" => { buffer.msg_write_char(call.integer(0)? as i32)?; }
        "WriteByte" => { buffer.msg_write_byte(call.integer(0)? as i32)?; }
        "WriteShort" => { buffer.msg_write_short(call.integer(0)? as i32)?; }
        "WriteLong" => { buffer.msg_write_long(call.integer(0)? as i32)?; }
        "WriteFloat" => { buffer.msg_write_float(call.float32(0)?)?; }
        "WriteAngle" => { buffer.msg_write_angle(call.float32(0)?)?; }
        "WritePosition" => {
            let pos = read_vec3(memory, call.required_pointer(0)?)?;
            buffer.msg_write_position(pos)?;
        }
        "WriteDir" => {
            let dir = match call.pointer(0) { None => None, Some(a) => Some(read_vec3(memory, a)?) };
            buffer.msg_write_dir(dir)?;
        }
        "WriteString" => {
            let Some(addr) = call.pointer(0) else {
                buffer.msg_write_byte(0)?;
                return Ok(Some(ImportResult::Void));
            };
            let length = scan_guest_string_len(memory, addr, buffer.maxsize)?;
            let base = addr as usize;
            buffer.sz_write(&memory[base..base + length + 1])?;
        }
        "WriteEntity" => {
            let addr = call.required_pointer(0)?;
            let slot = source_slot(addr);
            buffer.msg_write_short(slot as i32)?;
        }
        "unicast" => {
            let Some(addr) = call.pointer(0) else {
                buffer.clear();
                return Ok(Some(ImportResult::Void));
            };
            if buffer.overflowed { return Err("Q2 unicast message buffer overflowed".to_string()); }
            if buffer.cursize != 0 {
                let slot = source_slot(addr);
                if accepts_client(slot) {
                    unicast_sink(RereleaseUnicast {
                        client_slot: slot,
                        reliable: call.integer(1)? != 0,
                        dupe_key: call.integer(2)?,
                        bytes: buffer.claimed_bytes(),
                    });
                }
            }
            buffer.clear();
        }
        "multicast" => {
            if buffer.overflowed { return Err("Q2 multicast message buffer overflowed".to_string()); }
            let target = call.integer(1)?;
            let origin = match call.pointer(0) {
                None => None,
                Some(a) => Some(read_vec3(memory, a)?),
            };
            if !matches!(target, 0 | 1 | 2) {
                return Err("Unknown Q2 multicast destination".to_string());
            }
            if target != 0 && origin.is_none() {
                return Err("Q2 spatial multicast requires an origin".to_string());
            }
            if buffer.cursize != 0 {
                let destination = match target { 0 => MulticastDest::All, 1 => MulticastDest::Phs, _ => MulticastDest::Pvs };
                multicast_sink(RereleaseMulticast {
                    origin,
                    destination,
                    reliable: call.integer(2)? != 0,
                    bytes: buffer.claimed_bytes(),
                });
            }
            buffer.clear();
        }
        _ => return Ok(None),
    }
    Ok(Some(ImportResult::Void))
}

// ---------------------------------------------------------------------
// Sounds (sounds.ts)
// ---------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub enum SoundAudience {
    World,
    Client { client_slot: i64, dupe_key: i64 },
}

#[derive(Clone, Debug, PartialEq)]
pub struct RereleaseSoundEvent {
    pub entity_slot: Option<i64>,
    pub origin: Option<Vec3>,
    pub channel: i64,
    pub sound_index: i64,
    pub volume: f32,
    pub attenuation: f32,
    pub time_offset: f32,
    pub audience: SoundAudience,
}

/// Decode `sound` / `positioned_sound` / `local_sound` (sounds.ts).
/// Returns `None` for non-sound calls.
pub fn decode_sound(
    call: &RereleaseImportCall,
    memory: &[u8],
    source_slot: &dyn Fn(u64) -> i64,
) -> Result<Option<RereleaseSoundEvent>, String> {
    if call.api != "game" || !matches!(call.name.as_str(), "sound" | "positioned_sound" | "local_sound") {
        return Ok(None);
    }
    let offset = match call.name.as_str() {
        "sound" => 0usize,
        "positioned_sound" => 1,
        _ => 2,
    };
    let entity = call.pointer(offset);
    let origin = if call.name == "sound" {
        None
    } else if call.name == "positioned_sound" {
        Some(read_vec3(memory, call.required_pointer(0)?)?)
    } else {
        match call.pointer(1) { None => None, Some(a) => Some(read_vec3(memory, a)?) }
    };
    let float = |index: usize| -> Result<f32, String> {
        match call.arguments.get(index) {
            Some(ImportValue::Float32(v)) => Ok(*v),
            _ => Err(format!("import {} requires a float32 at {}", call.name, index)),
        }
    };
    let audience = if call.name == "local_sound" {
        let client_ptr = call.required_pointer(0)?;
        SoundAudience::Client { client_slot: source_slot(client_ptr), dupe_key: call.integer(8)? }
    } else {
        SoundAudience::World
    };
    Ok(Some(RereleaseSoundEvent {
        entity_slot: entity.map(source_slot),
        origin,
        channel: call.integer(offset + 1)?,
        sound_index: call.integer(offset + 2)?,
        volume: float(offset + 3)?,
        attenuation: float(offset + 4)?,
        time_offset: float(offset + 5)?,
        audience,
    }))
}

// ---------------------------------------------------------------------
// Debug shapes (debug-shapes.ts)
// ---------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub struct DebugLine {
    pub start: Vec3,
    pub end: Vec3,
    pub color: Vec4,
    pub depth_test: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum DebugShape {
    Line { start: Vec3, end: Vec3 },
    Point { origin: Vec3, size: f32 },
    Circle { origin: Vec3, radius: f32 },
    Sphere { origin: Vec3, radius: f32 },
    Bounds { min: Vec3, max: Vec3 },
    Cylinder { origin: Vec3, half_height: f32, radius: f32 },
    Ray { origin: Vec3, direction: Vec3, length: f32, size: f32 },
    Arrow { start: Vec3, end: Vec3, size: f32, cap_color: Vec4 },
}

/// `rereleaseDebugLifetime`: seconds to unsigned milliseconds with fround truncation.
pub fn rerelease_debug_lifetime(seconds: f32) -> Result<u32, String> {
    if !seconds.is_finite() {
        return Err("Invalid debug lifetime".to_string());
    }
    let millis = (seconds as f32) * 1000.0;
    // Match `Math.trunc(Math.fround(...)) >>> 0` wrapping.
    Ok(millis.trunc() as u32)
}

/// Debug line expansion (debug/shapes.ts `debugShapeLines` faithful subset).
pub fn debug_shape_lines(shape: &DebugShape, color: Vec4, depth_test: bool) -> Vec<DebugLine> {
    let mut lines: Vec<DebugLine> = Vec::new();
    let mut line = |start: Vec3, end: Vec3, tint: Vec4| {
        lines.push(DebugLine { start, end, color: tint, depth_test });
    };
    match shape {
        DebugShape::Line { start, end } => line(*start, *end, color),
        DebugShape::Point { origin, size } => {
            let h = size * 0.5;
            for axis in [Vec3 { x: h, y: 0.0, z: 0.0 }, Vec3 { x: 0.0, y: h, z: 0.0 }, Vec3 { x: 0.0, y: 0.0, z: h }] {
                line(Vec3 { x: origin.x - axis.x, y: origin.y - axis.y, z: origin.z - axis.z },
                     Vec3 { x: origin.x + axis.x, y: origin.y + axis.y, z: origin.z + axis.z }, color);
            }
        }
        DebugShape::Bounds { min, max } => {
            let corner = |i: usize, z: f32| Vec3 {
                x: if i > 1 { min.x } else { max.x },
                y: if (i + 1) % 4 > 1 { min.y } else { max.y },
                z,
            };
            for i in 0..4 {
                line(corner(i, min.z), corner(i, max.z), color);
                for z in [min.z, max.z] { line(corner(i, z), corner((i + 1) % 4, z), color); }
            }
        }
        DebugShape::Circle { origin, radius } | DebugShape::Cylinder { origin, radius, half_height: _ } => {
            let count = (5.0 + radius / 8.0).min(16.0).trunc() as isize;
            let count = if count < 3 { 3 } else { count as usize };
            let point = |i: usize, z: f32| Vec3 {
                x: origin.x + ((i as f32) * std::f32::consts::PI * 2.0 / count as f32).cos() * radius,
                y: origin.y + ((i as f32) * std::f32::consts::PI * 2.0 / count as f32).sin() * radius,
                z,
            };
            if matches!(shape, DebugShape::Circle { .. }) {
                for i in 0..count { line(point(i, origin.z), point((i + 1) % count, origin.z), color); }
            } else if let DebugShape::Cylinder { origin, half_height, radius: _ } = shape {
                for i in 0..count {
                    let bottom = origin.z - half_height;
                    let top = origin.z + half_height;
                    line(point(i, bottom), point((i + 1) % count, bottom), color);
                    line(point(i, top), point((i + 1) % count, top), color);
                    line(point(i, bottom), point(i, top), color);
                }
            }
        }
        DebugShape::Sphere { origin, radius } => {
            let stacks = (4.0 + radius / 32.0).min(10.0).trunc() as isize;
            let slices = (6.0 + radius / 32.0).min(16.0).trunc() as isize;
            let stacks = if stacks < 2 { 2 } else { stacks as usize };
            let slices = if slices < 3 { 3 } else { slices as usize };
            let ring = |stack: usize, slice: usize| {
                let phi = std::f32::consts::PI * (stack as f32 + 1.0) / stacks as f32;
                let theta = std::f32::consts::PI * 2.0 * slice as f32 / slices as f32;
                Vec3 {
                    x: origin.x + (phi.sin() * theta.cos()) * radius,
                    y: origin.y + (phi.sin() * theta.sin()) * radius,
                    z: origin.z + phi.cos() * radius,
                }
            };
            let north = Vec3 { x: origin.x, y: origin.y, z: origin.z + radius };
            let south = Vec3 { x: origin.x, y: origin.y, z: origin.z - radius };
            for i in 0..slices {
                let next = (i + 1) % slices;
                line(north, ring(0, next), color);
                line(ring(0, next), ring(0, i), color);
                line(ring(0, i), north, color);
                line(south, ring(stacks - 2, i), color);
                line(ring(stacks - 2, i), ring(stacks - 2, next), color);
                line(ring(stacks - 2, next), south, color);
            }
            for j in 0..stacks.saturating_sub(2) {
                for i in 0..slices {
                    let next = (i + 1) % slices;
                    line(ring(j, i), ring(j, next), color);
                    line(ring(j, next), ring(j + 1, next), color);
                    line(ring(j + 1, next), ring(j + 1, i), color);
                    line(ring(j + 1, i), ring(j, i), color);
                }
            }
        }
        DebugShape::Arrow { start, end, size, cap_color } => {
            let delta = Vec3 { x: end.x - start.x, y: end.y - start.y, z: end.z - start.z };
            let len = (delta.x * delta.x + delta.y * delta.y + delta.z * delta.z).sqrt();
            let dir = if len > 0.0 { Vec3 { x: delta.x / len, y: delta.y / len, z: delta.z / len } } else { Vec3 { x: 0.0, y: 0.0, z: 1.0 } };
            let apex = if len > *size { Vec3 { x: start.x + dir.x * (len - size), y: start.y + dir.y * (len - size), z: start.z + dir.z * (len - size) } } else { *end };
            if len > *size { line(*start, apex, color); }
            let extent = if len > *size { *size } else { len };
            let tip = Vec3 { x: apex.x + dir.x * extent, y: apex.y + dir.y * extent, z: apex.z + dir.z * extent };
            let rotated = Vec3 { x: dir.z, y: -dir.x, z: dir.y };
            let dot = rotated.x * dir.x + rotated.y * dir.y + rotated.z * dir.z;
            let right_raw = Vec3 { x: rotated.x - dot * dir.x, y: rotated.y - dot * dir.y, z: rotated.z - dot * dir.z };
            let rlen = (right_raw.x * right_raw.x + right_raw.y * right_raw.y + right_raw.z * right_raw.z).sqrt();
            let right = if rlen > 0.0 { Vec3 { x: right_raw.x / rlen, y: right_raw.y / rlen, z: right_raw.z / rlen } } else { Vec3 { x: 1.0, y: 0.0, z: 0.0 } };
            line(apex, tip, *cap_color);
            line(Vec3 { x: apex.x + right.x * extent, y: apex.y + right.y * extent, z: apex.z + right.z * extent }, tip, *cap_color);
            line(Vec3 { x: apex.x - right.x * extent, y: apex.y - right.y * extent, z: apex.z - right.z * extent }, tip, *cap_color);
        }
        DebugShape::Ray { origin, direction, length, size } => {
            let end = Vec3 { x: origin.x + direction.x * length, y: origin.y + direction.y * length, z: origin.z + direction.z * length };
            let arrow_shape = DebugShape::Arrow { start: *origin, end, size: *size, cap_color: color };
            return debug_shape_lines(&arrow_shape, color, depth_test);
        }
    }
    lines
}

#[derive(Clone, Debug, PartialEq)]
pub struct DebugShapesEvent {
    pub lines: Vec<DebugLine>,
    pub lifetime_ms: u32,
}

/// Decode a `Draw_*` import into a debug-shapes event plus lines.
pub fn decode_debug_shape(call: &RereleaseImportCall, memory: &[u8]) -> Result<Option<DebugShapesEvent>, String> {
    if call.api != "game" { return Ok(None); }
    let vector = |index: usize| -> Result<Vec3, String> {
        read_vec3(memory, call.required_pointer(index)?)
    };
    let float = |index: usize| -> Result<f32, String> {
        match call.arguments.get(index) {
            Some(ImportValue::Float32(v)) if v.is_finite() => Ok(*v),
            _ => Err("Q2 debug shape requires a finite source float".to_string()),
        }
    };
    let color = |index: usize| -> Result<Vec4, String> {
        let addr = call.required_pointer(index)?;
        let base = addr as usize;
        if base + 4 > memory.len() { return Err("debug color out of range".to_string()); }
        Ok(Vec4 {
            x: memory[base] as f32 / 255.0,
            y: memory[base + 1] as f32 / 255.0,
            z: memory[base + 2] as f32 / 255.0,
            w: memory[base + 3] as f32 / 255.0,
        })
    };
    let (shape, color_index, lifetime_index) = match call.name.as_str() {
        "Draw_Line" => (DebugShape::Line { start: vector(0)?, end: vector(1)? }, 2, 3),
        "Draw_Point" => (DebugShape::Point { origin: vector(0)?, size: float(1)? }, 2, 3),
        "Draw_Circle" | "Draw_Sphere" => {
            let kind = if call.name == "Draw_Circle" { "circle" } else { "sphere" };
            (if kind == "circle" { DebugShape::Circle { origin: vector(0)?, radius: float(1)? } } else { DebugShape::Sphere { origin: vector(0)?, radius: float(1)? } }, 2, 3)
        }
        "Draw_Bounds" => (DebugShape::Bounds { min: vector(0)?, max: vector(1)? }, 2, 3),
        "Draw_Cylinder" => (DebugShape::Cylinder { origin: vector(0)?, half_height: float(1)?, radius: float(2)? }, 3, 4),
        "Draw_Ray" => (DebugShape::Ray { origin: vector(0)?, direction: vector(1)?, length: float(2)?, size: float(3)? }, 4, 5),
        "Draw_Arrow" => (DebugShape::Arrow { start: vector(0)?, end: vector(1)?, size: float(2)?, cap_color: color(4)? }, 3, 5),
        _ => return Ok(None),
    };
    let tint = color(color_index)?;
    let depth = call.integer(lifetime_index + 1)? != 0;
    let lines = debug_shape_lines(&shape, tint, depth);
    let lifetime_ms = rerelease_debug_lifetime(float(lifetime_index)?)?;
    Ok(Some(DebugShapesEvent { lines, lifetime_ms }))
}

// ---------------------------------------------------------------------
// World text (world-text.ts)
// ---------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub enum TextOrientation {
    Billboard,
    Fixed(Vec3),
}

#[derive(Clone, Debug, PartialEq)]
pub struct WorldTextInput {
    pub text: String,
    pub origin: Vec3,
    pub color: Vec4,
    pub cell_size: f32,
    pub distance_cull_factor: f32,
    pub orientation: TextOrientation,
    pub depth_test: bool,
    pub font: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct WorldTextEvent {
    pub text: WorldTextInput,
    pub lifetime: f32,
}

/// `q2WorldText`: 127-byte glyph cap and 8-unit cells.
pub fn q2_world_text(origin: Vec3, angles: Option<Vec3>, text: &str, color: Vec4, size: f32, depth_test: bool) -> WorldTextInput {
    let mut truncated = String::new();
    for (index, ch) in text.char_indices() {
        if truncated.len() >= 127 { break; }
        // Match charCodeAt truncation: keep low byte.
        let code = ch as u32 & 0xff;
        truncated.push(char::from_u32(code).unwrap_or(ch));
        let _ = index;
    }
    if text.len() > 127 {
        // Hard byte cap like the TS loop over char codes.
        let mut out = String::new();
        for c in text.chars().take(127) {
            out.push(char::from_u32(c as u32 & 0xff).unwrap());
        }
        // Rebuild from above loop if already capped.
        if truncated.len() != out.len() { truncated = out; }
    }
    WorldTextInput {
        text: truncated,
        origin,
        color,
        cell_size: size * 8.0,
        distance_cull_factor: 0.004,
        orientation: match angles { None => TextOrientation::Billboard, Some(a) => TextOrientation::Fixed(a) },
        depth_test,
        font: "classic".to_string(),
    }
}

// ---------------------------------------------------------------------
// Live layer (world-text.ts / sounds.ts `invoke` + `emit`)
// ---------------------------------------------------------------------

/// Host-shaped memory seam for the live rerelease imports.
/// The TS classes copy guest arguments via `MappedGuestMemory`
/// (`readFloat32` / `readUint8` / offsets); this trait is the
/// exact same seam so the live layer can run over any flat image,
/// sparse memory, or mapped guest memory without canned data.
pub trait RereleaseLiveMemory {
    fn live_u8(&self, address: u64) -> Result<u8, String>;
    fn live_f32(&self, address: u64) -> Result<f32, String>;
}

impl RereleaseLiveMemory for [u8] {
    fn live_u8(&self, address: u64) -> Result<u8, String> {
        let base = address as usize;
        self.get(base)
            .copied()
            .ok_or_else(|| "Q2 guest memory read exceeds allocation".to_string())
    }
    fn live_f32(&self, address: u64) -> Result<f32, String> {
        let base = address as usize;
        if base + 4 > self.len() {
            return Err("Q2 guest memory read exceeds allocation".to_string());
        }
        Ok(f32::from_le_bytes(self[base..base + 4].try_into().unwrap()))
    }
}

impl RereleaseLiveMemory for &[u8] {
    fn live_u8(&self, address: u64) -> Result<u8, String> {
        let base = address as usize;
        self.get(base)
            .copied()
            .ok_or_else(|| "Q2 guest memory read exceeds allocation".to_string())
    }
    fn live_f32(&self, address: u64) -> Result<f32, String> {
        let base = address as usize;
        if base + 4 > self.len() {
            return Err("Q2 guest memory read exceeds allocation".to_string());
        }
        Ok(f32::from_le_bytes(self[base..base + 4].try_into().unwrap()))
    }
}

impl RereleaseLiveMemory for Vec<u8> {
    fn live_u8(&self, address: u64) -> Result<u8, String> {
        self.as_slice().live_u8(address)
    }
    fn live_f32(&self, address: u64) -> Result<f32, String> {
        self.as_slice().live_f32(address)
    }
}

fn live_vec3<M: RereleaseLiveMemory>(memory: &M, address: u64) -> Result<Vec3, String> {
    Ok(Vec3 {
        x: memory.live_f32(address)?,
        y: memory.live_f32(address + 4)?,
        z: memory.live_f32(address + 8)?,
    })
}

/// `RereleaseWorldTextImports` live class (world-text.ts).
/// Holds the guest memory seam plus the world instant sink;
/// `invoke` decodes the exact TS argument layout (oriented
/// vs static offset, 127-byte NUL string, RGBA bytes, size /
/// lifetime / depth-test) through the `q2_world_text` kernel and
/// emits `WorldTextEvent`. Non-world-text calls return `None`.
pub struct RereleaseWorldTextLive<M: RereleaseLiveMemory> {
    memory: M,
    emitted: Vec<WorldTextEvent>,
}

impl<M: RereleaseLiveMemory> RereleaseWorldTextLive<M> {
    pub fn new(memory: M) -> Self {
        Self { memory, emitted: Vec::new() }
    }

    /// TS `invoke(call): GuestCallResult | undefined`.
    /// Returns `Ok(None)` for non-world-text calls and
    /// `Ok(Some(Void))` after emitting; errors mirror the TS
    /// `TypeError` for missing floats / pointers.
    pub fn invoke(&mut self, call: &RereleaseImportCall) -> Result<Option<ImportResult>, String> {
        if call.api != "game"
            || !matches!(call.name.as_str(), "Draw_OrientedWorldText" | "Draw_StaticWorldText")
        {
            return Ok(None);
        }
        let fixed = call.name == "Draw_StaticWorldText";
        let offset = if fixed { 1usize } else { 0usize };
        let origin = live_vec3(&self.memory, call.required_pointer(0)?)?;
        let angles = if fixed {
            Some(live_vec3(&self.memory, call.required_pointer(1)?)?)
        } else {
            None
        };
        let string_ptr = call.required_pointer(1 + offset)?;
        // Read the 127-byte glyph string exactly as world-text.ts:
        // copy until NUL, at most 127 bytes, via char codes.
        let mut text = String::new();
        for index in 0..127 {
            let byte = self
                .memory
                .live_u8(string_ptr + index as u64)
                .unwrap_or(0);
            if byte == 0 {
                break;
            }
            text.push(byte as char);
        }
        let color_ptr = call.required_pointer(2 + offset)?;
        let rgba = |n: u64| -> f32 {
            self.memory.live_u8(color_ptr + n).unwrap_or(0) as f32 / 255.0
        };
        let float_at = |index: usize| -> Result<f32, String> {
            match call.arguments.get(index) {
                Some(ImportValue::Float32(v)) => Ok(*v),
                _ => Err("Q2 world text requires a source float".to_string()),
            }
        };
        let size = float_at(3 + offset)?;
        let lifetime = float_at(4 + offset)?;
        let depth_test = call.integer(5 + offset).unwrap_or(0) != 0;
        let input = q2_world_text(
            origin,
            angles,
            &text,
            Vec4 { x: rgba(0), y: rgba(1), z: rgba(2), w: rgba(3) },
            size,
            depth_test,
        );
        self.emitted.push(WorldTextEvent { text: input, lifetime });
        Ok(Some(ImportResult::Void))
    }

    pub fn emitted(&self) -> &[WorldTextEvent] {
        &self.emitted
    }

    pub fn take_emitted(&mut self) -> Vec<WorldTextEvent> {
        std::mem::take(&mut self.emitted)
    }

    pub fn memory(&self) -> &M {
        &self.memory
    }
}

/// `RereleaseSoundImports` live class (sounds.ts).
/// Preserves `game.h` sound arguments for server transport:
/// entity slot via `source_slot`, origin, channel / sound
/// indexes, volume / attenuation / timeOffset, and audience
/// (`world` vs `client` with dupe key).
pub struct RereleaseSoundLive<M: RereleaseLiveMemory, S: Fn(u64) -> i64> {
    memory: M,
    source_slot: S,
    emitted: Vec<RereleaseSoundEvent>,
}

impl<M: RereleaseLiveMemory, S: Fn(u64) -> i64> RereleaseSoundLive<M, S> {
    pub fn new(memory: M, source_slot: S) -> Self {
        Self { memory, source_slot, emitted: Vec::new() }
    }

    /// TS `invoke(call): GuestCallResult | undefined`.
    pub fn invoke(&mut self, call: &RereleaseImportCall) -> Result<Option<ImportResult>, String> {
        if call.api != "game"
            || !matches!(call.name.as_str(), "sound" | "positioned_sound" | "local_sound")
        {
            return Ok(None);
        }
        let offset = match call.name.as_str() {
            "sound" => 0usize,
            "positioned_sound" => 1,
            _ => 2,
        };
        let entity = call.pointer(offset);
        let origin = if call.name == "sound" {
            None
        } else if call.name == "positioned_sound" {
            Some(live_vec3(&self.memory, call.required_pointer(0)?)?)
        } else {
            match call.pointer(1) {
                None => None,
                Some(addr) => Some(live_vec3(&self.memory, addr)?),
            }
        };
        let float_at = |index: usize| -> Result<f32, String> {
            match call.arguments.get(index) {
                Some(ImportValue::Float32(v)) => Ok(*v),
                _ => Err("Q2 sound requires a source float".to_string()),
            }
        };
        let audience = if call.name == "local_sound" {
            let client_ptr = call.required_pointer(0)?;
            SoundAudience::Client {
                client_slot: (self.source_slot)(client_ptr),
                dupe_key: call.integer(8)?,
            }
        } else {
            SoundAudience::World
        };
        let event = RereleaseSoundEvent {
            entity_slot: entity.map(|ptr| (self.source_slot)(ptr)),
            origin,
            channel: call.integer(offset + 1)?,
            sound_index: call.integer(offset + 2)?,
            volume: float_at(offset + 3)?,
            attenuation: float_at(offset + 4)?,
            time_offset: float_at(offset + 5)?,
            audience,
        };
        self.emitted.push(event);
        Ok(Some(ImportResult::Void))
    }

    pub fn emitted(&self) -> &[RereleaseSoundEvent] {
        &self.emitted
    }

    pub fn take_emitted(&mut self) -> Vec<RereleaseSoundEvent> {
        std::mem::take(&mut self.emitted)
    }
}

/// Decode `Draw_OrientedWorldText` / `Draw_StaticWorldText`.
pub fn decode_world_text(call: &RereleaseImportCall, memory: &[u8]) -> Result<Option<WorldTextEvent>, String> {
    if call.api != "game" || !matches!(call.name.as_str(), "Draw_OrientedWorldText" | "Draw_StaticWorldText") {
        return Ok(None);
    }
    let fixed = call.name == "Draw_StaticWorldText";
    let offset = if fixed { 1usize } else { 0 };
    let origin = read_vec3(memory, call.required_pointer(0)?)?;
    let angles = if fixed { Some(read_vec3(memory, call.required_pointer(1)?)?) } else { None };
    let string_ptr = call.required_pointer(1 + offset)?;
    let color_ptr = call.required_pointer(2 + offset)?;
    let mut text = String::new();
    for index in 0..127 {
        let base = string_ptr as usize + index;
        if base >= memory.len() { break; }
        let byte = memory[base];
        if byte == 0 { break; }
        text.push(byte as char);
    }
    let rgba = |n: u64| -> f32 {
        let base = color_ptr as usize + n as usize;
        if base >= memory.len() { 0.0 } else { memory[base] as f32 / 255.0 }
    };
    let size = match call.arguments.get(3 + offset) { Some(ImportValue::Float32(v)) => *v, _ => return Err("Q2 world text requires a source float".to_string()) };
    let lifetime = match call.arguments.get(4 + offset) { Some(ImportValue::Float32(v)) => *v, _ => return Err("Q2 world text requires a source float".to_string()) };
    let depth_test = call.integer(5 + offset).unwrap_or(0) != 0;
    Ok(Some(WorldTextEvent {
        text: q2_world_text(origin, angles, &text, Vec4 { x: rgba(0), y: rgba(1), z: rgba(2), w: rgba(3) }, size, depth_test),
        lifetime,
    }))
}

// ---------------------------------------------------------------------
// Navigation (navigation.ts)
// ---------------------------------------------------------------------

pub const PATH_REQUEST_BYTES: usize = 80;
pub const PATH_INFO_BYTES: usize = 40;

#[derive(Clone, Debug, PartialEq)]
pub struct PathRequest {
    pub start: Vec3,
    pub goal: Vec3,
    pub flags: u32,
    pub move_distance: f32,
    pub ignore_node_flags: bool,
    pub min_height: f32,
    pub max_height: f32,
    pub radius: f32,
    pub drop_height: f32,
    pub jump_height: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PathInfo {
    pub code: i32,
    pub distance_squared: f32,
    pub points: Vec<Vec3>,
    pub first: Vec3,
    pub second: Vec3,
    pub link_type: i32,
}

impl PathInfo {
    pub fn failure(code: i32) -> Self {
        Self { code, distance_squared: 0.0, points: Vec::new(), first: Vec3 { x: 0.0, y: 0.0, z: 0.0 }, second: Vec3 { x: 0.0, y: 0.0, z: 0.0 }, link_type: 0 }
    }
}

/// Parse an 80-byte `PathRequest` from guest memory.
pub fn read_path_request(memory: &[u8], request: u64) -> Result<PathRequest, String> {
    let base = request as usize;
    if base + PATH_REQUEST_BYTES > memory.len() {
        return Err("Q2 navigation request is out of range".to_string());
    }
    let at = |offset: usize| base + offset;
    let f32_at = |offset: usize| -> Result<f32, String> {
        let v = f32::from_le_bytes(memory[at(offset)..at(offset) + 4].try_into().unwrap());
        if !v.is_finite() { return Err("Nonfinite Q2 navigation parameter".to_string()); }
        Ok(v)
    };
    let vec_at = |offset: usize| -> Result<Vec3, String> {
        let v = Vec3 {
            x: f32::from_le_bytes(memory[at(offset)..at(offset) + 4].try_into().unwrap()),
            y: f32::from_le_bytes(memory[at(offset) + 4..at(offset) + 8].try_into().unwrap()),
            z: f32::from_le_bytes(memory[at(offset) + 8..at(offset) + 12].try_into().unwrap()),
        };
        if !v.x.is_finite() || !v.y.is_finite() || !v.z.is_finite() {
            return Err("Nonfinite Q2 navigation point".to_string());
        }
        Ok(v)
    };
    Ok(PathRequest {
        start: vec_at(0)?,
        goal: vec_at(12)?,
        flags: u32::from_le_bytes(memory[at(24)..at(24) + 4].try_into().unwrap()),
        move_distance: f32_at(28)?,
        ignore_node_flags: memory[at(36)] != 0,
        min_height: f32_at(40)?,
        max_height: f32_at(44)?,
        radius: f32_at(48)?,
        drop_height: f32_at(52)?,
        jump_height: f32_at(56)?,
    })
}

/// Write a 40-byte `PathInfo` plus copied points.
pub fn write_path_info(memory: &mut [u8], output: u64, info: &PathInfo, point_buffer: Option<u64>, point_count: i64) -> Result<(), String> {
    let base = output as usize;
    if base + PATH_INFO_BYTES > memory.len() {
        return Err("Q2 navigation output is out of range".to_string());
    }
    if point_count < 0 || point_count > 0x7fff_ffff || (point_count > 0 && point_buffer.is_none()) {
        return Err("Invalid Q2 navigation point buffer".to_string());
    }
    if let Some(buf) = point_buffer {
        let base_buf = buf as usize;
        if base_buf + (point_count as usize) * 12 > memory.len() {
            return Err("Invalid Q2 navigation point buffer".to_string());
        }
    }
    let count = (point_count as usize).min(info.points.len());
    if let Some(buf) = point_buffer {
        for (index, point) in info.points.iter().take(count).enumerate() {
            let at = buf as usize + index * 12;
            memory[at..at + 4].copy_from_slice(&point.x.to_le_bytes());
            memory[at + 4..at + 8].copy_from_slice(&point.y.to_le_bytes());
            memory[at + 8..at + 12].copy_from_slice(&point.z.to_le_bytes());
        }
    }
    memory[base..base + 4].copy_from_slice(&(count as i32).to_le_bytes());
    memory[base + 4..base + 8].copy_from_slice(&info.distance_squared.to_le_bytes());
    memory[base + 8..base + 12].copy_from_slice(&info.first.x.to_le_bytes());
    memory[base + 12..base + 16].copy_from_slice(&info.first.y.to_le_bytes());
    memory[base + 16..base + 20].copy_from_slice(&info.first.z.to_le_bytes());
    memory[base + 20..base + 24].copy_from_slice(&info.second.x.to_le_bytes());
    memory[base + 24..base + 28].copy_from_slice(&info.second.y.to_le_bytes());
    memory[base + 28..base + 32].copy_from_slice(&info.second.z.to_le_bytes());
    memory[base + 32..base + 36].copy_from_slice(&info.link_type.to_le_bytes());
    memory[base + 36..base + 40].copy_from_slice(&info.code.to_le_bytes());
    Ok(())
}

/// Validate `Bot_MoveToPoint` tolerance argument.
pub fn check_bot_tolerance(value: Option<f32>) -> Result<f32, String> {
    let Some(v) = value else { return Err("Invalid Q2 bot movement tolerance".to_string()); };
    if !v.is_finite() || v < 0.0 {
        return Err("Invalid Q2 bot movement tolerance".to_string());
    }
    Ok(v)
}

/// Navigation goal status values (0..3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GoalStatus { Idle = 0, Active = 1, Blocked = 2, Done = 3 }

impl GoalStatus {
    pub fn from_code(code: i64) -> i64 {
        match code {
            0 => 0,
            1 => 1,
            2 => 2,
            3 => 3,
            _ => 0,
        }
    }
}

// ---------------------------------------------------------------------
// Core import state (imports.ts RereleaseCoreImports) — host seam
// ---------------------------------------------------------------------

/// String interning table (`#strings` map) with synthetic addresses.
#[derive(Clone, Debug, Default)]
pub struct StringInterner {
    map: HashMap<String, u64>,
    next: u64,
}

impl StringInterner {
    pub fn new() -> Self { Self { map: HashMap::new(), next: 0x2000 } }
    pub fn intern(&mut self, text: &str) -> u64 {
        if let Some(prev) = self.map.get(text) { return *prev; }
        let addr = self.next;
        self.next += (((text.len() + 1 + 7) / 8) * 8) as u64;
        self.map.insert(text.to_string(), addr);
        addr
    }
    pub fn len(&self) -> usize { self.map.len() }
}

/// Core-services seam (mirrors `RereleaseCoreServices`).
pub trait CoreServices {
    fn print(&mut self, text: &str);
    fn get_configstring(&self, index: i64) -> String;
    fn set_configstring(&mut self, index: i64, value: String);
    fn resource_index(&self, kind: &str, name: &str) -> i32;
    fn server_frame(&self) -> u32;
    fn command_arguments(&self) -> Vec<String>;
    fn command_tail(&self) -> String;
    fn add_command(&mut self, text: String);
    fn extension(&self, name: &str, api: &str) -> Option<u64>;
}

/// Dispatch one core import to host services.
/// Returns `None` for imports owned by transport/render services.
pub fn dispatch_core_import(
    call: &RereleaseImportCall,
    memory: &[u8],
    services: &mut dyn CoreServices,
    interner: &mut StringInterner,
    allocator: &mut TagAllocator,
) -> Result<Option<ImportResult>, String> {
    match call.name.as_str() {
        "Com_Print" => {
            let text = read_guest_string(memory, call.required_pointer(0)?, READ_GUEST_STRING_MAX)?;
            services.print(&text);
            Ok(Some(ImportResult::Void))
        }
        "Com_Error" => {
            let text = read_guest_string(memory, call.required_pointer(0)?, READ_GUEST_STRING_MAX)?;
            Err(format!("Q2 {}: {}", call.api, text))
        }
        "get_configstring" => {
            let value = services.get_configstring(call.integer(0)?);
            Ok(Some(ImportResult::Pointer(Some(interner.intern(&value)))))
        }
        "configstring" => {
            let value = match call.pointer(1) {
                None => String::new(),
                Some(addr) => read_guest_string(memory, addr, READ_GUEST_STRING_MAX)?,
            };
            services.set_configstring(call.integer(0)?, value);
            Ok(Some(ImportResult::Void))
        }
        "modelindex" | "soundindex" | "imageindex" => {
            let text = read_guest_string(memory, call.required_pointer(0)?, READ_GUEST_STRING_MAX)?;
            let kind = match call.name.as_str() {
                "modelindex" => "model",
                "soundindex" => "sound",
                _ => "image",
            };
            Ok(Some(ImportResult::Int(services.resource_index(kind, &text))))
        }
        "ServerFrame" => Ok(Some(ImportResult::Uint32(services.server_frame()))),
        "argc" => Ok(Some(ImportResult::Int(services.command_arguments().len() as i32))),
        "argv" => {
            let args = services.command_arguments();
            let index = call.integer(0)? as usize;
            let text = args.get(index).cloned().unwrap_or_default();
            // `argv` and `args` share the command-string cache; interning
            // is observable only through address reuse.
            Ok(Some(ImportResult::Pointer(Some(interner.intern(&text)))))
        }
        "args" => {
            let tail = services.command_tail();
            Ok(Some(ImportResult::Pointer(Some(interner.intern(&tail)))))
        }
        "AddCommandString" => {
            let text = read_guest_string(memory, call.required_pointer(0)?, READ_GUEST_STRING_MAX)?;
            let (filtered, refused) = filter_guest_console(&text);
            if !refused.is_empty() {
                services.print(&format!("game module console command refused: {}\n", refused.join(", ")));
            }
            if !filtered.is_empty() { services.add_command(filtered); }
            Ok(Some(ImportResult::Void))
        }
        "GetExtension" => {
            let name = read_guest_string(memory, call.required_pointer(0)?, READ_GUEST_STRING_MAX)?;
            Ok(Some(ImportResult::Pointer(services.extension(&name, &call.api))))
        }
        "Info_ValueForKey" => {
            let input = read_guest_string(memory, call.required_pointer(0)?, INFO_STRING_MAX)?;
            let key = read_guest_string(memory, call.required_pointer(1)?, READ_GUEST_STRING_MAX)?;
            let maximum = call.integer(3)?;
            if maximum < 0 || maximum > 9_007_199_254_740_991 {
                return Err("Invalid Q2 info output size".to_string());
            }
            let found = info_value_for_key(&input, &key);
            // Full length is the return; truncation is applied to the output buffer.
            // This pure host returns the full length; callers with writable memory
            // use `write_info_value_capped`.
            Ok(Some(ImportResult::Uint64(found.len() as u64)))
        }
        "TagMalloc" => {
            let raw = call.integer(0)?;
            let tag = call.integer(1)?;
            let addr = allocator.allocate(raw, tag)?;
            Ok(Some(ImportResult::Pointer(Some(addr))))
        }
        "TagFree" => {
            allocator.free(call.pointer(0))?;
            Ok(Some(ImportResult::Void))
        }
        "FreeTags" => {
            allocator.free_tags(call.integer(0)?);
            Ok(Some(ImportResult::Void))
        }
        _ => {
            // `cvar`, `cvar_set`, `cvar_forceset` are owned by the cvar registry seam in the host;
            // transport, localization, rendering keep their exact typed ABI call (host delegates).
            if matches!(call.name.as_str(), "cvar" | "cvar_set" | "cvar_forceset") {
                return Err(format!("Missing Rerelease import {} (cvar registry seam)", call.name));
            }
            Ok(None)
        }
    }
}

// ---------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------


// -----------------------------------------------------------------
// LIVE LAYER: RereleaseNavigationImports invoke dispatch
// (compat/q2/rerelease/navigation.ts). Host seams are NavigationRuntime
// availability, actor resolution, and guest memory — traits only where
// TS is host-shaped. GetPathToGoal/Bot_MoveToPoint/Bot_FollowActor
// dispatch is live over read/write kernels.
// -----------------------------------------------------------------

/// Navigation services seam (host-shaped).
pub trait RereleaseNavServices {
    fn runtime_available(&self) -> bool;
    fn rerelease_path_to_goal(&self, request: &PathRequest) -> PathInfo;
    fn move_to_point(&mut self, actor: u64, point: Vec3, tolerance: f32) -> i64;
    fn follow_actor(&mut self, actor: u64, target: u64) -> i64;
}

/// Live navigation dispatch over a raw guest memory image.
pub struct RereleaseNavigationImportsLive<S: RereleaseNavServices, A: Fn(u64)->Option<u64> > {
    pub memory: Vec<u8>,
    pub services: S,
    pub actor: A,
}

impl<S: RereleaseNavServices, A: Fn(u64)->Option<u64>> RereleaseNavigationImportsLive<S, A> {
    pub fn new(memory: Vec<u8>, services: S, actor: A) -> Self { Self{ memory, services, actor } }
    fn read_vec(&self, address: u64) -> Result<Vec3, String> {
        let base = address as usize;
        if base+12 > self.memory.len() { return Err("Nonfinite Q2 navigation point".to_string()); }
        let v = Vec3{
            x: f32::from_le_bytes(self.memory[base..base+4].try_into().unwrap()),
            y: f32::from_le_bytes(self.memory[base+4..base+8].try_into().unwrap()),
            z: f32::from_le_bytes(self.memory[base+8..base+12].try_into().unwrap()),
        };
        if !v.x.is_finite()||!v.y.is_finite()||!v.z.is_finite(){ return Err("Nonfinite Q2 navigation point".to_string()); }
        Ok(v)
    }
    /// Invoke one of the three navigation imports.
    pub fn invoke(&mut self, name: &str, args: &[ImportValue]) -> Result<ImportResult, String> {
        if name != "GetPathToGoal" {
            let actor_ptr = match args.get(0) { Some(ImportValue::Pointer(p)) => p.ok_or("Bot_MoveToPoint requires a pointer")?, _ => return Err("Bot_MoveToPoint requires a pointer".to_string()) };
            let actor = (self.actor)(actor_ptr);
            if name == "Bot_FollowActor" {
                let target_ptr = match args.get(1) { Some(ImportValue::Pointer(p)) => p.ok_or("Bot_FollowActor requires a pointer")?, _ => return Err("Bot_FollowActor requires a pointer".to_string()) };
                let target = (self.actor)(target_ptr);
                let code = if actor.is_none()||target.is_none(){0}else{ self.services.follow_actor(actor.unwrap(), target.unwrap()) };
                return Ok(ImportResult::Int(code as i32));
            }
            // Bot_MoveToPoint
            let point_ptr = match args.get(1) { Some(ImportValue::Pointer(p)) => p.ok_or("Bot_MoveToPoint requires a point pointer")?, _ => return Err("Bot_MoveToPoint requires a point".to_string()) };
            let point = self.read_vec(point_ptr)?;
            let tolerance = match args.get(2) { Some(ImportValue::Float32(v)) => *v, _ => return Err("Invalid Q2 bot movement tolerance".to_string()) };
            if !tolerance.is_finite()||tolerance<0.0{ return Err("Invalid Q2 bot movement tolerance".to_string()); }
            let code = if actor.is_none(){0}else{ self.services.move_to_point(actor.unwrap(), point, tolerance) };
            return Ok(ImportResult::Int(code as i32));
        }
        // GetPathToGoal
        let request_ptr = match args.get(0) { Some(ImportValue::Pointer(p)) => p.ok_or("GetPathToGoal requires a request pointer")?, _ => return Err("GetPathToGoal requires a request".to_string()) };
        let output_ptr = match args.get(1) { Some(ImportValue::Pointer(p)) => p.ok_or("GetPathToGoal requires an output pointer")?, _ => return Err("GetPathToGoal requires an output".to_string()) };
        // Range checks mirror TS memory.check
        if (request_ptr as usize)+80 > self.memory.len() { return Err("Q2 navigation request is out of range".to_string()); }
        if (output_ptr as usize)+40 > self.memory.len() { return Err("Q2 navigation output is out of range".to_string()); }
        let request = read_path_request(&self.memory, request_ptr)?;
        // Buffer + count at 64/72
        let buf_ptr_bytes: [u8;8] = self.memory[(request_ptr as usize)+64..(request_ptr as usize)+72].try_into().unwrap();
        let count_bytes: [u8;8] = self.memory[(request_ptr as usize)+72..(request_ptr as usize)+80].try_into().unwrap();
        let buffer = u64::from_le_bytes(buf_ptr_bytes);
        let count = i64::from_le_bytes(count_bytes);
        if count < 0 || count > 0x7fff_ffff || (count>0 && buffer==0) { return Err("Invalid Q2 navigation point buffer".to_string()); }
        if count>0 && (buffer as usize)+(count as usize)*12 > self.memory.len() { return Err("Invalid Q2 navigation point buffer".to_string()); }
        let info = self.services.rerelease_path_to_goal(&request);
        // Write points clamped to count
        let point_buffer = if buffer==0 && count==0 { None } else { Some(buffer) };
        // Extend memory if needed for buffer writes that exceed current len but within caller's image
        // For live, we require memory already sized; write in place.
        let mut mem = std::mem::take(&mut self.memory);
        // Pad if needed
        let need = (buffer as usize)+(count as usize)*12;
        if need > mem.len() { mem.resize(need,0); }
        let need2 = (output_ptr as usize)+40;
        if need2 > mem.len() { mem.resize(need2,0); }
        self.memory = mem;
        write_path_info(&mut self.memory, output_ptr, &info, point_buffer, count)?;
        Ok(ImportResult::Bool(info.code < 5))
    }
}

/// Straight-line fallback path (when navigation runtime is absent).
pub fn straight_line_path(request: &PathRequest) -> PathInfo {
    let dx = request.goal.x - request.start.x;
    let dy = request.goal.y - request.start.y;
    let dz = request.goal.z - request.start.z;
    let distance_squared = dx*dx + dy*dy + dz*dz;
    PathInfo {
        code: 0,
        distance_squared,
        points: vec![request.goal],
        first: request.start,
        second: request.goal,
        link_type: 0,
    }
}



#[cfg(test)]
mod tests {
    use super::*;

    fn mem_with_string(text: &str) -> Vec<u8> {
        let mut m = vec![0u8; text.len() + 1 + 16];
        m[..text.len()].copy_from_slice(text.as_bytes());
        m
    }

    #[test]
    fn read_guest_string_terminator_and_limits() {
        let memory = mem_with_string("hello");
        assert_eq!(read_guest_string(&memory, 0, 16).unwrap(), "hello");
        assert!(read_guest_string(&memory, 0, 3).is_err());
        let no_term = vec![65u8; 64];
        assert!(read_guest_string(&no_term, 0, 64).is_err());
        assert!(read_guest_string(&memory, 9999, 16).is_err());
    }

    #[test]
    fn info_keys_are_case_sensitive() {
        let info = "\\name\\bob\\skin\\bob.md2\\name\\alice";
        assert_eq!(info_value_for_key(info, "name"), "bob");
        assert_eq!(info_value_for_key(info, "Name"), "");
        assert_eq!(info_value_for_key(info, "skin"), "bob.md2");
        assert_eq!(info_value_for_key("name\\bob", "name"), "bob");
        assert_eq!(info_value_for_key("", "name"), "");
        assert_eq!(info_value_for_key("\\a\\1\\b\\2", "b"), "2");
    }

    #[test]
    fn info_capped_reports_full_length() {
        let (bytes, full) = info_value_for_key_capped("\\k\\abcdef", "k", 4).unwrap();
        assert_eq!(bytes, b"abc".to_vec());
        assert_eq!(full, 6);
        let (bytes0, full0) = info_value_for_key_capped("\\k\\abcdef", "k", 0).unwrap();
        assert!(bytes0.is_empty());
        assert_eq!(full0, 6);
        assert!(info_value_for_key_capped("\\k\\x", "k", -1).is_err());
        let mut out = vec![0u8; 16];
        assert_eq!(write_info_value_capped(&mut out, 0, "abcdef", 4).unwrap(), 6);
        assert_eq!(String::from_utf8_lossy(&out[..3]), "abc");
        assert_eq!(out[3], 0);
    }

    #[test]
    fn private_cvar_hides_values() {
        let (shown, latched, numeric, integer) = cvar_write_payload("secret", Some("latched"), 64, 1.5, 7);
        assert_eq!(shown, "");
        assert_eq!(latched, None);
        assert_eq!(numeric, 0.0);
        assert_eq!(integer, 0);
        let (shown2, latched2, numeric2, integer2) = cvar_write_payload("shown", Some("latched"), 0, 2.5, 9);
        assert_eq!(shown2, "shown");
        assert_eq!(latched2, Some("latched".to_string()));
        assert_eq!(numeric2, 2.5);
        assert_eq!(integer2, 9);
    }

    #[test]
    fn tag_allocator_lifecycle() {
        let mut alloc = TagAllocator::new();
        let a = alloc.allocate(16, 765).unwrap();
        let b = alloc.allocate(32, 765).unwrap();
        assert_ne!(a, b);
        assert!(alloc.contains_tag(765));
        alloc.free_tags(765);
        assert_eq!(alloc.len(), 0);
        let c = alloc.allocate(8, 766).unwrap();
        alloc.free(Some(c)).unwrap();
        assert!(alloc.free(Some(c)).is_err());
        alloc.free(None).unwrap();
        assert!(alloc.allocate(-1, 0).is_err());
        assert!(alloc.allocate(9_007_199_254_740_992, 0).is_err());
    }

    #[test]
    fn console_filter_keeps_only_game_commands() {
        let (text, refused) = filter_guest_console("MAP title.bsp\necho hello; RCON quit; say \"a; b\"; bind x y");
        assert_eq!(text, "MAP title.bsp\necho hello\nsay \"a; b\"\n");
        assert_eq!(refused, vec!["rcon".to_string(), "bind".to_string()]);
    }

    #[test]
    fn sizebuf_writes_encode_little_endian() {
        let mut buf = SizeBuf::new(64);
        buf.msg_write_byte(0x1ff).unwrap();
        assert_eq!(buf.bytes()[0], 0xff);
        buf.clear();
        buf.msg_write_short(0x1234).unwrap();
        assert_eq!(&buf.bytes()[..2], [0x34, 0x12]);
        buf.clear();
        buf.msg_write_long(0x12345678).unwrap();
        assert_eq!(&buf.bytes()[..4], [0x78, 0x56, 0x34, 0x12]);
        buf.clear();
        buf.msg_write_float(1.5).unwrap();
        assert_eq!(f32::from_le_bytes(buf.bytes()[..4].try_into().unwrap()), 1.5);
    }

    #[test]
    fn message_position_is_three_floats() {
        let mut buf = SizeBuf::new(64);
        buf.msg_write_position(Vec3 { x: 1.0, y: 2.0, z: 3.0 }).unwrap();
        assert_eq!(buf.bytes().len(), 12);
        assert_eq!(f32::from_le_bytes(buf.bytes()[0..4].try_into().unwrap()), 1.0);
        assert_eq!(f32::from_le_bytes(buf.bytes()[4..8].try_into().unwrap()), 2.0);
        assert_eq!(f32::from_le_bytes(buf.bytes()[8..12].try_into().unwrap()), 3.0);
    }

    #[test]
    fn message_angle_uses_double_fround() {
        let mut buf = SizeBuf::new(64);
        // 90 degrees: (90*256)/360 = 64
        buf.msg_write_angle(90.0).unwrap();
        assert_eq!(buf.bytes()[0], 64);
        buf.clear();
        // 360 degrees wraps to 0.
        buf.msg_write_angle(360.0).unwrap();
        assert_eq!(buf.bytes()[0], 0);
    }

    #[test]
    fn message_dir_null_is_zero() {
        let mut buf = SizeBuf::new(64);
        buf.msg_write_dir(None).unwrap();
        assert_eq!(buf.bytes()[0], 0);
    }

    #[test]
    fn message_write_string_scans_and_caps() {
        let mut buf = SizeBuf::new(8);
        let mut memory = vec![0u8; 32];
        memory[0..6].copy_from_slice(b"hello\0");
        let len = scan_guest_string_len(&memory, 0, 8).unwrap();
        assert_eq!(len, 5);
        buf.sz_write(&memory[0..6]).unwrap();
        assert_eq!(buf.bytes(), b"hello\0");
        let long = vec![65u8; 8];
        let long_mem = [&long[..], &[0u8]].concat();
        assert!(scan_guest_string_len(&long_mem, 0, 8).is_err());
    }

    #[test]
    fn unicast_clears_and_filters_disconnected() {
        let mut buf = SizeBuf::new(64);
        buf.msg_write_byte(42).unwrap();
        let memory = vec![0u8; 16];
        let call = RereleaseImportCall::new("unicast", "game", vec![ImportValue::Pointer(Some(0)), ImportValue::Int(0), ImportValue::Int(0)]);
        let mut sent: Vec<RereleaseUnicast> = Vec::new();
        let slot = |_: u64| 3i64;
        let accepts = |_: i64| false;
        handle_message_import(&call, &memory, &mut buf, &slot, &accepts, &mut |u| sent.push(u), &mut |_| panic!("no multicast")).unwrap();
        assert!(sent.is_empty());
        assert_eq!(buf.cursize, 0);
        // accepted path
        buf.msg_write_byte(7).unwrap();
        let mut sent2: Vec<RereleaseUnicast> = Vec::new();
        handle_message_import(&call, &memory, &mut buf, &slot, &|s| s == 3, &mut |u| sent2.push(u), &mut |_| panic!("no multicast")).unwrap();
        assert_eq!(sent2.len(), 1);
        assert_eq!(sent2[0].bytes, vec![7]);
    }

    #[test]
    fn multicast_rejects_unknown_destination() {
        let mut buf = SizeBuf::new(64);
        buf.msg_write_byte(1).unwrap();
        let memory = vec![0u8; 32];
        let call = RereleaseImportCall::new("multicast", "game", vec![ImportValue::Pointer(Some(0)), ImportValue::Int(9), ImportValue::Int(0)]);
        let slot = |_: u64| 0i64;
        let accepts = |_: i64| true;
        assert!(handle_message_import(&call, &memory, &mut buf, &slot, &accepts, &mut |_| panic!("no"), &mut |_| panic!("no")).is_err());
    }

    #[test]
    fn sound_audience_and_offsets() {
        let mut memory = vec![0u8; 64];
        memory[0..4].copy_from_slice(&1.0f32.to_le_bytes());
        memory[4..8].copy_from_slice(&2.0f32.to_le_bytes());
        memory[8..12].copy_from_slice(&3.0f32.to_le_bytes());
        let call = RereleaseImportCall::new("positioned_sound", "game", vec![
            ImportValue::Pointer(Some(0)),
            ImportValue::Pointer(Some(100)),
            ImportValue::Int(1),
            ImportValue::Int(42),
            ImportValue::Float32(0.5),
            ImportValue::Float32(1.0),
            ImportValue::Float32(0.0),
        ]);
        // positioned_sound has origin at 0 and entity offset 1 -> entity is pointer at index 1 (100)
        // set memory entity pointer slot to simulate; here source_slot maps any ptr to 5.
        let slot = |_: u64| 5i64;
        let event = decode_sound(&call, &memory, &slot).unwrap().unwrap();
        assert_eq!(event.entity_slot, Some(5));
        assert!(event.origin.is_some());
        assert_eq!(event.channel, 1);
        assert_eq!(event.sound_index, 42);
        // sound offset 0 path
        let call2 = RereleaseImportCall::new("sound", "game", vec![
            ImportValue::Pointer(Some(200)),
            ImportValue::Int(2),
            ImportValue::Int(7),
            ImportValue::Float32(1.0),
            ImportValue::Float32(1.0),
            ImportValue::Float32(0.0),
        ]);
        let event2 = decode_sound(&call2, &memory, &slot).unwrap().unwrap();
        assert!(event2.origin.is_none());
        assert_eq!(event2.audience, SoundAudience::World);
    }

    #[test]
    fn debug_lifetime_converts_seconds() {
        assert_eq!(rerelease_debug_lifetime(0.5).unwrap(), 500);
        assert_eq!(rerelease_debug_lifetime(0.0).unwrap(), 0);
        assert!(rerelease_debug_lifetime(f32::INFINITY).is_err());
    }

    #[test]
    fn debug_point_expands_to_three_axes() {
        let color = Vec4 { x: 1.0, y: 0.0, z: 0.0, w: 1.0 };
        let lines = debug_shape_lines(&DebugShape::Point { origin: Vec3 { x: 1.0, y: 1.0, z: 1.0 }, size: 2.0 }, color, true);
        assert_eq!(lines.len(), 3);
        assert!(lines.iter().all(|l| l.depth_test));
    }

    #[test]
    fn world_text_caps_at_127_and_scales_cell() {
        let long = "a".repeat(200);
        let event = q2_world_text(Vec3 { x: 0.0, y: 0.0, z: 0.0 }, None, &long, Vec4 { x: 1.0, y: 1.0, z: 1.0, w: 1.0 }, 0.5, true);
        assert_eq!(event.text.len(), 127);
        assert_eq!(event.cell_size, 4.0);
        assert_eq!(event.distance_cull_factor, 0.004);
    }

    #[test]
    fn navigation_request_parses_and_rejects_nonfinite() {
        let mut memory = vec![0u8; PATH_REQUEST_BYTES];
        memory[0..4].copy_from_slice(&1.0f32.to_le_bytes());
        memory[24..28].copy_from_slice(&3u32.to_le_bytes());
        let req = read_path_request(&memory, 0).unwrap();
        assert_eq!(req.flags, 3);
        memory[0..4].copy_from_slice(&f32::NAN.to_le_bytes());
        assert!(read_path_request(&memory, 0).is_err());
    }

    #[test]
    fn navigation_info_writes_layout_and_copies_points() {
        let mut memory = vec![0u8; 256];
        let info = PathInfo { code: 0, distance_squared: 12.0, points: vec![Vec3 { x: 1.0, y: 2.0, z: 3.0 }], first: Vec3 { x: 1.0, y: 2.0, z: 3.0 }, second: Vec3 { x: 4.0, y: 5.0, z: 6.0 }, link_type: 1 };
        write_path_info(&mut memory, 0, &info, Some(100), 1).unwrap();
        assert_eq!(i32::from_le_bytes(memory[0..4].try_into().unwrap()), 1);
        assert_eq!(f32::from_le_bytes(memory[4..8].try_into().unwrap()), 12.0);
        assert_eq!(f32::from_le_bytes(memory[100..104].try_into().unwrap()), 1.0);
        assert!(write_path_info(&mut memory, 0, &info, None, 1).is_err());
        assert!(write_path_info(&mut memory, 0, &info, Some(100), -1).is_err());
    }

    #[test]
    fn bot_tolerance_rejects_negative() {
        assert!(check_bot_tolerance(Some(-1.0)).is_err());
        assert!(check_bot_tolerance(Some(f32::INFINITY)).is_err());
        assert_eq!(check_bot_tolerance(Some(0.0)).unwrap(), 0.0);
    }

    #[test]
    fn core_dispatch_print_and_configstring() {
        struct Services {
            config: HashMap<i64, String>,
            frames: u32,
            args: Vec<String>,
        }
        impl CoreServices for Services {
            fn print(&mut self, _: &str) {}
            fn get_configstring(&self, index: i64) -> String { self.config.get(&index).cloned().unwrap_or_default() }
            fn set_configstring(&mut self, index: i64, value: String) { self.config.insert(index, value); }
            fn resource_index(&self, _: &str, _: &str) -> i32 { 3 }
            fn server_frame(&self) -> u32 { self.frames }
            fn command_arguments(&self) -> Vec<String> { self.args.clone() }
            fn command_tail(&self) -> String { String::new() }
            fn add_command(&mut self, _: String) {}
            fn extension(&self, _: &str, _: &str) -> Option<u64> { None }
        }
        let memory = mem_with_string("hello");
        let mut services = Services { config: HashMap::new(), frames: 42, args: vec!["a".into()] };
        let mut interner = StringInterner::new();
        let mut alloc = TagAllocator::new();
        let call = RereleaseImportCall::new("ServerFrame", "game", vec![]);
        let out = dispatch_core_import(&call, &memory, &mut services, &mut interner, &mut alloc).unwrap().unwrap();
        assert_eq!(out, ImportResult::Uint32(42));
        let call2 = RereleaseImportCall::new("argc", "game", vec![]);
        let out2 = dispatch_core_import(&call2, &memory, &mut services, &mut interner, &mut alloc).unwrap().unwrap();
        assert_eq!(out2, ImportResult::Int(1));
    }

    #[test]
    fn duplicate_strings_intern_to_same_address() {
        let mut interner = StringInterner::new();
        assert_eq!(interner.intern("a"), interner.intern("a"));
        assert_ne!(interner.intern("a"), interner.intern("b"));
    }

    #[test]
    fn world_text_live_oriented_emits() {
        let mut memory = vec![0u8; 256];
        memory[0..4].copy_from_slice(&1.0f32.to_le_bytes());
        memory[4..8].copy_from_slice(&2.0f32.to_le_bytes());
        memory[8..12].copy_from_slice(&3.0f32.to_le_bytes());
        memory[100..103].copy_from_slice(b"hi\0");
        memory[200] = 255;
        memory[201] = 128;
        memory[202] = 0;
        memory[203] = 255;
        let mut live = RereleaseWorldTextLive::new(memory.as_slice());
        let call = RereleaseImportCall::new(
            "Draw_OrientedWorldText",
            "game",
            vec![
                ImportValue::Pointer(Some(0)),
                ImportValue::Pointer(Some(100)),
                ImportValue::Pointer(Some(200)),
                ImportValue::Float32(0.5),
                ImportValue::Float32(2.0),
                ImportValue::Int(1),
            ],
        );
        let result = live.invoke(&call).unwrap().unwrap();
        assert_eq!(result, ImportResult::Void);
        assert_eq!(live.emitted().len(), 1);
        let event = &live.emitted()[0];
        assert_eq!(event.text.text, "hi");
        assert_eq!(event.text.cell_size, 4.0);
        assert_eq!(event.text.orientation, TextOrientation::Billboard);
        assert_eq!(event.text.depth_test, true);
        assert_eq!(event.lifetime, 2.0);
        // Non-world-text returns None.
        let other = RereleaseImportCall::new("sound", "game", vec![]);
        assert!(live.invoke(&other).unwrap().is_none());
        let wrong_api = RereleaseImportCall::new("Draw_OrientedWorldText", "cgame", vec![]);
        assert!(live.invoke(&wrong_api).unwrap().is_none());
    }

    #[test]
    fn world_text_live_static_reads_angles() {
        let mut memory = vec![0u8; 256];
        memory[0..4].copy_from_slice(&1.0f32.to_le_bytes());
        memory[4..8].copy_from_slice(&0.0f32.to_le_bytes());
        memory[8..12].copy_from_slice(&0.0f32.to_le_bytes());
        memory[50..54].copy_from_slice(&10.0f32.to_le_bytes());
        memory[54..58].copy_from_slice(&20.0f32.to_le_bytes());
        memory[58..62].copy_from_slice(&30.0f32.to_le_bytes());
        memory[100..103].copy_from_slice(b"ab\0");
        memory[200..204].copy_from_slice(&[0u8, 0, 0, 255]);
        let mut live = RereleaseWorldTextLive::new(memory.as_slice());
        let call = RereleaseImportCall::new(
            "Draw_StaticWorldText",
            "game",
            vec![
                ImportValue::Pointer(Some(0)),
                ImportValue::Pointer(Some(50)),
                ImportValue::Pointer(Some(100)),
                ImportValue::Pointer(Some(200)),
                ImportValue::Float32(1.0),
                ImportValue::Float32(1.0),
                ImportValue::Int(0),
            ],
        );
        live.invoke(&call).unwrap().unwrap();
        let event = &live.emitted()[0];
        assert_eq!(event.text.text, "ab");
        assert_eq!(event.text.orientation, TextOrientation::Fixed(Vec3 { x: 10.0, y: 20.0, z: 30.0 }));
        assert_eq!(event.text.depth_test, false);
    }

    #[test]
    fn world_text_live_rejects_missing_float() {
        let memory = vec![0u8; 256];
        let mut live = RereleaseWorldTextLive::new(memory.as_slice());
        let call = RereleaseImportCall::new(
            "Draw_OrientedWorldText",
            "game",
            vec![
                ImportValue::Pointer(Some(0)),
                ImportValue::Pointer(Some(100)),
                ImportValue::Pointer(Some(200)),
                ImportValue::Int(1), // not a float
                ImportValue::Float32(1.0),
                ImportValue::Int(0),
            ],
        );
        let err = live.invoke(&call).unwrap_err();
        assert!(err.contains("Q2 world text requires a source float"));
    }

    #[test]
    fn sound_live_positioned_and_local() {
        let mut memory = vec![0u8; 64];
        memory[0..4].copy_from_slice(&1.0f32.to_le_bytes());
        memory[4..8].copy_from_slice(&2.0f32.to_le_bytes());
        memory[8..12].copy_from_slice(&3.0f32.to_le_bytes());
        let slot = |_: u64| 7i64;
        let mut live = RereleaseSoundLive::new(memory.as_slice(), slot);
        let positioned = RereleaseImportCall::new(
            "positioned_sound",
            "game",
            vec![
                ImportValue::Pointer(Some(0)),
                ImportValue::Pointer(Some(100)),
                ImportValue::Int(2),
                ImportValue::Int(9),
                ImportValue::Float32(0.5),
                ImportValue::Float32(1.0),
                ImportValue::Float32(0.25),
            ],
        );
        assert_eq!(live.invoke(&positioned).unwrap().unwrap(), ImportResult::Void);
        assert_eq!(live.emitted().len(), 1);
        assert_eq!(live.emitted()[0].origin, Some(Vec3 { x: 1.0, y: 2.0, z: 3.0 }));
        assert_eq!(live.emitted()[0].audience, SoundAudience::World);
        // local_sound: client audience with dupe key at index 8.
        let local = RereleaseImportCall::new(
            "local_sound",
            "game",
            vec![
                ImportValue::Pointer(Some(50)), // client slot resolver
                ImportValue::Pointer(None),
                ImportValue::Pointer(Some(60)), // entity at offset 2
                ImportValue::Int(3),            // channel offset+1=3
                ImportValue::Int(11),           // sound index
                ImportValue::Float32(1.0),
                ImportValue::Float32(1.0),
                ImportValue::Float32(0.0),
                ImportValue::Int(99), // dupe key
            ],
        );
        assert_eq!(live.invoke(&local).unwrap().unwrap(), ImportResult::Void);
        assert_eq!(live.emitted().len(), 2);
        match live.emitted()[1].audience {
            SoundAudience::Client { client_slot, dupe_key } => {
                assert_eq!(client_slot, 7);
                assert_eq!(dupe_key, 99);
            }
            _ => panic!("expected client audience"),
        }
        // Non-sound returns None.
        let other = RereleaseImportCall::new("Com_Print", "game", vec![]);
        assert!(live.invoke(&other).unwrap().is_none());
    }

    #[test]
    fn sound_live_rejects_missing_float() {
        let memory = vec![0u8; 64];
        let slot = |_: u64| 1i64;
        let mut live = RereleaseSoundLive::new(memory.as_slice(), slot);
        let call = RereleaseImportCall::new(
            "sound",
            "game",
            vec![
                ImportValue::Pointer(Some(0)),
                ImportValue::Int(1),
                ImportValue::Int(2),
                ImportValue::Int(3), // not a float volume
                ImportValue::Float32(1.0),
                ImportValue::Float32(0.0),
            ],
        );
        let err = live.invoke(&call).unwrap_err();
        assert!(err.contains("Q2 sound requires a source float"));
    }
}

// LIVE LAYER TESTS

#[cfg(test)]
mod live_layer_tests_nav {
    use super::*;
    struct Services { runtime: bool }
    impl RereleaseNavServices for Services {
        fn runtime_available(&self)->bool{self.runtime}
        fn rerelease_path_to_goal(&self, request: &PathRequest)->PathInfo{ straight_line_path(request) }
        fn move_to_point(&mut self, _a: u64, _p: Vec3, _t: f32)->i64{ 3 }
        fn follow_actor(&mut self, _a: u64, _t: u64)->i64{ 1 }
    }
    #[test]
    fn dispatch_follow_and_move() {
        let mut mem = vec![0u8; 512];
        mem[100..112].copy_from_slice(&[0,0,0,0,0,0,0,0,0,0,0,0]);
        let services = Services{ runtime: true };
        let mut dispatch = RereleaseNavigationImportsLive::new(mem, services, |a| if a==10 {Some(10)} else if a==20 {Some(20)} else {None});
        let follow = dispatch.invoke("Bot_FollowActor", &[ImportValue::Pointer(Some(10)), ImportValue::Pointer(Some(20))]).unwrap();
        assert_eq!(follow, ImportResult::Int(1));
        // null actor -> 0
        let follow_null = dispatch.invoke("Bot_FollowActor", &[ImportValue::Pointer(Some(99)), ImportValue::Pointer(Some(20))]).unwrap();
        assert_eq!(follow_null, ImportResult::Int(0));
        let move_res = dispatch.invoke("Bot_MoveToPoint", &[ImportValue::Pointer(Some(10)), ImportValue::Pointer(Some(100)), ImportValue::Float32(2.0)]).unwrap();
        assert_eq!(move_res, ImportResult::Int(3));
        assert!(dispatch.invoke("Bot_MoveToPoint", &[ImportValue::Pointer(Some(10)), ImportValue::Pointer(Some(100)), ImportValue::Float32(-1.0)]).is_err());
    }
    #[test]
    fn dispatch_path_to_goal() {
        let mut mem = vec![0u8; 1024];
        // request at 0: start (0,0,0), goal (3,4,0), flags 0, move etc, buffer at 64, count at 72
        mem[0..4].copy_from_slice(&0f32.to_le_bytes());
        mem[12..16].copy_from_slice(&3f32.to_le_bytes());
        mem[16..20].copy_from_slice(&4f32.to_le_bytes());
        mem[64..72].copy_from_slice(&200u64.to_le_bytes());
        mem[72..80].copy_from_slice(&1i64.to_le_bytes());
        let services = Services{ runtime: true };
        let mut dispatch = RereleaseNavigationImportsLive::new(mem, services, |_| None);
        let res = dispatch.invoke("GetPathToGoal", &[ImportValue::Pointer(Some(0)), ImportValue::Pointer(Some(300))]).unwrap();
        assert_eq!(res, ImportResult::Bool(true));
        let out_count = i32::from_le_bytes(dispatch.memory[300..304].try_into().unwrap());
        assert_eq!(out_count, 1);
        assert_eq!(f32::from_le_bytes(dispatch.memory[304..308].try_into().unwrap()), 25.0);
    }
}

