// SPDX-License-Identifier: GPL-2.0-or-later
//! Value guards.
//! Port of `src/network/common/value.ts` (`isUnknownArray`,
//! `isRecord`): value classification.

/// Value kinds for guard classification.
#[derive(Clone, Debug, PartialEq)]
pub enum ValueKind {
    Array(Vec<ValueKind>),
    Record(Vec<(String, ValueKind)>),
    String(String),
    Number(f64),
    Boolean(bool),
    Null,
    Stream,
}

/// `isUnknownArray`.
pub fn is_array(value: &ValueKind) -> bool {
    matches!(value, ValueKind::Array(_))
}

/// `isRecord`.
pub fn is_record(value: &ValueKind) -> bool {
    matches!(value, ValueKind::Record(_))
}

/// `isReadableStream`.
pub fn is_readable_stream(value: &ValueKind) -> bool {
    matches!(value, ValueKind::Stream)
}

/// Non-empty string check.
pub fn is_non_empty_string(value: &ValueKind) -> bool {
    matches!(value, ValueKind::String(text) if !text.is_empty())
}

/// Finite number check.
pub fn is_finite_number(value: &ValueKind) -> bool {
    matches!(value, ValueKind::Number(number) if number.is_finite())
}
