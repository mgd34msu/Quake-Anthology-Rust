// SPDX-License-Identifier: GPL-2.0-or-later
//! Weapon behavior documents.
//! Ports of `readNativeWeaponBehaviorDocument`
//! (`src/content/catalog/native-weapon-behaviors.ts`) and
//! `readQvmWeaponBehaviorDocument`
//! (`src/content/catalog/qvm-weapon-behaviors.ts`).

use crate::save_value::{SaveFormatError, SaveReader};
use serde_json::Value;

/// `readNativeWeaponBehaviorDocument`.
pub fn read_native_weapon_behavior_document(bytes: &[u8]) -> Result<Vec<Value>, SaveFormatError> {
    read_document(bytes, "native-weapon-behaviors.json")
}

/// `readQvmWeaponBehaviorDocument`.
pub fn read_qvm_weapon_behavior_document(bytes: &[u8]) -> Result<Vec<Value>, SaveFormatError> {
    read_document(bytes, "qvm-weapon-behaviors.json")
}

fn read_document(bytes: &[u8], path: &str) -> Result<Vec<Value>, SaveFormatError> {
    let text = std::str::from_utf8(bytes).map_err(|_| SaveFormatError {
        path: String::new(),
        message: "expected UTF-8 JSON".to_string(),
    })?;
    let value: Value = serde_json::from_str(text).map_err(|_| SaveFormatError {
        path: String::new(),
        message: "expected JSON".to_string(),
    })?;
    let reader = SaveReader::with_path(&value, path);
    reader.field("version")?.literal_i64(1)?;
    reader.field("profiles")?.list(|entry| Ok(entry.raw().cloned().unwrap_or(Value::Null)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_profiles_verbatim() {
        let bytes = br#"{"version": 1, "profiles": [{"artifactPath": "p.dll"}, 3, "x", null]}"#;
        let native = read_native_weapon_behavior_document(bytes).unwrap();
        let qvm = read_qvm_weapon_behavior_document(bytes).unwrap();
        let expected = vec![json!({"artifactPath": "p.dll"}), json!(3), json!("x"), Value::Null];
        assert_eq!(native, expected);
        assert_eq!(qvm, expected);
    }

    #[test]
    fn rejects_bad_documents() {
        assert!(read_native_weapon_behavior_document(br#"{"version": 2, "profiles": []}"#).is_err());
        assert!(read_qvm_weapon_behavior_document(b"not json").is_err());
        assert!(read_native_weapon_behavior_document(&[0xff, 0xfe]).is_err());
        assert!(read_qvm_weapon_behavior_document(br#"{"version": 1}"#).is_err());
        assert!(read_native_weapon_behavior_document(br#"{"version": 1, "profiles": {}}"#).is_err());
        assert!(read_qvm_weapon_behavior_document(br#"[1, 2]"#).is_err());
        let profiles = read_native_weapon_behavior_document(br#"{"version": 1, "profiles": []}"#).unwrap();
        assert!(profiles.is_empty());
    }
}
