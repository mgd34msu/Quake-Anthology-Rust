// SPDX-License-Identifier: GPL-2.0-or-later
//! Guest/mod session + consumption records.
//! Port of `readGuest`/`readModSession`/consumption in
//! `src/persistence/save-image.ts`.

use serde_json::{json, Value};

use crate::save_value::SaveFormatError;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GuestRecord {
    pub provider: String,
    pub entry: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConsumptionRecord {
    pub axis: String,
    pub requested: String,
    pub outcome: String,
}

pub fn parse_guest(value: &Value, path: &str) -> Result<GuestRecord, SaveFormatError> {
    let provider = value
        .get("provider")
        .and_then(|v| v.as_str())
        .ok_or_else(|| SaveFormatError {
            path: format!("{}.provider", path),
            message: "expected a string".to_string(),
        })?
        .to_string();
    let entry = value
        .get("entry")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    Ok(GuestRecord { provider, entry })
}

pub fn parse_consumption(value: &Value, path: &str) -> Result<ConsumptionRecord, SaveFormatError> {
    let axis = value
        .get("axis")
        .and_then(|v| v.as_str())
        .ok_or_else(|| SaveFormatError {
            path: format!("{}.axis", path),
            message: "expected a string".to_string(),
        })?;
    if !["enemies", "movement", "character"].contains(&axis) {
        return Err(SaveFormatError {
            path: format!("{}.axis", path),
            message: "expected enemies, movement, or character".to_string(),
        });
    }
    let outcome = value
        .get("outcome")
        .and_then(|v| v.as_str())
        .ok_or_else(|| SaveFormatError {
            path: format!("{}.outcome", path),
            message: "expected a string".to_string(),
        })?;
    if !["honored", "partial", "guest-native"].contains(&outcome) {
        return Err(SaveFormatError {
            path: format!("{}.outcome", path),
            message: "expected honored, partial, or guest-native".to_string(),
        });
    }
    Ok(ConsumptionRecord {
        axis: axis.to_string(),
        requested: value
            .get("requested")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        outcome: outcome.to_string(),
    })
}

pub fn encode_guest(record: &GuestRecord) -> Value {
    json!({"provider": record.provider, "entry": record.entry})
}

pub fn encode_consumption(record: &ConsumptionRecord) -> Value {
    json!({
        "axis": record.axis,
        "requested": record.requested,
        "outcome": record.outcome,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guest_round_trips() {
        let record = GuestRecord {
            provider: "q3:qvm".to_string(),
            entry: "vmMain".to_string(),
        };
        let encoded = encode_guest(&record);
        assert_eq!(parse_guest(&encoded, "guest").unwrap(), record);
    }

    #[test]
    fn consumption_round_trips() {
        let record = ConsumptionRecord {
            axis: "movement".to_string(),
            requested: "q3:pmove".to_string(),
            outcome: "honored".to_string(),
        };
        let encoded = encode_consumption(&record);
        assert_eq!(parse_consumption(&encoded, "consumption").unwrap(), record);
        assert!(parse_consumption(
            &json!({"axis": "bad", "requested": "x", "outcome": "honored"}),
            "c"
        )
        .is_err());
    }
}
