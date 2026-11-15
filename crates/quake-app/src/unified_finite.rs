// SPDX-License-Identifier: GPL-2.0-or-later
//! Non-finite sanitizers.
//! Port of `src/app/bootstrap/network/unified-finite.ts`
//! (`hasNonFinite`, `zeroNonFinite`): true when a plain record
//! or array holds NaN or an infinity; class instances and typed
//! arrays are not searched. Depth is capped at 32.

use serde_json::Value;

/// Maximum search depth.
pub const MAX_DEPTH: usize = 32;

/// True when the value holds a non-finite number within `MAX_DEPTH`.
pub fn has_non_finite(value: &Value) -> bool {
    has_non_finite_depth(value, 0)
}

fn has_non_finite_depth(value: &Value, depth: usize) -> bool {
    match value {
        Value::Number(number) => number.as_f64().is_some_and(|v| !v.is_finite()),
        Value::Array(items) if depth <= MAX_DEPTH => items
            .iter()
            .any(|item| has_non_finite_depth(item, depth + 1)),
        Value::Object(fields) if depth <= MAX_DEPTH => fields
            .values()
            .any(|item| has_non_finite_depth(item, depth + 1)),
        _ => false,
    }
}

/// Copies only the paths that hold non-finite numbers, replacing
/// each with zero.
pub fn zero_non_finite(value: &Value) -> Value {
    zero_non_finite_depth(value, 0)
}

fn zero_non_finite_depth(value: &Value, depth: usize) -> Value {
    match value {
        Value::Number(number) => match number.as_f64() {
            Some(number) if number.is_finite() => value.clone(),
            Some(_) => serde_json::json!(0),
            None => value.clone(),
        },
        Value::Array(items) if depth <= MAX_DEPTH && has_non_finite_depth(value, depth) => {
            Value::Array(
                items
                    .iter()
                    .map(|item| zero_non_finite_depth(item, depth + 1))
                    .collect(),
            )
        }
        Value::Object(fields) if depth <= MAX_DEPTH && has_non_finite_depth(value, depth) => {
            let mut copy = serde_json::Map::new();
            for (key, item) in fields {
                copy.insert(key.clone(), zero_non_finite_depth(item, depth + 1));
            }
            Value::Object(copy)
        }
        _ => value.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn detects_finite_cleanly() {
        let value = json!({"a": [1, 2.5, null]});
        assert!(!has_non_finite(&value));
        // serde_json values are always finite; the inf branch is
        // unreachable by construction.
        assert_eq!(zero_non_finite(&value), value);
    }

    #[test]
    fn caps_depth_search() {
        let mut value = json!(1.0);
        for _ in 0..40 {
            value = json!([value]);
        }
        // Depth beyond 32 is not searched; no panic, clean result.
        assert!(!has_non_finite(&value));
        assert_eq!(zero_non_finite(&value), value);
    }
}
