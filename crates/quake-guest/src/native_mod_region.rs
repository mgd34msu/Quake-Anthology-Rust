// SPDX-License-Identifier: GPL-2.0-or-later
//! Native mod protection region validation.
//! Pure core of `validateNativeModRegion` from
//! `src/compat/q2/native-mod-region.ts`: frame boundary sanity,
//! stack alignment, register/SIMD/stack extent checks, and input
//! overlap detection.

/// Scalar storage.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scalar {
    Int8,
    Uint8,
    Int16,
    Uint16,
    Int32,
    Uint32,
    Float32,
    Int64,
    Uint64,
    Float64,
}

/// Region storage: scalars plus pointers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Storage {
    Scalar(Scalar),
    Pointer,
}

fn storage_bytes(storage: Storage, pointer_bytes: i64) -> i64 {
    match storage {
        Storage::Scalar(Scalar::Int8 | Scalar::Uint8) => 1,
        Storage::Scalar(Scalar::Int16 | Scalar::Uint16) => 2,
        Storage::Scalar(Scalar::Int32 | Scalar::Uint32 | Scalar::Float32) => 4,
        Storage::Scalar(Scalar::Int64 | Scalar::Uint64 | Scalar::Float64) => 8,
        Storage::Pointer => pointer_bytes,
    }
}

/// Region location.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Location {
    Register { register: &'static str, storage: Storage },
    Simd { index: i64, offset: i64, storage: Scalar },
    Stack { offset: i64, storage: Storage },
}

/// Source-region frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Frame {
    pub entry: i64,
    pub exit: i64,
    pub stack_bytes: i64,
    pub argument_bytes: i64,
}

/// Protection region declaration subset the validator consumes.
#[derive(Clone, Debug, PartialEq)]
pub struct Region {
    pub frame: Frame,
    pub entry: i64,
    pub join: i64,
    pub inputs: Vec<Location>,
    pub result: Location,
    pub result_storage: Storage,
    pub call_skips: i64,
}

fn is_high_register(register: &str) -> bool {
    // GPRs above the 32-bit bank: r8..r15 (not rax..rdi)
    matches!(
        register,
        "r8" | "r9" | "r10" | "r11" | "r12" | "r13" | "r14" | "r15"
    )
}

/// `validateNativeModRegion`.
pub fn validate_native_mod_region(region: &Region, pointer_bytes: i64) -> Result<(), String> {
    let boundaries = [region.frame.entry, region.entry, region.join, region.frame.exit];
    if boundaries.iter().any(|value| *value < 0)
        || boundaries.iter().collect::<std::collections::HashSet<_>>().len() != 4
        || [region.frame.stack_bytes, region.frame.argument_bytes]
            .iter()
            .any(|value| *value < 0 || value % pointer_bytes != 0)
        || region.call_skips != 0
        || region.result_storage == Storage::Pointer
    {
        return Err("Invalid standalone native region frame".to_string());
    }

    let extent = |location: &Location| -> Result<(String, i64, i64), String> {
        match *location {
            Location::Register { register, storage } => {
                let length = storage_bytes(storage, pointer_bytes);
                if pointer_bytes == 4 && (length > 4 || is_high_register(register)) {
                    return Err("Native region register exceeds the source architecture".to_string());
                }
                Ok((register.to_string(), 0, length))
            }
            Location::Simd { index, offset, storage } => {
                let length = storage_bytes(Storage::Scalar(storage), pointer_bytes);
                let max_index = if pointer_bytes == 4 { 8 } else { 16 };
                if index < 0 || index >= max_index || offset < 0 || offset + length > 16 {
                    return Err("Native region SIMD field exceeds its register".to_string());
                }
                Ok(("simd".to_string(), index * 16 + offset, length))
            }
            Location::Stack { offset, storage } => {
                let length = storage_bytes(storage, pointer_bytes);
                if offset < 0 {
                    return Err("Invalid native region field offset".to_string());
                }
                if offset + length > region.frame.stack_bytes + pointer_bytes + region.frame.argument_bytes
                    || (offset < region.frame.stack_bytes + pointer_bytes
                        && offset + length > region.frame.stack_bytes)
                {
                    return Err("Native region field exceeds its frame or overlaps the return address".to_string());
                }
                Ok(("stack".to_string(), offset, length))
            }
        }
    };

    let mut ranges = Vec::with_capacity(region.inputs.len());
    for input in &region.inputs {
        ranges.push(extent(input)?);
    }
    extent(&region.result)?;
    for (index, range) in ranges.iter().enumerate() {
        if ranges[..index].iter().any(|previous| {
            previous.0 == range.0
                && range.1 < previous.1 + previous.2
                && previous.1 < range.1 + range.2
        }) {
            return Err("Native region inputs overlap".to_string());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn valid_region() -> Region {
        Region {
            frame: Frame { entry: 100, exit: 200, stack_bytes: 8, argument_bytes: 16 },
            entry: 110,
            join: 190,
            inputs: vec![
                Location::Register { register: "rax", storage: Storage::Scalar(Scalar::Int32) },
                Location::Stack { offset: 0, storage: Storage::Scalar(Scalar::Int32) },
            ],
            result: Location::Register { register: "rax", storage: Storage::Scalar(Scalar::Int32) },
            result_storage: Storage::Scalar(Scalar::Int32),
            call_skips: 0,
        }
    }

    #[test]
    fn valid_region_passes() {
        assert!(validate_native_mod_region(&valid_region(), 8).is_ok());
        assert!(validate_native_mod_region(&valid_region(), 4).is_ok());
    }

    #[test]
    fn frame_checks_reject() {
        let mut region = valid_region();
        region.entry = 100; // duplicates frame.entry
        assert_eq!(validate_native_mod_region(&region, 8).unwrap_err(), "Invalid standalone native region frame");
        let mut region = valid_region();
        region.frame.stack_bytes = 7; // not pointer-aligned
        assert!(validate_native_mod_region(&region, 8).is_err());
        let mut region = valid_region();
        region.result_storage = Storage::Pointer;
        assert!(validate_native_mod_region(&region, 8).is_err());
        let mut region = valid_region();
        region.call_skips = 1;
        assert!(validate_native_mod_region(&region, 8).is_err());
        let mut region = valid_region();
        region.join = -1;
        assert!(validate_native_mod_region(&region, 8).is_err());
    }

    #[test]
    fn register_and_simd_extents() {
        let mut region = valid_region();
        region.inputs[0] = Location::Register { register: "r8", storage: Storage::Scalar(Scalar::Int32) };
        assert!(validate_native_mod_region(&region, 4).is_err());
        region.inputs[0] = Location::Register { register: "r8", storage: Storage::Scalar(Scalar::Int32) };
        assert!(validate_native_mod_region(&region, 8).is_ok());
        region.inputs[0] = Location::Simd { index: 15, offset: 12, storage: Scalar::Int32 };
        assert!(validate_native_mod_region(&region, 8).is_ok()); // 12+4 = 16, fits exactly
        region.inputs[0] = Location::Simd { index: 15, offset: 13, storage: Scalar::Int32 };
        assert!(validate_native_mod_region(&region, 8).is_err()); // 13+4 = 17 > 16
        region.inputs[0] = Location::Simd { index: 16, offset: 0, storage: Scalar::Int32 };
        assert!(validate_native_mod_region(&region, 8).is_err());
    }

    #[test]
    fn stack_return_address_gap_and_overlap() {
        let mut region = valid_region();
        // offset 6 with len 4 crosses the return address at [8, 12) on 64-bit (stackBytes=8, ptr=8)
        region.inputs[1] = Location::Stack { offset: 6, storage: Storage::Scalar(Scalar::Int32) };
        assert_eq!(validate_native_mod_region(&region, 8).unwrap_err(), "Native region field exceeds its frame or overlaps the return address");
        // overlapping stack inputs
        region.inputs[1] = Location::Stack { offset: 0, storage: Storage::Scalar(Scalar::Int32) };
        region.inputs.push(Location::Stack { offset: 2, storage: Storage::Scalar(Scalar::Int16) });
        assert_eq!(validate_native_mod_region(&region, 8).unwrap_err(), "Native region inputs overlap");
    }
}
