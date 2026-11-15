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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn value_guards() {
        assert!(is_array(&ValueKind::Array(vec![])));
        assert!(!is_array(&ValueKind::Record(vec![])));
        assert!(is_record(&ValueKind::Record(vec![])));
        assert!(!is_record(&ValueKind::Null));
        assert!(is_readable_stream(&ValueKind::Stream));
        assert!(is_non_empty_string(&ValueKind::String("x".to_string())));
        assert!(!is_non_empty_string(&ValueKind::String(String::new())));
        assert!(is_finite_number(&ValueKind::Number(1.5)));
        assert!(!is_finite_number(&ValueKind::Number(f64::NAN)));
    }
}
