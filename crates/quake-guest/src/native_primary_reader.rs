// SPDX-License-Identifier: GPL-2.0-or-later
//! Native primary save-reader value validators.
//! Pure cores of `nativeOffset` and `nativeRegion` from
//! `src/compat/q2/native-primary-reader.ts`: PE address-space bounds
//! and non-empty source regions.

/// `nativeOffset`: offsets must fit the 32-bit PE address space.
pub fn native_offset(value: i64) -> Result<i64, String> {
    if value > 0xffff_ffff {
        return Err("native offset exceeds PE address space".to_string());
    }
    if value < 0 {
        return Err("native offset exceeds PE address space".to_string());
    }
    Ok(value)
}

/// `nativeRegion`: a source region must contain instructions.
pub fn native_region(entry: i64, join: i64) -> Result<(i64, i64), String> {
    let entry = native_offset(entry)?;
    let join = native_offset(join)?;
    if entry == join {
        return Err("source region must contain instructions".to_string());
    }
    Ok((entry, join))
}

/// Scalar storage names.
pub fn is_native_scalar(name: &str) -> bool {
    matches!(
        name,
        "int8" | "uint8" | "int16" | "uint16" | "int32" | "uint32" | "int64" | "uint64" | "float32" | "float64"
    )
}

/// Guest register names.
pub fn is_native_register(name: &str) -> bool {
    matches!(
        name,
        "rax" | "rcx" | "rdx" | "rbx" | "rsp" | "rbp" | "rsi" | "rdi" | "r8" | "r9" | "r10" | "r11" | "r12"
            | "r13" | "r14" | "r15"
    )
}

/// Record names.
pub fn is_native_record(name: &str) -> bool {
    matches!(name, "entity" | "client" | "image")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offset_bounds() {
        assert_eq!(native_offset(0).unwrap(), 0);
        assert_eq!(native_offset(0xffff_ffff).unwrap(), 0xffff_ffff);
        assert_eq!(native_offset(0x1_0000_0000).unwrap_err(), "native offset exceeds PE address space");
        assert!(native_offset(-1).is_err());
    }

    #[test]
    fn region_must_contain_instructions() {
        assert_eq!(native_region(0x100, 0x110).unwrap(), (0x100, 0x110));
        assert_eq!(native_region(0x100, 0x100).unwrap_err(), "source region must contain instructions");
        assert!(native_region(0x1_0000_0000, 0).is_err());
    }

    #[test]
    fn name_tables() {
        assert!(is_native_scalar("int32"));
        assert!(is_native_scalar("float64"));
        assert!(!is_native_scalar("pointer"));
        assert!(is_native_register("r15"));
        assert!(is_native_register("rsp"));
        assert!(!is_native_register("r16"));
        assert!(is_native_record("client"));
        assert!(!is_native_record("server"));
    }
}
