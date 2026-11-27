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
