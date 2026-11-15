// SPDX-License-Identifier: GPL-2.0-or-later
//! x87 register stack mechanics (tags, control/status words, environment).
//! Port of the register primitives in `src/guest/floating-point/x87.ts`;
//! opcode dispatch itself is not ported.

use quake_foundation::biguint::BigUint;

use crate::floating::{
    decode_binary, encode_binary, indefinite, read_bits, write_bits, BinaryFormat, BinaryValue,
    BINARY80, FLAG_OVERFLOW, FLAG_PRECISION, FLAG_UNDERFLOW,
};

pub const FLAG_INVALID: u8 = 1;

/// Memory-access kind of a fault (`read | write | execute`, as in
/// `GuestMemoryFault.access`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Access {
    Read,
    Write,
    Execute,
}

impl Access {
    pub fn name(self) -> &'static str {
        match self {
            Self::Read => "read",
            Self::Write => "write",
            Self::Execute => "execute",
        }
    }
}

/// `GuestMemoryFault` details. Engine memory operations expose the attempted
/// absolute address and length so interpreter stops can be byte-exact
/// (`read at 0x0 (4 bytes): null guest address` etc.).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MemoryFaultInfo {
    pub access: Access,
    pub address: u64,
    pub byte_length: u64,
    /// `"null guest address"` or `"range includes unmapped bytes"`.
    pub reason: &'static str,
}

impl MemoryFaultInfo {
    pub fn unmapped(access: Access, address: u64, byte_length: u64) -> Self {
        Self {
            access,
            address,
            byte_length,
            reason: "range includes unmapped bytes",
        }
    }

    pub fn null(access: Access, byte_length: u64) -> Self {
        Self {
            access,
            address: 0,
            byte_length,
            reason: "null guest address",
        }
    }

    /// The `GuestMemoryFault` message (without the module-id prefix).
    pub fn detail(&self) -> String {
        format!(
            "{} at {:#x} ({} bytes): {}",
            self.access.name(),
            self.address,
            self.byte_length,
            self.reason
        )
    }
}

/// `NumericFault`-style errors from x87 register ops.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum X87Error {
    /// Deferred unmasked x87 exception (raised when masking misses).
    DeferredException,
    /// Reserved precision-control encoding (PC=1).
    UnsupportedPrecisionControl,
    /// `UnsupportedX87`: reserved/unknown encoding (mapped to "unsupported").
    Unsupported,
    /// `NumericFault(16)`: unmasked pending x87 exception (mapped by callers).
    PendingException,
    /// `GuestMemoryFault`: unmapped memory range (propagates to the driver).
    MemoryFault(MemoryFaultInfo),
    /// Bad environment byte length.
    BadEnvironmentLength,
}

impl std::fmt::Display for X87Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::DeferredException => write!(f, "Pending x87 floating-point exception"),
            Self::UnsupportedPrecisionControl => {
                write!(f, "Reserved x87 precision-control encoding")
            }
            Self::PendingException => write!(f, "Pending x87 floating-point exception"),
            Self::MemoryFault(info) => write!(
                f,
                "Guest memory fault at {:#x} ({} bytes): {}",
                info.address, info.byte_length, info.reason
            ),
            Self::Unsupported => write!(f, "Unsupported x87 encoding"),
            Self::BadEnvironmentLength => write!(f, "Bad x87 environment length"),
        }
    }
}

impl std::error::Error for X87Error {}

/// Minimal memory surface for x87 memory operands (the `MappedGuestMemory`
/// subset used by `x87.ts`: checked `copy`/`copyInto`/`write`).
pub trait X87Memory {
    /// Checked read of `byte_length` bytes at `address`.
    fn copy(&self, address: u64, byte_length: usize) -> Result<Vec<u8>, X87Error>;
    /// Checked read of `destination.len()` bytes into `destination`.
    fn copy_into(&self, address: u64, destination: &mut [u8]) -> Result<(), X87Error>;
    /// Checked write of `bytes` at `address`.
    fn write(&mut self, address: u64, bytes: &[u8]) -> Result<(), X87Error>;

    /// Whether this memory is a managed `SparseGuestMemory` (created via
    /// `createManaged`). Only the raw-SSE engine's scalar fast path cares.
    /// Managed backing stores use the scalar path for sub-16-byte moves;
    /// other implementations use the bulk-copy path (byte-identical).
    fn is_managed(&self) -> bool {
        true
    }
}

/// `GuestX87State`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct X87State {
    pub registers: [u8; 80],
    pub control_word: u16,
    pub status_word: u16,
    pub tag_word: u16,
    pub last_opcode: u16,
    pub instruction_pointer: u64,
    pub data_pointer: u64,
    pub instruction_selector: u16,
    pub data_selector: u16,
}

impl Default for X87State {
    fn default() -> Self {
        let mut state = Self {
            registers: [0; 80],
            control_word: 0,
            status_word: 0,
            tag_word: 0xffff,
            last_opcode: 0,
            instruction_pointer: 0,
            data_pointer: 0,
            instruction_selector: 0,
            data_selector: 0,
        };
        state.control_word = 0x37f;
        state
    }
}

pub(crate) fn top(state: &X87State) -> usize {
    ((state.status_word >> 11) & 7) as usize
}

pub(crate) fn physical(state: &X87State, index: usize) -> usize {
    (top(state) + index) & 7
}

pub(crate) fn tag(state: &X87State, slot: usize) -> u16 {
    (state.tag_word >> (slot * 2)) & 3
}

pub(crate) fn set_tag(state: &mut X87State, slot: usize, value: u16) {
    state.tag_word &= !(3 << (slot * 2));
    state.tag_word |= (value & 3) << (slot * 2);
}

pub(crate) fn set_top(state: &mut X87State, value: usize) {
    state.status_word &= !0x3800;
    state.status_word |= ((value & 7) as u16) << 11;
}

/// `raise`: merge result flags into the status word; `Err` on deferred faults.
pub(crate) fn raise(
    state: &mut X87State,
    flags: u8,
    rounded_up: bool,
    register_wrapped: bool,
) -> Result<(), X87Error> {
    state.status_word &= !0x200;
    if rounded_up {
        state.status_word |= 0x200;
    }
    state.status_word |= flags as u16;
    let unmasked = (flags as u16) & !(state.control_word) & 63;
    if unmasked != 0 {
        state.status_word |= 0x8080;
        let mut deferred_flags = FLAG_PRECISION as u16;
        if register_wrapped {
            deferred_flags |= FLAG_OVERFLOW as u16 | FLAG_UNDERFLOW as u16;
        }
        if (unmasked & !deferred_flags) != 0 {
            return Err(X87Error::DeferredException);
        }
    }
    Ok(())
}

pub(crate) fn stack_fault(state: &mut X87State, overflowed: bool) -> Result<(), X87Error> {
    raise(state, FLAG_INVALID | 64, overflowed, false)
}

/// `readX87Register`.
pub fn read_x87_register(state: &mut X87State, index: usize) -> Result<BinaryValue, X87Error> {
    let slot = physical(state, index);
    if tag(state, slot) == 3 {
        stack_fault(state, false)?;
        return Ok(indefinite());
    }
    Ok(decode_binary(
        &read_bits(&state.registers[slot * 10..slot * 10 + 10]),
        80,
    ))
}

/// `writeX87Register`.
pub fn write_x87_register(
    state: &mut X87State,
    index: usize,
    value: &BinaryValue,
) -> Result<(), X87Error> {
    let slot = physical(state, index);
    let bytes = write_bits(&encode_binary(value, 80), 10);
    state.registers[slot * 10..slot * 10 + 10].copy_from_slice(&bytes);
    let new_tag = match value {
        BinaryValue::Finite {
            coefficient,
            denormal,
            ..
        } if coefficient.is_zero() => 1,
        BinaryValue::Finite { denormal, .. } if *denormal => 2,
        BinaryValue::Finite { .. } => 0,
        _ => 2,
    };
    set_tag(state, slot, new_tag);
    Ok(())
}

/// Raw bit read (`rawRegister`); deferred fault returns indefinite.
pub fn read_raw_register(state: &mut X87State, index: usize) -> Result<BigUint, X87Error> {
    let slot = physical(state, index);
    if tag(state, slot) == 3 {
        stack_fault(state, false)?;
        return Ok(encode_binary(&indefinite(), 80));
    }
    Ok(read_bits(&state.registers[slot * 10..slot * 10 + 10]))
}

/// Raw bit write (`writeRawRegister`).
pub fn write_raw_register(
    state: &mut X87State,
    index: usize,
    bits: &BigUint,
) -> Result<(), X87Error> {
    let value = decode_binary(bits, 80);
    write_x87_register(state, index, &value)?;
    let slot = physical(state, index);
    let bytes = write_bits(bits, 10);
    state.registers[slot * 10..slot * 10 + 10].copy_from_slice(&bytes);
    if matches!(value, BinaryValue::Finite { .. }) && encode_binary_hi(bits) {
        set_tag(state, slot, 2);
    }
    Ok(())
}

fn encode_binary_hi(bits: &BigUint) -> bool {
    // `(bits & 0x7fff_f000...) === 0 && (bits & (2^64-1)) !== 0`: exponent field
    // zero but mantissa nonzero marks a denormal pseudo-tag.
    let high = bits.shr(64).low_u64();
    (high & 0x7fff) == 0 && bits.low_u64() != 0
}

#[allow(dead_code)]
pub(crate) fn push_raw(state: &mut X87State, bits: &BigUint) -> Result<(), X87Error> {
    let next = (top(state) + 7) & 7;
    let mut bits = bits.clone();
    if tag(state, next) != 3 {
        stack_fault(state, true)?;
        bits = encode_binary(&indefinite(), 80);
    } else {
        state.status_word &= !0x200;
    }
    set_top(state, next);
    write_raw_register(state, 0, &bits)
}

/// `pushX87`.
pub fn push_x87(state: &mut X87State, value: &BinaryValue) -> Result<(), X87Error> {
    let next = (top(state) + 7) & 7;
    let mut value = value.clone();
    if tag(state, next) != 3 {
        stack_fault(state, true)?;
        value = indefinite();
    } else {
        state.status_word &= !0x200;
    }
    set_top(state, next);
    write_x87_register(state, 0, &value)
}

/// `popX87`.
pub fn pop_x87(state: &mut X87State) {
    let top = top(state);
    set_tag(state, top, 3);
    set_top(state, (top + 1) & 7);
}

/// `initializeX87`.
pub fn initialize_x87(state: &mut X87State) {
    state.control_word = 0x37f;
    state.status_word = 0;
    state.tag_word = 0xffff;
    state.last_opcode = 0;
    state.instruction_pointer = 0;
    state.data_pointer = 0;
    state.instruction_selector = 0;
    state.data_selector = 0;
}

/// `controlMemory` environment loaders/stores (Fxt, Fld, Fst, Fsv, Frst 32/28).
pub fn environment_bytes(state: &X87State, width: u32) -> Vec<u8> {
    if width == 16 {
        let mut bytes = vec![0u8; 14];
        put_u16(&mut bytes, 0, state.control_word);
        put_u16(&mut bytes, 2, state.status_word);
        put_u16(&mut bytes, 4, state.tag_word);
        put_u16(&mut bytes, 6, state.instruction_pointer as u16);
        put_u16(&mut bytes, 8, state.instruction_selector);
        put_u16(&mut bytes, 10, state.data_pointer as u16);
        put_u16(&mut bytes, 12, state.data_selector);
        bytes
    } else {
        let mut bytes = vec![0u8; 28];
        put_u16(&mut bytes, 0, state.control_word);
        put_u16(&mut bytes, 4, state.status_word);
        put_u16(&mut bytes, 8, state.tag_word);
        put_u32(&mut bytes, 12, state.instruction_pointer as u32);
        put_u16(&mut bytes, 16, state.instruction_selector);
        put_u16(&mut bytes, 18, state.last_opcode);
        put_u32(&mut bytes, 20, state.data_pointer as u32);
        put_u16(&mut bytes, 24, state.data_selector);
        bytes
    }
}

/// Restore from `environment_bytes`.
pub fn restore_environment(state: &mut X87State, bytes: &[u8], width: u32) -> Result<(), X87Error> {
    let short = width == 16;
    if bytes.len() < if short { 14 } else { 28 } {
        return Err(X87Error::BadEnvironmentLength);
    }
    state.control_word = get_u16(bytes, 0);
    state.status_word = get_u16(bytes, if short { 2 } else { 4 });
    state.tag_word = get_u16(bytes, if short { 4 } else { 8 });
    state.instruction_pointer = if short {
        get_u16(bytes, 6) as u64
    } else {
        get_u32(bytes, 12) as u64
    };
    state.instruction_selector = get_u16(bytes, if short { 8 } else { 16 });
    state.data_pointer = if short {
        get_u16(bytes, 10) as u64
    } else {
        get_u32(bytes, 20) as u64
    };
    state.data_selector = get_u16(bytes, if short { 12 } else { 24 });
    state.last_opcode = if short { 0 } else { get_u16(bytes, 18) & 0x7ff };
    if (state.status_word & !state.control_word & 63) != 0 {
        state.status_word |= 0x8080;
    } else {
        state.status_word &= !0x8080;
    }
    Ok(())
}

fn put_u16(bytes: &mut [u8], offset: usize, value: u16) {
    bytes[offset..offset + 2].copy_from_slice(&value.to_le_bytes());
}

fn get_u16(bytes: &[u8], offset: usize) -> u16 {
    u16::from_le_bytes([bytes[offset], bytes[offset + 1]])
}

fn put_u32(bytes: &mut [u8], offset: usize, value: u32) {
    bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
}

fn get_u32(bytes: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes([
        bytes[offset],
        bytes[offset + 1],
        bytes[offset + 2],
        bytes[offset + 3],
    ])
}

/// Precision-control format (`resultFormat`).
pub fn result_format(state: &X87State) -> Result<BinaryFormat, X87Error> {
    let pc = (state.control_word >> 8) & 3;
    if pc == 1 {
        return Err(X87Error::UnsupportedPrecisionControl);
    }
    Ok(BinaryFormat {
        precision: [24, 24, 53, 64][pc as usize],
        ..BINARY80
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::floating::from_integer;

    fn top_of(state: &X87State) -> u16 {
        (state.status_word >> 11) & 7
    }

    #[test]
    fn init_defaults() {
        let mut state = X87State::default();
        initialize_x87(&mut state);
        assert_eq!(state.control_word, 0x37f);
        assert_eq!(state.status_word, 0);
        assert_eq!(state.tag_word, 0xffff);
        assert_eq!(state.registers, [0u8; 80]);
    }

    #[test]
    fn push_pop_evolution_matches_oracle() {
        let mut state = X87State::default();
        initialize_x87(&mut state);
        push_x87(&mut state, &from_integer(1)).unwrap();
        assert_eq!(state.tag_word, 0x3fff);
        assert_eq!(top_of(&state), 7);
        push_x87(&mut state, &from_integer(2)).unwrap();
        assert_eq!(top_of(&state), 6);
        // ST0 now holds 2.0 (slot 6 file bytes = 00000000000000800040).
        assert_eq!(hex_slice(&state.registers[60..70]), "00000000000000800040");
        pop_x87(&mut state);
        assert_eq!(top_of(&state), 7);
        push_x87(&mut state, &from_integer(3)).unwrap();
        assert_eq!(top_of(&state), 6);
    }

    #[test]
    fn register_writes_match_oracle() {
        for (value, want_tag, want_bytes) in [
            (from_integer(1), 0u16, "0000000000000080ff3f"),
            (from_integer(0), 1, "00000000000000000000"),
            (from_integer(-5), 0, "00000000000000a001c0"),
            (crate::floating::indefinite(), 2, "00000000000000c0ffff"),
        ] {
            let mut state = X87State::default();
            initialize_x87(&mut state);
            write_x87_register(&mut state, 0, &value).unwrap();
            assert_eq!(state.tag_word, 0xfffc | want_tag, "tag for {value:?}");
            assert_eq!(
                hex_slice(&state.registers[0..10]),
                want_bytes,
                "bytes for {value:?}"
            );
        }
    }

    #[test]
    fn read_empty_slot_faults() {
        // tag 0xffff → all empty; masked invalid → indefinite, no deferred fault.
        let mut state = X87State::default();
        initialize_x87(&mut state);
        let value = read_x87_register(&mut state, 0).unwrap();
        assert_eq!(value, crate::floating::indefinite());
    }

    #[test]
    fn environment_layouts() {
        let state = X87State {
            control_word: 0x1234,
            status_word: 0x5678,
            tag_word: 0x9abc,
            instruction_pointer: 0xdeadbeef,
            instruction_selector: 0xf00d,
            last_opcode: 0x123,
            data_pointer: 0xcafebabe,
            data_selector: 0x0bad,
            ..X87State::default()
        };
        // 28-byte: ctrl@0, status@4, tag@8, ip@12, isel@16, last@18, dp@20, dsel@24.
        assert_eq!(
            hex_slice(&environment_bytes(&state, 32)),
            "3412000078560000bc9a0000efbeadde0df02301bebafecaad0b0000"
        );
        // 14-byte: ctrl@0, status@2, tag@4, ip16@6, isel@8, dp16@10, dsel@12.
        assert_eq!(
            hex_slice(&environment_bytes(&state, 16)),
            "34127856bc9aefbe0df0bebaad0b"
        );
        let bytes = environment_bytes(&state, 32);
        let mut restored = X87State::default();
        restore_environment(&mut restored, &bytes, 32).unwrap();
        assert_eq!(restored.control_word, 0x1234);
        // status 0x5678 unmasks against control 0x1234, so the status
        // exception flags are latched likewise (TS restore rule).
        assert_eq!(restored.status_word, 0x5678 | 0x8080);
        assert_eq!(restored.tag_word, 0x9abc);
        assert_eq!(restored.instruction_pointer, 0xdeadbeef);
        assert_eq!(restored.data_pointer, 0xcafebabe);
        assert_eq!(restored.instruction_selector, 0xf00d);
        assert_eq!(restored.last_opcode, 0x123 & 0x7ff);
        assert_eq!(restored.data_selector, 0x0bad);
        // Status-exception latch mirrors unmasked bits.
        let mut latched = X87State::default();
        let raw = X87State {
            status_word: 1,
            ..state.clone()
        };
        let bytes2 = environment_bytes(&raw, 32);
        restore_environment(&mut latched, &bytes2, 32).unwrap();
        assert_eq!(latched.status_word & 0x8080, 0x8080);
    }

    fn hex_slice(bytes: &[u8]) -> String {
        bytes.iter().map(|byte| format!("{byte:02x}")).collect()
    }
}
