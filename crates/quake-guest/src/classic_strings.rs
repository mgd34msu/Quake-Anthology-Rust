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
    Ok(((logical_bytes + 4095) / 4096 * 4096).max(4096))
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

#[cfg(test)]
mod classic_strings_tests {
    use super::*;

    #[test]
    fn allocation_pages() {
        assert_eq!(native_allocation_bytes(0).unwrap(), 4096);
        assert_eq!(native_allocation_bytes(4096).unwrap(), 4096);
        assert_eq!(native_allocation_bytes(4097).unwrap(), 8192);
        assert_eq!(native_allocation_bytes(8192).unwrap(), 8192);
        assert_eq!(classic_string_allocation_bytes("abc").unwrap(), 4096);
    }

    #[test]
    fn userinfo_fit() {
        assert_eq!(fit_classic_userinfo("hello", 512), "hello");
        assert_eq!(fit_classic_userinfo("ab\0cd", 512), "ab");
        assert_eq!(fit_classic_userinfo("abcdef", 4), "abc");
        assert_eq!(fit_classic_userinfo("a\u{2603}b", 512), "a?b");
    }

    #[test]
    fn argument_accessors() {
        let address = GuestAddress {
            address_space: "api3".to_string(),
            byte_offset: 16,
        };
        let args = [
            GuestCallValue::Pointer(Some(address.clone())),
            GuestCallValue::Pointer(None),
            GuestCallValue::Int32(-5),
            GuestCallValue::Int64(7),
            GuestCallValue::Float64(2.5),
        ];
        assert_eq!(classic_pointer(&args, 0).unwrap(), Some(address.clone()));
        assert_eq!(classic_pointer(&args, 1).unwrap(), None);
        assert!(classic_pointer(&args, 2).is_err());
        assert!(classic_pointer(&args, 9).is_err());
        assert_eq!(classic_required_pointer(&args, 0).unwrap(), address);
        assert!(classic_required_pointer(&args, 1).is_err());
        assert_eq!(classic_number(&args, 2).unwrap(), -5.0);
        assert!(classic_number(&args, 3).is_err());
        assert_eq!(classic_number(&args, 4).unwrap(), 2.5);
    }

    #[test]
    fn payload_validation() {
        assert_eq!(classic_string_payload("abc", 4).unwrap(), b"abc\0");
        assert!(classic_string_payload("abc", 3).is_err());
        assert!(classic_string_payload("a\0b", 4).is_err());
        assert!(classic_string_payload("a\u{2603}", 4).is_err());
    }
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
pub fn read_classic_vector(memory: &crate::memory::GuestMemory, address: u32) -> Result<(f32, f32, f32), String> {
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
    memory.write_bytes(address, &bytes).map_err(|e| format!("{e:?}"))
}

#[cfg(test)]
mod classic_record_tests {
    use super::{classic_string_allocation_bytes, read_classic_string, read_classic_vector, write_classic_vector};
    use crate::memory::GuestMemory;

    #[test]
    fn string_read() {
        let mut memory = GuestMemory::new(64);
        memory
            .write_bytes(0, &[b'h', b'e', b'l', b'l', b'o', 0, b'w', 0])
            .unwrap();
        assert_eq!(read_classic_string(&memory, 0, 65536).unwrap(), "hello");
    }

    #[test]
    fn vector_roundtrip() {
        let mut memory = GuestMemory::new(64);
        write_classic_vector(&mut memory, 8, (1.0, -2.5, 0.25)).unwrap();
        assert_eq!(read_classic_vector(&memory, 8).unwrap(), (1.0, -2.5, 0.25));
    }

    #[test]
    fn allocation_rounding() {
        assert_eq!(classic_string_allocation_bytes("").unwrap(), 4096);
        assert_eq!(classic_string_allocation_bytes("abc").unwrap(), 4096);
    }
}
