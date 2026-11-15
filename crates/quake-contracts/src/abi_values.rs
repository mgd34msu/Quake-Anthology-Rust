// SPDX-License-Identifier: GPL-2.0-or-later
//! Guest ABI value helpers.
//! Port of `src/guest/abi/values.ts` (storage sizes, aggregate
//! validation, scalar encode/decode, sign-extended arguments).
//!
//! Divergences: aggregate records carry no `byteOrder` (Rust layouts
//! are implicitly little-endian, so that check cannot fail), and
//! pointers encode as `GuestAddress.byte_offset` directly since
//! there is no `GuestMemory` abstraction to resolve them.

use crate::execution::{GuestCallValue, GuestStorage, GuestValueLayout};

/// `storageBytes`.
pub fn storage_bytes(storage: GuestStorage, pointer_bytes: i64) -> i64 {
    match storage {
        GuestStorage::Int8 | GuestStorage::Uint8 => 1,
        GuestStorage::Int16 | GuestStorage::Uint16 => 2,
        GuestStorage::Int32 | GuestStorage::Uint32 | GuestStorage::Float32 => 4,
        GuestStorage::Int64 | GuestStorage::Uint64 | GuestStorage::Float64 => 8,
        GuestStorage::Pointer => pointer_bytes,
    }
}

/// `valueBytes`.
pub fn value_bytes(layout: &GuestValueLayout, pointer_bytes: i64) -> i64 {
    match layout {
        GuestValueLayout::Scalar { storage } => storage_bytes(*storage, pointer_bytes),
        GuestValueLayout::Aggregate { layout } => layout.byte_length as i64,
    }
}

/// `argumentBytes`.
pub fn argument_bytes(layout: &GuestValueLayout, pointer_bytes: i64) -> i64 {
    let bytes = value_bytes(layout, pointer_bytes);
    match layout {
        GuestValueLayout::Scalar { .. } => bytes.max(4),
        GuestValueLayout::Aggregate { .. } => bytes,
    }
}

/// `valueAlignment`.
pub fn value_alignment(layout: &GuestValueLayout, pointer_bytes: i64) -> i64 {
    match layout {
        GuestValueLayout::Aggregate { layout } => layout.alignment as i64,
        GuestValueLayout::Scalar { storage } => storage_bytes(*storage, pointer_bytes).min(pointer_bytes),
    }
}

/// `validateValueLayout` (`byteOrder` is implicitly little-endian).
pub fn validate_value_layout(layout: &GuestValueLayout, pointer_bytes: i64) -> Result<(), String> {
    let GuestValueLayout::Aggregate { layout: record } = layout else {
        return Ok(());
    };
    if record.pointer_bytes as i64 != pointer_bytes
        || record.byte_length == 0
        || record.alignment == 0
        || !record.alignment.is_power_of_two()
        || record.alignment > 4096
    {
        return Err("Invalid aggregate ABI layout".to_string());
    }
    for field in &record.fields {
        let width = storage_bytes(field.storage, pointer_bytes) as usize;
        let end = field.byte_offset + field.count * width;
        if end > record.byte_length {
            return Err(format!("Aggregate field {} exceeds its record", field.name));
        }
    }
    Ok(())
}

/// Safe-integer check matching `Number.isSafeInteger` for ABI words.
fn is_safe_integer(value: i64) -> bool {
    (-9_007_199_254_740_992..=9_007_199_254_740_992).contains(&value)
}

/// `inferredLayout`.
pub fn inferred_layout(value: &GuestCallValue, promote: bool) -> GuestValueLayout {
    match value {
        GuestCallValue::Aggregate { layout, .. } => GuestValueLayout::Aggregate { layout: layout.clone() },
        GuestCallValue::Float32(_) if promote => GuestValueLayout::Scalar { storage: GuestStorage::Float64 },
        GuestCallValue::Float32(_) => GuestValueLayout::Scalar { storage: GuestStorage::Float32 },
        GuestCallValue::Float64(_) => GuestValueLayout::Scalar { storage: GuestStorage::Float64 },
        GuestCallValue::Int32(_) => GuestValueLayout::Scalar { storage: GuestStorage::Int32 },
        GuestCallValue::Uint32(_) => GuestValueLayout::Scalar { storage: GuestStorage::Uint32 },
        GuestCallValue::Int64(_) => GuestValueLayout::Scalar { storage: GuestStorage::Int64 },
        GuestCallValue::Uint64(_) => GuestValueLayout::Scalar { storage: GuestStorage::Uint64 },
        GuestCallValue::Pointer(_) => GuestValueLayout::Scalar { storage: GuestStorage::Pointer },
    }
}

/// `encodeIntegerValue`: as-unsigned truncation to the storage width.
pub fn encode_integer_value(
    storage: GuestStorage,
    value: &GuestCallValue,
    pointer_bytes: i64,
) -> Result<i64, String> {
    // Returns the unsigned raw bits in the low `width` bits.
    match storage {
        GuestStorage::Pointer => match value {
            GuestCallValue::Pointer(None) => Ok(0),
            GuestCallValue::Pointer(Some(address)) => Ok(address.byte_offset),
            _ => Err("Pointer ABI argument requires a guest pointer".to_string()),
        },
        GuestStorage::Float32 | GuestStorage::Float64 => {
            Err("Integer ABI argument requires an integer value".to_string())
        }
        _ => {
            let raw: i64 = match value {
                GuestCallValue::Int32(v) => i64::from(*v),
                GuestCallValue::Uint32(v) => i64::from(*v),
                GuestCallValue::Int64(v) => *v,
                GuestCallValue::Uint64(v) => *v as i64,
                _ => return Err("Integer ABI argument requires an integer value".to_string()),
            };
            if (raw as f64).trunc() != raw as f64 || !is_safe_integer(raw) {
                return Err("Integer ABI argument is not an exact integer".to_string());
            }
            let width = storage_bytes(storage, pointer_bytes) as u32;
            let mask = if width >= 8 {
                u64::MAX
            } else {
                (1u64 << (width * 8)) - 1
            };
            Ok((raw as u64 & mask) as i64)
        }
    }
}

/// `encodeValue`.
pub fn encode_value(
    layout: &GuestValueLayout,
    value: &GuestCallValue,
    pointer_bytes: i64,
) -> Result<Vec<u8>, String> {
    validate_value_layout(layout, pointer_bytes)?;
    match layout {
        GuestValueLayout::Aggregate { layout: expected } => match value {
            GuestCallValue::Aggregate { layout, bytes } => {
                if layout.id != expected.id
                    || bytes.len() != expected.byte_length
                    || layout.byte_length != expected.byte_length
                    || layout.pointer_bytes != expected.pointer_bytes
                {
                    return Err("Aggregate call value differs from its signature".to_string());
                }
                Ok(bytes.clone())
            }
            _ => Err("Aggregate call value differs from its signature".to_string()),
        },
        GuestValueLayout::Scalar { storage } => {
            let width = storage_bytes(*storage, pointer_bytes) as usize;
            let mut bytes = vec![0u8; width];
            match storage {
                GuestStorage::Pointer => {
                    let raw = encode_integer_value(*storage, value, pointer_bytes)?;
                    if pointer_bytes == 4 {
                        bytes[..4].copy_from_slice(&raw.to_le_bytes()[..4]);
                    } else {
                        bytes[..8].copy_from_slice(&raw.to_le_bytes());
                    }
                }
                GuestStorage::Float32 => match value {
                    GuestCallValue::Float32(v) => bytes[..4].copy_from_slice(&v.to_le_bytes()),
                    GuestCallValue::Float64(v) => bytes[..4].copy_from_slice(&(*v as f32).to_le_bytes()),
                    _ => return Err("Floating ABI argument requires a floating value".to_string()),
                },
                GuestStorage::Float64 => match value {
                    GuestCallValue::Float32(v) => bytes[..8].copy_from_slice(&f64::from(*v).to_le_bytes()),
                    GuestCallValue::Float64(v) => bytes[..8].copy_from_slice(&v.to_le_bytes()),
                    _ => return Err("Floating ABI argument requires a floating value".to_string()),
                },
                _ => {
                    let raw = encode_integer_value(*storage, value, pointer_bytes)? as u64;
                    match width {
                        1 => bytes[0] = raw as u8,
                        2 => bytes[..2].copy_from_slice(&(raw as u16).to_le_bytes()),
                        4 => bytes[..4].copy_from_slice(&(raw as u32).to_le_bytes()),
                        _ => bytes[..8].copy_from_slice(&raw.to_le_bytes()),
                    }
                }
            }
            Ok(bytes)
        }
    }
}

/// `decodeValue`.
pub fn decode_value(
    layout: &GuestValueLayout,
    bytes: &[u8],
    pointer_bytes: i64,
) -> Result<GuestCallValue, String> {
    if bytes.len() as i64 != value_bytes(layout, pointer_bytes) {
        return Err("ABI value byte length differs from its layout".to_string());
    }
    match layout {
        GuestValueLayout::Aggregate { layout } => Ok(GuestCallValue::Aggregate {
            layout: layout.clone(),
            bytes: bytes.to_vec(),
        }),
        GuestValueLayout::Scalar { storage } => {
            let value = match storage {
                GuestStorage::Int8 => GuestCallValue::Int32(bytes[0] as i8 as i32),
                GuestStorage::Uint8 => GuestCallValue::Uint32(bytes[0] as u32),
                GuestStorage::Int16 => GuestCallValue::Int32(i16::from_le_bytes([bytes[0], bytes[1]]) as i32),
                GuestStorage::Uint16 => GuestCallValue::Uint32(u16::from_le_bytes([bytes[0], bytes[1]]) as u32),
                GuestStorage::Int32 => GuestCallValue::Int32(i32::from_le_bytes([
                    bytes[0], bytes[1], bytes[2], bytes[3],
                ])),
                GuestStorage::Uint32 => GuestCallValue::Uint32(u32::from_le_bytes([
                    bytes[0], bytes[1], bytes[2], bytes[3],
                ])),
                GuestStorage::Int64 => GuestCallValue::Int64(i64::from_le_bytes([
                    bytes[0], bytes[1], bytes[2], bytes[3], bytes[4], bytes[5], bytes[6], bytes[7],
                ])),
                GuestStorage::Uint64 => GuestCallValue::Uint64(u64::from_le_bytes([
                    bytes[0], bytes[1], bytes[2], bytes[3], bytes[4], bytes[5], bytes[6], bytes[7],
                ])),
                GuestStorage::Float32 => GuestCallValue::Float32(f32::from_le_bytes([
                    bytes[0], bytes[1], bytes[2], bytes[3],
                ])),
                GuestStorage::Float64 => GuestCallValue::Float64(f64::from_le_bytes([
                    bytes[0], bytes[1], bytes[2], bytes[3], bytes[4], bytes[5], bytes[6], bytes[7],
                ])),
                GuestStorage::Pointer => {
                    let offset = if pointer_bytes == 4 {
                        u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) as i64
                    } else {
                        i64::from_le_bytes([
                            bytes[0], bytes[1], bytes[2], bytes[3], bytes[4], bytes[5], bytes[6], bytes[7],
                        ])
                    };
                    GuestCallValue::Pointer(Some(crate::execution::GuestAddress {
                        address_space: String::new(),
                        byte_offset: offset,
                    }))
                }
            };
            Ok(value)
        }
    }
}

/// `encodeArgumentValue`: sign-extended to the argument width.
pub fn encode_argument_value(
    layout: &GuestValueLayout,
    value: &GuestCallValue,
    pointer_bytes: i64,
) -> Result<Vec<u8>, String> {
    let bytes = encode_value(layout, value, pointer_bytes)?;
    let size = argument_bytes(layout, pointer_bytes) as usize;
    if bytes.len() == size {
        return Ok(bytes);
    }
    let last = bytes[bytes.len() - 1];
    let signed = matches!(
        layout,
        GuestValueLayout::Scalar { storage } if matches!(storage, GuestStorage::Int8 | GuestStorage::Int16 | GuestStorage::Int32 | GuestStorage::Int64)
    );
    let fill = if signed && last & 0x80 != 0 { 0xff } else { 0 };
    let mut extended = vec![fill; size];
    extended[..bytes.len()].copy_from_slice(&bytes);
    Ok(extended)
}

/// `alignUp` (`Math.ceil(value / alignment) * alignment`).
pub fn align_up(value: i64, alignment: i64) -> i64 {
    let quotient = value.div_euclid(alignment);
    if value.rem_euclid(alignment) == 0 {
        quotient * alignment
    } else {
        (quotient + 1) * alignment
    }
}

/// `alignDown`.
pub fn align_down(value: i64, alignment: i64) -> i64 {
    value - value.rem_euclid(alignment)
}

#[cfg(test)]
mod abi_values_tests {
    use super::*;
    use crate::execution::{GuestFieldLayout, GuestLayout};

    fn scalar(storage: GuestStorage) -> GuestValueLayout {
        GuestValueLayout::Scalar { storage }
    }

    #[test]
    fn sizes_and_roundtrip() {
        assert_eq!(storage_bytes(GuestStorage::Int16, 8), 2);
        assert_eq!(storage_bytes(GuestStorage::Pointer, 8), 8);
        assert_eq!(argument_bytes(&scalar(GuestStorage::Int8), 8), 4);
        assert_eq!(value_alignment(&scalar(GuestStorage::Int8), 8), 1);
        let encoded = encode_value(&scalar(GuestStorage::Uint16), &GuestCallValue::Uint32(500), 8).unwrap();
        assert_eq!(encoded, vec![0xf4, 0x01]);
        let decoded = decode_value(&scalar(GuestStorage::Uint16), &encoded, 8).unwrap();
        assert_eq!(decoded, GuestCallValue::Uint32(500));
        let extended = encode_argument_value(&scalar(GuestStorage::Int8), &GuestCallValue::Int32(-1), 8).unwrap();
        assert_eq!(extended, vec![0xff, 0xff, 0xff, 0xff]);
        assert_eq!(align_up(5, 4), 8);
        assert_eq!(align_down(9, 4), 8);
    }

    #[test]
    fn aggregate_validation() {
        let layout = GuestLayout {
            id: "rec".to_string(),
            byte_length: 8,
            alignment: 4,
            pointer_bytes: 8,
            fields: vec![GuestFieldLayout {
                name: "a".to_string(),
                byte_offset: 0,
                storage: GuestStorage::Int32,
                count: 2,
            }],
        };
        let value = GuestValueLayout::Aggregate { layout: layout.clone() };
        assert!(validate_value_layout(&value, 8).is_ok());
        assert!(validate_value_layout(&value, 4).is_err());
        let encoded = encode_value(&value, &GuestCallValue::Aggregate { layout, bytes: vec![0u8; 8] }, 8).unwrap();
        assert_eq!(encoded.len(), 8);
    }
}
