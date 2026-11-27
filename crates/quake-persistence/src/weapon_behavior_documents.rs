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
    reader
        .field("profiles")?
        .list(|entry| Ok(entry.raw().cloned().unwrap_or(Value::Null)))
}
