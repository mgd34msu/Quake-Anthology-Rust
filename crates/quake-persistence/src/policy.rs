// SPDX-License-Identifier: GPL-2.0-or-later
//! Armor/inventory policy codecs.
//! Port of the `readRegularArmor`/`readInventoryEntry` policy branches.

use serde_json::{json, Value};

use crate::save_value::SaveFormatError;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CountPolicy {
    Stack,
    SourceCounter { arithmetic: String },
}

pub fn encode_count_policy(policy: &CountPolicy) -> Value {
    match policy {
        CountPolicy::Stack => json!({"kind": "stack"}),
        CountPolicy::SourceCounter { arithmetic } => json!({
            "kind": "source-counter",
            "arithmetic": arithmetic,
        }),
    }
}

pub fn decode_count_policy(value: &Value, path: &str) -> Result<CountPolicy, SaveFormatError> {
    let kind = value
        .get("kind")
        .and_then(|v| v.as_str())
        .ok_or_else(|| SaveFormatError {
            path: format!("{}.kind", path),
            message: "expected a string".to_string(),
        })?;
    match kind {
        "stack" => Ok(CountPolicy::Stack),
        "source-counter" => {
            let arithmetic = value
                .get("arithmetic")
                .and_then(|v| v.as_str())
                .ok_or_else(|| SaveFormatError {
                    path: format!("{}.arithmetic", path),
                    message: "expected a string".to_string(),
                })?
                .to_string();
            if !["binary32", "binary64", "int32"].contains(&arithmetic.as_str()) {
                return Err(SaveFormatError {
                    path: format!("{}.arithmetic", path),
                    message: "expected binary32, binary64, or int32".to_string(),
                });
            }
            Ok(CountPolicy::SourceCounter { arithmetic })
        }
        _ => Err(SaveFormatError {
            path: format!("{}.kind", path),
            message: "expected stack or source-counter".to_string(),
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips() {
        let policy = CountPolicy::SourceCounter {
            arithmetic: "binary32".to_string(),
        };
        let encoded = encode_count_policy(&policy);
        assert_eq!(decode_count_policy(&encoded, "policy").unwrap(), policy);
        assert_eq!(
            decode_count_policy(&json!({"kind": "stack"}), "policy").unwrap(),
            CountPolicy::Stack
        );
    }

    #[test]
    fn rejects_bad_arithmetic() {
        assert!(decode_count_policy(
            &json!({"kind": "source-counter", "arithmetic": "float"}),
            "p"
        )
        .is_err());
    }
}
