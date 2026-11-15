// SPDX-License-Identifier: GPL-2.0-or-later
//! Guest ABI value kernels.
//! Port of `src/guest/abi/values.ts` (`storageBytes`, `valueBytes`,
//! `argumentBytes`, `valueAlignment`, `validateValueLayout`,
//! `inferredLayout`, `encodeIntegerValue`, `encodeValue`, `decodeValue`,
//! `encodeArgumentValue`, `alignUp`, `alignDown`). The host `GuestMemory`
//! pointer constructor is threaded through `decode_value` as a closure;
//! `encode_value` reads the guest pointer's byte offset directly.

use quake_contracts::execution::{GuestAddress, GuestCallValue, GuestStorage, GuestValueLayout};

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
        GuestValueLayout::Scalar { storage } => {
            storage_bytes(*storage, pointer_bytes).min(pointer_bytes)
        }
        GuestValueLayout::Aggregate { layout } => layout.alignment as i64,
    }
}


/// `classifySystemVAggregate` in `guest/abi/classify.ts`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EightbyteClass {
    None,
    Integer,
    Sse,
}

pub enum AggregateClass {
    Classes(Vec<EightbyteClass>),
    Memory,
}

/// Classifies a value layout; aggregates over 16 bytes or with unaligned
/// fields classify as `Memory`.
pub fn classify_system_v_aggregate(layout: &GuestValueLayout) -> Result<AggregateClass, String> {
    validate_value_layout(layout, 8)?;
    let GuestValueLayout::Aggregate { layout: record } = layout else {
        // Scalars never reach here (guarded by the caller); mirror TS:
        // a scalar classifies by storage.
        let GuestValueLayout::Scalar { storage } = layout else {
            unreachable!()
        };
        return Ok(AggregateClass::Classes(vec![if *storage == GuestStorage::Float32
            || *storage == GuestStorage::Float64
        {
            EightbyteClass::Sse
        } else {
            EightbyteClass::Integer
        }]));
    };
    if record.byte_length > 16 {
        return Ok(AggregateClass::Memory);
    }
    let mut classes = vec![
        EightbyteClass::None;
        (record.byte_length + 7) / 8
    ];
    for field in &record.fields {
        let size = storage_bytes(field.storage, 8) as usize;
        if size == 0 || field.byte_offset % size != 0 {
            return Ok(AggregateClass::Memory);
        }
        for index in 0..field.count {
            let start = field.byte_offset + index * size;
            let end = start + size;
            for slot in start / 8..(end + 7) / 8 {
                let Some(class) = classes.get(slot) else {
                    return Err("Aggregate classification exceeds layout".to_string());
                };
                let next = if field.storage == GuestStorage::Float32
                    || field.storage == GuestStorage::Float64
                {
                    EightbyteClass::Sse
                } else {
                    EightbyteClass::Integer
                };
                let prior = *class;
                classes[slot] =
                    if prior == EightbyteClass::Integer || next == EightbyteClass::Integer {
                        EightbyteClass::Integer
                    } else {
                        EightbyteClass::Sse
                    };
            }
        }
    }
    Ok(AggregateClass::Classes(classes))
}

/// `validateValueLayout`.
pub fn validate_value_layout(layout: &GuestValueLayout, pointer_bytes: i64) -> Result<(), String> {
    let GuestValueLayout::Aggregate { layout: record } = layout else {
        return Ok(());
    };
    // The Rust `GuestLayout` record is always little-endian (`GuestFieldLayout`
    // offsets are byte offsets), so the TS `byteOrder` check has no
    // representation here beyond the anchor fields below.
    if record.pointer_bytes != pointer_bytes as u8
        || record.byte_length == 0
        || record.alignment == 0
        || (record.alignment & (record.alignment - 1)) != 0
        || record.alignment > 4096
    {
        return Err("Invalid aggregate ABI layout".to_string());
    }
    for field in &record.fields {
        let span = field
            .count
            .checked_mul(storage_bytes(field.storage, pointer_bytes) as usize)
            .and_then(|count| field.byte_offset.checked_add(count));
        let fits = span.is_some_and(|end| end <= record.byte_length);
        if !fits {
            return Err(format!(
                "Aggregate field {} exceeds its record",
                field.name
            ));
        }
    }
    Ok(())
}

/// `alignUp`.
pub fn align_up(value: i64, alignment: i64) -> i64 {
    if alignment <= 1 {
        return value;
    }
    ((value + alignment - 1) / alignment) * alignment
}

/// `alignDown`.
pub fn align_down(value: u64, alignment: u64) -> u64 {
    value - (value % alignment)
}

/// `inferredLayout`.
pub fn inferred_layout(value: &GuestCallValue, promote: bool) -> GuestValueLayout {
    match value {
        GuestCallValue::Aggregate { layout, .. } => GuestValueLayout::Aggregate { layout: layout.clone() },
        GuestCallValue::Int32(_) => GuestValueLayout::Scalar { storage: GuestStorage::Int32 },
        GuestCallValue::Uint32(_) => GuestValueLayout::Scalar { storage: GuestStorage::Uint32 },
        GuestCallValue::Int64(_) => GuestValueLayout::Scalar { storage: GuestStorage::Int64 },
        GuestCallValue::Uint64(_) => GuestValueLayout::Scalar { storage: GuestStorage::Uint64 },
        GuestCallValue::Float32(_) => GuestValueLayout::Scalar {
            storage: if promote { GuestStorage::Float64 } else { GuestStorage::Float32 },
        },
        GuestCallValue::Float64(_) => GuestValueLayout::Scalar { storage: GuestStorage::Float64 },
        GuestCallValue::Pointer(_) => GuestValueLayout::Scalar { storage: GuestStorage::Pointer },
    }
}

/// `encodeIntegerValue`: the unsigned little-endian raw value of an
/// integer or pointer call value.
pub fn encode_integer_value(storage: GuestStorage, value: &GuestCallValue, pointer_bytes: i64) -> Result<u64, String> {
    if storage == GuestStorage::Pointer {
        match value {
            GuestCallValue::Pointer(None) => return Ok(0),
            GuestCallValue::Pointer(Some(address)) => return Ok(address.byte_offset as u64),
            _ => return Err("Pointer ABI argument requires a guest pointer".to_string()),
        }
    }
    let raw = match value {
        GuestCallValue::Int32(v) => *v as u64,
        GuestCallValue::Uint32(v) => *v as u64,
        GuestCallValue::Int64(v) => *v as u64,
        GuestCallValue::Uint64(v) => *v,
        _ => return Err("Integer ABI argument requires an integer value".to_string()),
    };
    let width = storage_bytes(storage, pointer_bytes) * 8;
    match width {
        8 => Ok(raw & 0xff),
        16 => Ok(raw & 0xffff),
        32 => Ok(raw & 0xffff_ffff),
        _ => Ok(raw),
    }
}

/// `encodeValue`.
pub fn encode_value(layout: &GuestValueLayout, value: &GuestCallValue, pointer_bytes: i64) -> Result<Vec<u8>, String> {
    validate_value_layout(layout, pointer_bytes)?;
    if let GuestValueLayout::Aggregate { layout: record } = layout {
        match value {
            GuestCallValue::Aggregate { layout: value_layout, bytes }
                if value_layout.id == record.id
                    && bytes.len() == record.byte_length
                    && value_layout.byte_length == record.byte_length
                    && value_layout.pointer_bytes == record.pointer_bytes =>
            {
                return Ok(bytes.clone());
            }
            _ => return Err("Aggregate call value differs from its signature".to_string()),
        }
    }
    let GuestValueLayout::Scalar { storage } = layout else {
        unreachable!()
    };
    let width = storage_bytes(*storage, pointer_bytes) as usize;
    if *storage == GuestStorage::Pointer {
        let raw = encode_integer_value(*storage, value, pointer_bytes)?;
        return Ok((0..width).map(|index| (raw >> (index * 8)) as u8).collect());
    }
    if *storage == GuestStorage::Float32 || *storage == GuestStorage::Float64 {
        match value {
            GuestCallValue::Float32(v) if *storage == GuestStorage::Float32 => return Ok(v.to_le_bytes().to_vec()),
            GuestCallValue::Float64(v) if *storage == GuestStorage::Float64 => return Ok(v.to_le_bytes().to_vec()),
            GuestCallValue::Float32(v) if *storage == GuestStorage::Float64 => {
                return Ok((*v as f64).to_le_bytes().to_vec());
            }
            GuestCallValue::Float64(v) if *storage == GuestStorage::Float32 => {
                return Ok((*v as f32).to_le_bytes().to_vec());
            }
            _ => return Err("Floating ABI argument requires a floating value".to_string()),
        }
    }
    let raw = encode_integer_value(*storage, value, pointer_bytes)?;
    Ok((0..width).map(|index| (raw >> (index * 8)) as u8).collect())
}

/// `decodeValue`. The host `GuestMemory.pointer` decoder is threaded
/// through as a closure (it decides the null representation).
pub fn decode_value(
    layout: &GuestValueLayout,
    bytes: &[u8],
    pointer_bytes: i64,
    pointer: &dyn Fn(u64) -> Option<GuestAddress>,
) -> Result<GuestCallValue, String> {
    if bytes.len() != value_bytes(layout, pointer_bytes) as usize {
        return Err("ABI value byte length differs from its layout".to_string());
    }
    if let GuestValueLayout::Aggregate { layout: record } = layout {
        return Ok(GuestCallValue::Aggregate { layout: record.clone(), bytes: bytes.to_vec() });
    }
    let GuestValueLayout::Scalar { storage } = layout else {
        unreachable!()
    };
    let raw = |count: usize| -> Result<u64, String> {
        let mut value = 0u64;
        for index in 0..count {
            let byte = *bytes.get(index).ok_or_else(|| "ABI value byte length differs from its layout".to_string())?;
            value |= (byte as u64) << (index * 8);
        }
        Ok(value)
    };
    match storage {
        GuestStorage::Int8 => Ok(GuestCallValue::Int32(raw(1)? as u8 as i8 as i32)),
        GuestStorage::Uint8 => Ok(GuestCallValue::Uint32(raw(1)? as u8 as u32)),
        GuestStorage::Int16 => Ok(GuestCallValue::Int32(raw(2)? as u16 as i16 as i32)),
        GuestStorage::Uint16 => Ok(GuestCallValue::Uint32(raw(2)? as u16 as u32)),
        GuestStorage::Int32 => Ok(GuestCallValue::Int32(raw(4)? as u32 as i32)),
        GuestStorage::Uint32 => Ok(GuestCallValue::Uint32(raw(4)? as u32)),
        GuestStorage::Int64 => Ok(GuestCallValue::Int64(raw(8)? as i64)),
        GuestStorage::Uint64 => Ok(GuestCallValue::Uint64(raw(8)?)),
        GuestStorage::Float32 => Ok(GuestCallValue::Float32(f32::from_le_bytes([
            bytes[0], bytes[1], bytes[2], bytes[3],
        ]))),
        GuestStorage::Float64 => Ok(GuestCallValue::Float64(f64::from_le_bytes([
            bytes[0], bytes[1], bytes[2], bytes[3], bytes[4], bytes[5], bytes[6], bytes[7],
        ]))),
        GuestStorage::Pointer => Ok(GuestCallValue::Pointer(pointer(raw(storage_bytes(*storage, pointer_bytes) as usize)?))),
    }
}

/// `encodeArgumentValue`: encode, then sign-extend to the argument size.
pub fn encode_argument_value(layout: &GuestValueLayout, value: &GuestCallValue, pointer_bytes: i64) -> Result<Vec<u8>, String> {
    let bytes = encode_value(layout, value, pointer_bytes)?;
    let size = argument_bytes(layout, pointer_bytes) as usize;
    if bytes.len() == size {
        return Ok(bytes);
    }
    let last = bytes.last().copied().unwrap_or(0);
    let signed = match layout {
        GuestValueLayout::Scalar { storage } => matches!(
            storage,
            GuestStorage::Int8 | GuestStorage::Int16 | GuestStorage::Int32 | GuestStorage::Int64
        ),
        GuestValueLayout::Aggregate { .. } => false,
    };
    let fill = if signed && (last & 0x80) != 0 { 0xff } else { 0 };
    let mut extended = vec![fill; size];
    extended[..bytes.len()].copy_from_slice(&bytes);
    Ok(extended)
}

#[cfg(test)]
mod tests {
    use super::*;
    use quake_contracts::execution::{GuestFieldLayout, GuestLayout};

    fn scalar(storage: GuestStorage) -> GuestValueLayout {
        GuestValueLayout::Scalar { storage }
    }

    #[test]
    fn sizes() {
        assert_eq!(storage_bytes(GuestStorage::Int8, 4), 1);
        assert_eq!(storage_bytes(GuestStorage::Uint16, 4), 2);
        assert_eq!(storage_bytes(GuestStorage::Float32, 4), 4);
        assert_eq!(storage_bytes(GuestStorage::Float64, 4), 8);
        assert_eq!(storage_bytes(GuestStorage::Pointer, 4), 4);
        assert_eq!(storage_bytes(GuestStorage::Pointer, 8), 8);
        assert_eq!(argument_bytes(&scalar(GuestStorage::Int8), 4), 4);
        assert_eq!(value_alignment(&scalar(GuestStorage::Int8), 8), 1);
        assert_eq!(value_alignment(&scalar(GuestStorage::Int64), 4), 4);
        assert_eq!(align_up(5, 4), 8);
        assert_eq!(align_up(8, 4), 8);
    }

    #[test]
    fn validates_aggregates() {
        let layout = GuestValueLayout::Aggregate {
            layout: GuestLayout {
                id: "x".to_string(),
                byte_length: 8,
                alignment: 4,
                pointer_bytes: 4,
                fields: vec![GuestFieldLayout {
                    name: "a".to_string(),
                    byte_offset: 0,
                    count: 2,
                    storage: GuestStorage::Int32,
                }],
            },
        };
        assert!(validate_value_layout(&layout, 4).is_ok());
        assert!(validate_value_layout(&layout, 8).is_err());
        let mut bad = layout.clone();
        if let GuestValueLayout::Aggregate { layout } = &mut bad {
            layout.fields[0].count = 3;
        }
        assert!(validate_value_layout(&bad, 4).is_err());
    }

    #[test]
    fn encodes_and_decodes() {
        let scalar = |storage| GuestValueLayout::Scalar { storage };
        let pointer = |raw: u64| -> Option<GuestAddress> {
            if raw == 0 {
                None
            } else {
                Some(GuestAddress { address_space: "test".to_string(), byte_offset: raw as i64 })
            }
        };
        // Integers round-trip through every width.
        for (storage, value, decoded) in [
            (GuestStorage::Int8, GuestCallValue::Int32(-2), GuestCallValue::Int32(-2)),
            (GuestStorage::Uint8, GuestCallValue::Uint32(200), GuestCallValue::Uint32(200)),
            (GuestStorage::Int16, GuestCallValue::Int32(-300), GuestCallValue::Int32(-300)),
            (GuestStorage::Int32, GuestCallValue::Int32(-70000), GuestCallValue::Int32(-70000)),
            (GuestStorage::Uint64, GuestCallValue::Uint64(u64::MAX), GuestCallValue::Uint64(u64::MAX)),
        ] {
            let bytes = encode_value(&scalar(storage), &value, 8).unwrap();
            assert_eq!(decode_value(&scalar(storage), &bytes, 8, &pointer).unwrap(), decoded);
        }
        assert_eq!(encode_value(&scalar(GuestStorage::Int8), &GuestCallValue::Int32(-2), 8).unwrap(), vec![0xfe]);
        // Floats round-trip.
        let bytes = encode_value(&scalar(GuestStorage::Float64), &GuestCallValue::Float64(1.5), 8).unwrap();
        assert_eq!(decode_value(&scalar(GuestStorage::Float64), &bytes, 8, &pointer).unwrap(), GuestCallValue::Float64(1.5));
        // Pointers decode through the host constructor; null stays null.
        let bytes = encode_value(&scalar(GuestStorage::Pointer), &GuestCallValue::Pointer(None), 4).unwrap();
        assert_eq!(decode_value(&scalar(GuestStorage::Pointer), &bytes, 4, &pointer).unwrap(), GuestCallValue::Pointer(None));
        let address = GuestAddress { address_space: "test".to_string(), byte_offset: 4096 };
        let bytes = encode_value(&scalar(GuestStorage::Pointer), &GuestCallValue::Pointer(Some(address.clone())), 8).unwrap();
        assert_eq!(decode_value(&scalar(GuestStorage::Pointer), &bytes, 8, &pointer).unwrap(), GuestCallValue::Pointer(Some(address)));
        // Kind mismatches are refused.
        assert!(encode_integer_value(GuestStorage::Pointer, &GuestCallValue::Int32(1), 8).is_err());
        assert!(encode_integer_value(GuestStorage::Int32, &GuestCallValue::Float32(1.0), 8).is_err());
        // Aggregates pass through and must match their signature.
        let layout = GuestValueLayout::Aggregate {
            layout: GuestLayout {
                id: "x".to_string(),
                byte_length: 8,
                alignment: 4,
                pointer_bytes: 8,
                fields: vec![GuestFieldLayout { name: "a".to_string(), byte_offset: 0, count: 2, storage: GuestStorage::Int32 }],
            },
        };
        let aggregate = GuestCallValue::Aggregate {
            layout: if let GuestValueLayout::Aggregate { layout } = layout.clone() { layout } else { unreachable!() },
            bytes: vec![1, 2, 3, 4, 5, 6, 7, 8],
        };
        assert_eq!(encode_value(&layout, &aggregate, 8).unwrap(), vec![1, 2, 3, 4, 5, 6, 7, 8]);
        let wrong = GuestCallValue::Aggregate {
            layout: if let GuestValueLayout::Aggregate { layout } = layout.clone() { layout } else { unreachable!() },
            bytes: vec![1, 2],
        };
        assert!(encode_value(&layout, &wrong, 8).is_err());
        // Arguments sign-extend to four bytes minimum.
        assert_eq!(encode_argument_value(&scalar(GuestStorage::Int8), &GuestCallValue::Int32(-1), 8).unwrap(), vec![0xff, 0xff, 0xff, 0xff]);
        assert_eq!(encode_argument_value(&scalar(GuestStorage::Uint8), &GuestCallValue::Uint32(1), 8).unwrap(), vec![1, 0, 0, 0]);
        // Inference promotes float32 on request.
        assert_eq!(
            inferred_layout(&GuestCallValue::Float32(1.0), true),
            GuestValueLayout::Scalar { storage: GuestStorage::Float64 }
        );
        assert_eq!(
            inferred_layout(&GuestCallValue::Float32(1.0), false),
            GuestValueLayout::Scalar { storage: GuestStorage::Float32 }
        );
        assert_eq!(align_down(13, 4), 12);
        assert_eq!(align_down(16, 4), 16);
    }

    #[test]
    fn classifies() {
        let layout = GuestValueLayout::Aggregate {
            layout: GuestLayout {
                id: "x".to_string(),
                byte_length: 16,
                alignment: 8,
                pointer_bytes: 8,
                fields: vec![
                    GuestFieldLayout {
                        name: "a".to_string(),
                        byte_offset: 0,
                        count: 1,
                        storage: GuestStorage::Float64,
                    },
                    GuestFieldLayout {
                        name: "b".to_string(),
                        byte_offset: 8,
                        count: 1,
                        storage: GuestStorage::Int64,
                    },
                ],
            },
        };
        match classify_system_v_aggregate(&layout).unwrap() {
            AggregateClass::Classes(classes) => {
                assert_eq!(classes, [EightbyteClass::Sse, EightbyteClass::Integer]);
            }
            _ => panic!("expected classes"),
        }
        let big = GuestValueLayout::Aggregate {
            layout: GuestLayout {
                byte_length: 24,
                ..(if let GuestValueLayout::Aggregate { layout } = layout { layout } else { unreachable!() })
            },
        };
        assert!(matches!(
            classify_system_v_aggregate(&big).unwrap(),
            AggregateClass::Memory
        ));
    }

    #[test]
    fn classifies_unaligned_field_as_memory() {
        // `classifySystemVAggregate`: a field whose byte offset is not a
        // multiple of its own width classifies as memory.
        let layout = GuestValueLayout::Aggregate {
            layout: GuestLayout {
                id: "packed".to_string(),
                byte_length: 8,
                alignment: 2,
                pointer_bytes: 8,
                fields: vec![GuestFieldLayout {
                    name: "a".to_string(),
                    byte_offset: 1,
                    count: 1,
                    storage: GuestStorage::Int16,
                }],
            },
        };
        assert!(matches!(
            classify_system_v_aggregate(&layout).unwrap(),
            AggregateClass::Memory
        ));
    }

    #[test]
    fn mixed_eightbyte_merges_to_integer() {
        // `classifySystemVAggregate`: an eightbyte shared by integer and
        // SSE fields classifies as integer.
        let layout = GuestValueLayout::Aggregate {
            layout: GuestLayout {
                id: "union".to_string(),
                byte_length: 8,
                alignment: 8,
                pointer_bytes: 8,
                fields: vec![
                    GuestFieldLayout {
                        name: "f".to_string(),
                        byte_offset: 0,
                        count: 1,
                        storage: GuestStorage::Float64,
                    },
                    GuestFieldLayout {
                        name: "i".to_string(),
                        byte_offset: 0,
                        count: 1,
                        storage: GuestStorage::Int64,
                    },
                ],
            },
        };
        match classify_system_v_aggregate(&layout).unwrap() {
            AggregateClass::Classes(classes) => {
                assert_eq!(classes, [EightbyteClass::Integer]);
            }
            _ => panic!("expected classes"),
        }
    }

    #[test]
    fn argument_extend_skips_aggregates() {
        // `encodeArgumentValue`: aggregates are never sign-extended.
        let layout = GuestValueLayout::Aggregate {
            layout: GuestLayout {
                id: "a".to_string(),
                byte_length: 2,
                alignment: 1,
                pointer_bytes: 8,
                fields: vec![GuestFieldLayout {
                    name: "b".to_string(),
                    byte_offset: 0,
                    count: 1,
                    storage: GuestStorage::Int16,
                }],
            },
        };
        let value = GuestCallValue::Aggregate {
            layout: if let GuestValueLayout::Aggregate { layout } = layout.clone() { layout } else { unreachable!() },
            bytes: vec![0xff, 0x7f],
        };
        assert_eq!(encode_argument_value(&layout, &value, 8).unwrap(), vec![0xff, 0x7f]);
        // Uint8 zero-extends to four bytes (unsigned: no sign fill).
        assert_eq!(
            encode_argument_value(
                &GuestValueLayout::Scalar { storage: GuestStorage::Uint8 },
                &GuestCallValue::Uint32(0x80),
                8
            )
            .unwrap(),
            vec![0x80, 0, 0, 0]
        );
        // Int16 sign-extends to four bytes.
        assert_eq!(
            encode_argument_value(
                &GuestValueLayout::Scalar { storage: GuestStorage::Int16 },
                &GuestCallValue::Int32(-1),
                8
            )
            .unwrap(),
            vec![0xff, 0xff, 0xff, 0xff]
        );
    }
}
