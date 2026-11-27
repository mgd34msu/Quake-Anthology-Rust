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
