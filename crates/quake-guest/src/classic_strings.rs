// SPDX-License-Identifier: GPL-2.0-or-later
//! Classic guest string records.
//! Port of `src/compat/q2/classic/records.ts` (pure core) and
//! `nativeAllocationBytes` from `src/guest/runtime/common/memory.ts`.
//! Address-based memory reads/writes stay host-bound.

use quake_contracts::execution::{GuestAddress, GuestCallValue};

/// `nativeAllocationBytes`: 4 KiB page-rounded allocation size.
pub fn native_allocation_bytes(logical_bytes: usize) -> Result<usize, String> {
    if logical_bytes > usize::MAX - 4095 {
        return Err("Invalid native allocation size".to_string());
    }
    Ok((logical_bytes.div_ceil(4096) * 4096).max(4096))
}

/// `fitClassicUserinfo`: NUL-terminate, cap at `capacity - 1`, map
/// non-Latin-1 chars to `?`.
pub fn fit_classic_userinfo(text: &str, capacity: usize) -> String {
    let end = text.find('\0').unwrap_or(text.len());
    let terminated = &text[..end];
    let cap = capacity.saturating_sub(1);
    terminated
        .chars()
        .take(cap)
        .map(|ch| if (ch as u32) > 0xff { '?' } else { ch })
        .collect()
}

/// `classicPointer` in `src/compat/q2/classic/host.ts`.
pub fn classic_pointer(
    arguments: &[GuestCallValue],
    index: usize,
) -> Result<Option<GuestAddress>, String> {
    match arguments.get(index) {
        Some(GuestCallValue::Pointer(value)) => Ok(value.clone()),
        _ => Err(format!("API 3 argument {index} must be a pointer")),
    }
}

/// `classicRequiredPointer` in `src/compat/q2/classic/host.ts`.
pub fn classic_required_pointer(
    arguments: &[GuestCallValue],
    index: usize,
) -> Result<GuestAddress, String> {
    match classic_pointer(arguments, index)? {
        Some(address) => Ok(address),
        None => Err(format!("API 3 argument {index} cannot be null")),
    }
}

/// `classicNumber` in `src/compat/q2/classic/host.ts`: int32/uint32/
/// float32/float64 only (64-bit integers are not numeric here).
pub fn classic_number(arguments: &[GuestCallValue], index: usize) -> Result<f64, String> {
    match arguments.get(index) {
        Some(GuestCallValue::Int32(value)) => Ok(*value as f64),
        Some(GuestCallValue::Uint32(value)) => Ok(*value as f64),
        Some(GuestCallValue::Float32(value)) => Ok(*value as f64),
        Some(GuestCallValue::Float64(value)) => Ok(*value),
        _ => Err(format!("API 3 argument {index} must be numeric")),
    }
}

/// `classicStringAllocationBytes`: allocation size for a string+terminator.
pub fn classic_string_allocation_bytes(text: &str) -> Result<usize, String> {
    native_allocation_bytes(text.len() + 1)
}

/// `writeClassicString` validation half: the NUL-terminated byte payload
/// (allocation/entry checks stay host-bound).
pub fn classic_string_payload(text: &str, capacity: usize) -> Result<Vec<u8>, String> {
    if text.len() + 1 > capacity || text.contains('\0') {
        return Err("API 3 string exceeds its guest allocation".to_string());
    }
    let mut bytes = Vec::with_capacity(text.len() + 1);
    for ch in text.chars() {
        if (ch as u32) > 255 {
            return Err("API 3 strings require source byte characters".to_string());
        }
        bytes.push(ch as u8);
    }
    bytes.push(0);
    Ok(bytes)
}

/// `readClassicString` in `compat/q2/classic/records.ts`:
/// NUL-terminated latin1 string from guest memory.
pub fn read_classic_string(
    memory: &crate::memory::GuestMemory,
    address: u32,
    maximum: usize,
) -> Result<String, String> {
    let mut text = Vec::new();
    for index in 0..maximum {
        let byte = memory
            .copy_bytes(address as u64 + index as u64, 1)
            .map_err(|e| format!("{e:?}"))?[0];
        if byte == 0 {
            return Ok(String::from_utf8_lossy(&text).into_owned());
        }
        text.push(byte);
    }
    Err(format!("Unterminated API 3 string at 0x{address:x}"))
}

/// `readClassicVector` in `compat/q2/classic/records.ts`.
pub fn read_classic_vector(
    memory: &crate::memory::GuestMemory,
    address: u32,
) -> Result<(f32, f32, f32), String> {
    let bytes = memory
        .copy_bytes(address as u64, 12)
        .map_err(|e| format!("{e:?}"))?;
    Ok((
        f32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]),
        f32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]),
        f32::from_le_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]),
    ))
}

/// `writeClassicVector` in `compat/q2/classic/records.ts`.
pub fn write_classic_vector(
    memory: &mut crate::memory::GuestMemory,
    address: u64,
    vector: (f32, f32, f32),
) -> Result<(), String> {
    let mut bytes = Vec::with_capacity(12);
    for component in [vector.0, vector.1, vector.2] {
        bytes.extend(component.to_le_bytes());
    }
    memory
        .write_bytes(address, &bytes)
        .map_err(|e| format!("{e:?}"))
}
