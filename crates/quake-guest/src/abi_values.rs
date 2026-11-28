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
        return Ok(AggregateClass::Classes(vec![
            if *storage == GuestStorage::Float32 || *storage == GuestStorage::Float64 {
                EightbyteClass::Sse
            } else {
                EightbyteClass::Integer
            },
        ]));
    };
    if record.byte_length > 16 {
        return Ok(AggregateClass::Memory);
    }
    let mut classes = vec![EightbyteClass::None; record.byte_length.div_ceil(8)];
    for field in &record.fields {
        let size = storage_bytes(field.storage, 8) as usize;
        if size == 0 || field.byte_offset % size != 0 {
            return Ok(AggregateClass::Memory);
        }
        for index in 0..field.count {
            let start = field.byte_offset + index * size;
            let end = start + size;
            for slot in start / 8..end.div_ceil(8) {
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
            return Err(format!("Aggregate field {} exceeds its record", field.name));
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
        GuestCallValue::Aggregate { layout, .. } => GuestValueLayout::Aggregate {
            layout: layout.clone(),
        },
        GuestCallValue::Int32(_) => GuestValueLayout::Scalar {
            storage: GuestStorage::Int32,
        },
        GuestCallValue::Uint32(_) => GuestValueLayout::Scalar {
            storage: GuestStorage::Uint32,
        },
        GuestCallValue::Int64(_) => GuestValueLayout::Scalar {
            storage: GuestStorage::Int64,
        },
        GuestCallValue::Uint64(_) => GuestValueLayout::Scalar {
            storage: GuestStorage::Uint64,
        },
        GuestCallValue::Float32(_) => GuestValueLayout::Scalar {
            storage: if promote {
                GuestStorage::Float64
            } else {
                GuestStorage::Float32
            },
        },
        GuestCallValue::Float64(_) => GuestValueLayout::Scalar {
            storage: GuestStorage::Float64,
        },
        GuestCallValue::Pointer(_) => GuestValueLayout::Scalar {
            storage: GuestStorage::Pointer,
        },
    }
}

/// `encodeIntegerValue`: the unsigned little-endian raw value of an
/// integer or pointer call value.
pub fn encode_integer_value(
    storage: GuestStorage,
    value: &GuestCallValue,
    pointer_bytes: i64,
) -> Result<u64, String> {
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
pub fn encode_value(
    layout: &GuestValueLayout,
    value: &GuestCallValue,
    pointer_bytes: i64,
) -> Result<Vec<u8>, String> {
    validate_value_layout(layout, pointer_bytes)?;
    if let GuestValueLayout::Aggregate { layout: record } = layout {
        match value {
            GuestCallValue::Aggregate {
                layout: value_layout,
                bytes,
            } if value_layout.id == record.id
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
            GuestCallValue::Float32(v) if *storage == GuestStorage::Float32 => {
                return Ok(v.to_le_bytes().to_vec())
            }
            GuestCallValue::Float64(v) if *storage == GuestStorage::Float64 => {
                return Ok(v.to_le_bytes().to_vec())
            }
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
        return Ok(GuestCallValue::Aggregate {
            layout: record.clone(),
            bytes: bytes.to_vec(),
        });
    }
    let GuestValueLayout::Scalar { storage } = layout else {
        unreachable!()
    };
    let raw = |count: usize| -> Result<u64, String> {
        let mut value = 0u64;
        for index in 0..count {
            let byte = *bytes
                .get(index)
                .ok_or_else(|| "ABI value byte length differs from its layout".to_string())?;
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
        GuestStorage::Pointer => Ok(GuestCallValue::Pointer(pointer(raw(storage_bytes(
            *storage,
            pointer_bytes,
        ) as usize)?))),
    }
}

/// `encodeArgumentValue`: encode, then sign-extend to the argument size.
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
    let last = bytes.last().copied().unwrap_or(0);
    let signed = match layout {
        GuestValueLayout::Scalar { storage } => matches!(
            storage,
            GuestStorage::Int8 | GuestStorage::Int16 | GuestStorage::Int32 | GuestStorage::Int64
        ),
        GuestValueLayout::Aggregate { .. } => false,
    };
    let fill = if signed && (last & 0x80) != 0 {
        0xff
    } else {
        0
    };
    let mut extended = vec![fill; size];
    extended[..bytes.len()].copy_from_slice(&bytes);
    Ok(extended)
}
