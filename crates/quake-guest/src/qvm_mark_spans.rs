// SPDX-License-Identifier: GPL-2.0-or-later
//! QVM mark-fragment span arithmetic.
//! Port of the pure span/stride validation of
//! `src/compat/qvm/client-mark-syscalls.ts` (`qvmClientMarkSyscall`):
//! input/output point records are 12 bytes, fragment records 8 bytes.

/// Validate a guest span against its allocation.
pub fn validate_span(
    allocation: Option<usize>,
    offset: i64,
    length: i64,
    name: &str,
) -> Result<(), String> {
    let Some(allocation) = allocation else {
        return Err(format!("QVM mark {name} requires a nonnull pointer"));
    };
    if offset < 0 || offset as usize + length as usize > allocation {
        return Err(format!("QVM mark {name} exceeds allocation"));
    }
    Ok(())
}

/// Is the span in bounds (nonnull and fully allocated)?
pub fn span_in_bounds(allocation: Option<usize>, offset: i64, length: i64) -> bool {
    validate_span(allocation, offset, length, "span").is_ok()
}

/// Byte offset of a point record.
pub fn point_offset(index: usize) -> usize {
    index * 12
}

/// Byte offset of a fragment record.
pub fn fragment_offset(index: usize) -> usize {
    index * 8
}

/// Span length for a run of point records.
pub fn points_length(count: usize) -> usize {
    count * 12
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_null_pointers() {
        assert_eq!(
            validate_span(None, 0, 12, "projection"),
            Err("QVM mark projection requires a nonnull pointer".to_string())
        );
        assert!(!span_in_bounds(None, 0, 12));
    }

    #[test]
    fn rejects_overruns() {
        assert!(validate_span(Some(12), 0, 12, "input points").is_ok());
        assert!(validate_span(Some(12), 1, 12, "input points").is_err());
        assert!(validate_span(Some(12), -1, 12, "input points").is_err());
        assert!(span_in_bounds(Some(24), 12, 12));
        assert!(!span_in_bounds(Some(24), 13, 12));
    }

    #[test]
    fn strides() {
        assert_eq!(point_offset(0), 0);
        assert_eq!(point_offset(3), 36);
        assert_eq!(fragment_offset(2), 16);
        assert_eq!(points_length(4), 48);
    }
}
