// SPDX-License-Identifier: GPL-2.0-or-later
//! MSVC `std::ostream`/`std::istream`/`std::streambuf` guest streams.
//! Port of `src/guest/runtime/windows/msvc/streams.ts`
//! (`installMsvcStreams`, x64 only): ios_base field initialization,
//! streambuf get/put cursors, virtual dispatch helpers, and the
//! integer-insertion formatter.
//!
//! NEEDS-LIB-REGISTRATION: add `pub mod windows_msvc_streams;` to
//! `crates/quake-guest/src/lib.rs` next to `pub mod windows_crt;`.
//!
//! Guest addresses are `u64` flat-memory offsets. Virtual calls go
//! through a caller-provided `MsvcInvoker` (`host.invoke` in TS);
//! the real guest CPU runner stays cross-crate.

use quake_contracts::execution::{GuestCallResult, GuestCallValue};

use crate::windows_msvc_locale::MsvcLocale;

/// MSVC library for the stream services.
pub const MSVC_LIBRARY: &str = "msvcp140.dll";

/// `basic_streambuf<char>` mangled name (`streams.ts`).
pub const STREAMBUF: &str = "?$basic_streambuf@DU?$char_traits@D@std@@@std@@";
/// `basic_ios<char>` mangled name.
pub const IOS: &str = "?$basic_ios@DU?$char_traits@D@std@@@std@@";
/// `basic_ostream<char>` mangled name.
pub const OSTREAM: &str = "?$basic_ostream@DU?$char_traits@D@std@@@std@@";

/// `installMsvcStreams` runs on x64 only (`pointerBytes !== 8` No-op).
pub fn streams_supported(pointer_bytes: u8) -> bool {
    pointer_bytes == 8
}

/// Virtual `host.invoke` seam (`GuestCallRunner.invoke` in TS).
pub trait MsvcInvoker {
    fn virtual_call(
        &mut self,
        target: u64,
        arguments: &[GuestCallValue],
    ) -> Result<GuestCallResult, String>;
}

/// Extract an integer result (`resultInteger` in `streams.ts`).
pub fn result_integer(result: &GuestCallResult) -> Result<i64, String> {
    match result {
        GuestCallResult::Value(GuestCallValue::Int32(value)) => Ok(*value as i64),
        GuestCallResult::Value(GuestCallValue::Uint32(value)) => Ok(*value as i64),
        GuestCallResult::Value(GuestCallValue::Int64(value)) => Ok(*value),
        GuestCallResult::Value(GuestCallValue::Uint64(value)) => Ok(*value as i64),
        _ => Err("MSVC integer result required".to_string()),
    }
}

/// `MsvcStreams` flat-memory stream state.
pub struct MsvcStreams {
    memory: Vec<u8>,
    pub locale: MsvcLocale,
    /// Read-only vtable ranges (`protect` in TS).
    protected: Vec<(u64, usize)>,
    /// Live allocations (`host.allocate` / `host.free`).
    live: std::collections::HashMap<u64, usize>,
}

impl MsvcStreams {
    /// Bind streams with a fresh MSVC locale.
    pub fn new(thread_id: u32) -> Result<Self, String> {
        Ok(Self {
            memory: Vec::new(),
            locale: MsvcLocale::new(thread_id)?,
            protected: Vec::new(),
            live: std::collections::HashMap::new(),
        })
    }

    /// Raw memory borrow.
    pub fn memory(&self) -> &[u8] {
        &self.memory
    }

    fn ensure(&mut self, address: u64, size: usize) -> Result<(), String> {
        let start = address as usize;
        let end = start
            .checked_add(size)
            .ok_or_else(|| "MSVC guest range overflows".to_string())?;
        if end > self.memory.len() {
            self.memory.resize(end, 0);
        }
        Ok(())
    }

    fn check_range(&self, address: u64, size: usize) -> Result<(), String> {
        let start = address as usize;
        if start
            .checked_add(size)
            .is_none_or(|end| end > self.memory.len())
        {
            return Err(format!("guest range {start}+{size} is out of range"));
        }
        Ok(())
    }

    /// `host.allocate` (size cap `0x10000000`).
    pub fn allocate(&mut self, size: usize) -> Result<u64, String> {
        if size > 0x1000_0000 {
            return Err("MSVC allocation failed".to_string());
        }
        let actual = size.max(1);
        let base = self.memory.len() as u64;
        self.memory.resize((base + actual as u64) as usize, 0);
        self.live.insert(base, actual);
        Ok(base)
    }

    /// `host.free`: `None` is a no-op success; unknown blocks fail.
    pub fn free(&mut self, address: Option<u64>) -> Result<(), String> {
        let Some(address) = address else {
            return Ok(());
        };
        if self.live.remove(&address).is_none() {
            return Err("MSVC free of invalid guest allocation".to_string());
        }
        Ok(())
    }

    pub fn read_u32(&self, address: u64) -> Result<u32, String> {
        self.check_range(address, 4)?;
        let at = address as usize;
        Ok(u32::from_le_bytes(
            self.memory[at..at + 4].try_into().unwrap(),
        ))
    }

    pub fn read_i32(&self, address: u64) -> Result<i32, String> {
        Ok(self.read_u32(address)? as i32)
    }

    pub fn read_u64(&self, address: u64) -> Result<u64, String> {
        self.check_range(address, 8)?;
        let at = address as usize;
        Ok(u64::from_le_bytes(
            self.memory[at..at + 8].try_into().unwrap(),
        ))
    }

    pub fn read_i64(&self, address: u64) -> Result<i64, String> {
        Ok(self.read_u64(address)? as i64)
    }

    pub fn write_u32(&mut self, address: u64, value: u32) -> Result<(), String> {
        self.ensure(address, 4)?;
        let at = address as usize;
        self.memory[at..at + 4].copy_from_slice(&value.to_le_bytes());
        Ok(())
    }

    pub fn write_i32(&mut self, address: u64, value: i32) -> Result<(), String> {
        self.write_u32(address, value as u32)
    }

    pub fn write_u64(&mut self, address: u64, value: u64) -> Result<(), String> {
        self.ensure(address, 8)?;
        let at = address as usize;
        self.memory[at..at + 8].copy_from_slice(&value.to_le_bytes());
        Ok(())
    }

    pub fn write_i64(&mut self, address: u64, value: i64) -> Result<(), String> {
        self.write_u64(address, value as u64)
    }

    pub fn read_pointer(&self, address: u64) -> Result<u64, String> {
        self.read_u64(address)
    }

    pub fn write_pointer(&mut self, address: u64, value: u64) -> Result<(), String> {
        self.write_u64(address, value)
    }

    /// `readUint8` / `writeUint8`.
    pub fn read_u8(&self, address: u64) -> Result<u8, String> {
        self.check_range(address, 1)?;
        Ok(self.memory[address as usize])
    }

    pub fn write_u8(&mut self, address: u64, value: u8) -> Result<(), String> {
        self.ensure(address, 1)?;
        self.memory[address as usize] = value;
        Ok(())
    }

    pub fn write_bytes(&mut self, object: u64, length: usize) -> Result<(), String> {
        self.ensure(object, length)?;
        let at = object as usize;
        for slot in self.memory[at..at + length].iter_mut() {
            *slot = 0;
        }
        Ok(())
    }

    /// Build a read-only vtable from named methods.
    pub fn vtable(
        &mut self,
        names: &[&str],
        resolver: &dyn Fn(&str) -> Option<u64>,
    ) -> Result<u64, String> {
        let table = self.allocate(names.len() * 8)?;
        for (index, name) in names.iter().enumerate() {
            let target = resolver(name).ok_or_else(|| format!("Missing MSVC method {name}"))?;
            self.write_pointer(table + (index as u64) * 8, target)?;
        }
        self.protect(table, names.len() * 8);
        Ok(table)
    }

    fn protect(&mut self, address: u64, length: usize) {
        self.protected.push((address, length));
    }
}

impl MsvcStreams {
    /// `virtualIos(object)`: `object + *(i32)(*(ptr)object + 4)`.
    pub fn virtual_ios(&self, object: u64) -> Result<u64, String> {
        let vtable = self.read_pointer(object)?;
        let displacement = self.read_i32(vtable + 4)?;
        Ok(object.wrapping_add(displacement as u64))
    }

    /// `virtual(context, object, slot, ...)`: `object`'s vtable slot.
    pub fn virtual_at(&self, object: u64, slot: usize) -> Result<u64, String> {
        let vtable = self.read_pointer(object)?;
        self.read_pointer(vtable + (slot as u64) * 8)
    }

    /// `setstate`: OR the new bits into state (+badbit when buffer
    /// is null), mask `0x17`, fail when `state & exceptions`.
    pub fn set_state(
        &mut self,
        object: u64,
        state: u32,
        buffer_present: bool,
    ) -> Result<(), String> {
        let value =
            (self.read_i32(object + 16)? as u32 | state | if buffer_present { 0 } else { 4 })
                & 0x17;
        self.write_i32(object + 16, value as i32)?;
        if value & (self.read_i32(object + 20)? as u32) != 0 {
            return Err(format!(
                "Unsupported Windows guest import {MSVC_LIBRARY}!ios_base::failure: stream exception requires guest C++ exception dispatch"
            ));
        }
        Ok(())
    }

    /// `initialize` / ctor tail (`initialize(object, buffer)`).
    pub fn initialize_ios(&mut self, base: u64, buffer: Option<u64>) -> Result<(), String> {
        let locale = self.locale.create()?;
        self.write_u64(base + 8, 0)?;
        self.write_i32(base + 16, if buffer.is_none() { 4 } else { 0 })?;
        self.write_i32(base + 20, 0)?;
        self.write_i32(base + 24, 0x201)?;
        self.write_i64(base + 32, 6)?;
        self.write_i64(base + 40, 0)?;
        self.write_pointer(base + 48, 0)?;
        self.write_pointer(base + 56, 0)?;
        self.write_pointer(base + 64, locale)?;
        self.write_pointer(base + 72, buffer.unwrap_or(0))?;
        self.write_pointer(base + 80, 0)?;
        self.write_u8(base + 88, 32)?;
        Ok(())
    }

    /// Construct a 96-byte `basic_ios` (`??0basic_ios...IEAA@XZ`).
    pub fn construct_ios(&mut self, object: u64, ios_table: u64) -> Result<(), String> {
        self.write_bytes(object, 96)?;
        self.write_pointer(object, ios_table)
    }

    /// Integer insertion formatter (ostream `operator<<` bodies).
    pub fn format_integer(
        &self,
        flags: i32,
        width: i64,
        fill: u8,
        value: i64,
        _bits: u32,
    ) -> Result<String, String> {
        if width > 0x100_0000 {
            return Err("MSVC numeric field exceeds limit".to_string());
        }
        let flags = flags as u32;
        let basefield = flags & 0xe00;
        let radix = if basefield == 0x400 {
            8
        } else if basefield == 0x800 {
            16
        } else {
            10
        };
        let mut digits = format_radix(value.unsigned_abs(), radix);
        let mut prefix = if value < 0 && radix == 10 {
            "-".to_string()
        } else if radix == 10 && (flags & 0x20) != 0 {
            "+".to_string()
        } else {
            String::new()
        };
        if radix != 10 && value != 0 && (flags & 8) != 0 {
            prefix = if radix == 16 {
                "0x".to_string()
            } else {
                "0".to_string()
            };
        }
        if (flags & 4) != 0 {
            digits = digits.to_uppercase();
            prefix = prefix.to_uppercase();
        }
        let fill_count = (width as usize).saturating_sub(prefix.len() + digits.len());
        let padding = std::iter::repeat_n(fill as char, fill_count).collect::<String>();
        let adjustment = flags & 0x1c0;
        Ok(if adjustment == 0x40 {
            format!("{prefix}{digits}{padding}")
        } else if adjustment == 0x100 {
            format!("{prefix}{padding}{digits}")
        } else {
            format!("{padding}{prefix}{digits}")
        })
    }
}

fn format_radix(mut value: u64, radix: u32) -> String {
    if value == 0 {
        return "0".to_string();
    }
    let mut digits = String::new();
    while value > 0 {
        let digit = (value % radix as u64) as u32;
        digits.push(std::char::from_digit(digit, radix).unwrap_or('0'));
        value /= radix as u64;
    }
    digits.chars().rev().collect()
}

impl MsvcStreams {
    /// Base `streambuf` constructor: vtable + cursor slots.
    pub fn construct_streambuf(&mut self, object: u64, buffer_table: u64) -> Result<(), String> {
        self.write_bytes(object, 104)?;
        self.write_pointer(object, buffer_table)?;
        for (slot, target) in [
            (24u64, 8u64),
            (32, 16),
            (56, 40),
            (64, 48),
            (80, 72),
            (88, 76),
        ] {
            self.write_pointer(object + slot, object + target)?;
        }
        let locale = self.locale.create()?;
        self.write_pointer(object + 96, locale)
    }

    /// `field(object, offset)`: `*(ptr)(object + offset)` target.
    fn field(&self, object: u64, offset: u64) -> Result<u64, String> {
        self.read_pointer(object + offset)
    }

    /// `available(object, input)`: bytes between cursor and end.
    pub fn available(&self, object: u64, input: bool) -> Result<i32, String> {
        let end = self.field(object, if input { 56 } else { 64 })?;
        if end == 0 {
            return Ok(0);
        }
        let count_address = self.field(object, if input { 80 } else { 88 })?;
        self.read_i32(count_address)
    }

    /// `sputc` / `get` byte path over cursor slots.
    /// Returns the byte, or -1 to signal the virtual fallback.
    pub fn put_byte(&mut self, object: u64, character: u8) -> Result<i32, String> {
        if self.available(object, false)? > 0 {
            let next_slot = self.field(object, 64)?;
            let next = self.read_pointer(next_slot)?;
            self.write_u8(next, character)?;
            self.write_pointer(next_slot, next + 1)?;
            let count_address = self.field(object, 88)?;
            let count = self.read_i32(count_address)?;
            self.write_i32(count_address, count - 1)?;
            Ok(character as i32)
        } else {
            Ok(-1)
        }
    }

    /// `uflow` byte path: virtual underflow is the caller (`virtual_at`
    /// slot 6); this is the cursor fast path.
    pub fn get_byte(&mut self, object: u64, consume: bool) -> Result<i32, String> {
        if self.available(object, true)? > 0 {
            if consume {
                let next_slot = self.field(object, 56)?;
                let next = self.read_pointer(next_slot)?;
                self.write_pointer(next_slot, next + 1)?;
                let count_address = self.field(object, 80)?;
                let count = self.read_i32(count_address)?;
                self.write_i32(count_address, count - 1)?;
                Ok(self.read_u8(next)? as i32)
            } else {
                let cursor = self.field(object, 56)?;
                Ok(self.read_u8(cursor)? as i32)
            }
        } else {
            Ok(-1)
        }
    }

    /// `xsputn` fast path: buffered prefix copy count.
    pub fn buffered_put(&mut self, object: u64, length: usize) -> Result<usize, String> {
        let amount = (self.available(object, false)? as usize).min(length);
        if amount == 0 {
            return Ok(0);
        }
        let next_slot = self.field(object, 64)?;
        let next = self.read_pointer(next_slot)?;
        self.write_pointer(next_slot, next + (amount as u64))?;
        let count_address = self.field(object, 88)?;
        let count = self.read_i32(count_address)?;
        self.write_i32(count_address, count - (amount as i32))?;
        Ok(amount)
    }
}
