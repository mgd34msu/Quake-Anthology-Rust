// SPDX-License-Identifier: GPL-2.0-or-later
//! QVM weapon behavior documents.
//! Port of `readQvmWeaponBehaviorDocument` from
//! `src/content/catalog/qvm-weapon-behaviors.ts`: fatal-UTF-8 JSON,
//! version literal 1, then the profiles list (raw declarations).

use crate::save_value::{SaveFormatError, SaveReader};
use serde_json::Value;

/// `readQvmWeaponBehaviorDocument`: the raw profile declarations of a
/// `qvm-weapon-behaviors.json` document.
pub fn read_qvm_weapon_behavior_document(bytes: &[u8]) -> Result<Vec<Value>, SaveFormatError> {
    let text = String::from_utf8(bytes.to_vec()).map_err(|_| SaveFormatError {
        path: "json".to_string(),
        message: "declaration is not valid UTF-8".to_string(),
    })?;
    let value: Value = serde_json::from_str(&text).map_err(|_| SaveFormatError {
        path: "json".to_string(),
        message: "declaration is not valid JSON".to_string(),
    })?;
    let reader = SaveReader::with_path(&value, "qvm-weapon-behaviors.json");
    reader.field("version")?.literal_i64(1)?;
    reader
        .field("profiles")?
        .list(|entry| Ok(entry.raw().cloned().unwrap_or(Value::Null)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_profiles() {
        let bytes = serde_json::to_vec(&json!({
            "version": 1,
            "profiles": [{"id": "a"}, {"id": "b", "extra": true}]
        }))
        .unwrap();
        let profiles = read_qvm_weapon_behavior_document(&bytes).unwrap();
        assert_eq!(profiles.len(), 2);
        assert_eq!(profiles[0]["id"], "a");
        assert_eq!(profiles[1]["extra"], true);
    }

    #[test]
    fn rejects_bad_documents() {
        assert!(read_qvm_weapon_behavior_document(b"\xff\xfe").is_err());
        let bytes = serde_json::to_vec(&json!({"version": 2, "profiles": []})).unwrap();
        assert!(read_qvm_weapon_behavior_document(&bytes).is_err());
        assert!(read_qvm_weapon_behavior_document(b"{not json").is_err());
    }
}
