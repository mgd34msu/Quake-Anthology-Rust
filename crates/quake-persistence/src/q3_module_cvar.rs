// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 module cvar values.
//! Port of `src/content/q3/base/game/save-module-values.ts`
//! (`readModuleCvar`, `captureModuleCvar`, `readModuleEntity`).
//! The entity lookup lives here because persistence depends on
//! content (the pool) but not vice versa.

use serde_json::Value;

use quake_content::game_state::{EntityPool, GameEntity};

use crate::save_value::{SaveFormatError, SaveReader};

/// Cvar snapshot.
#[derive(Clone, Debug, PartialEq)]
pub struct ModuleCvar {
    pub name: String,
    pub value: String,
    pub reset_value: String,
    pub latched_value: Option<String>,
    pub flags: i64,
    pub modified: bool,
    pub modification_count: i64,
    pub numeric_value: f64,
    pub integer_value: i64,
}

/// Port of `readModuleCvar`.
pub fn read_module_cvar(reader: &SaveReader<'_>) -> Result<ModuleCvar, SaveFormatError> {
    Ok(ModuleCvar {
        name: reader.field("name")?.string()?,
        value: reader.field("value")?.string()?,
        reset_value: reader.field("resetValue")?.string()?,
        latched_value: reader.field("latchedValue")?.nullable(|value| value.string())?,
        flags: reader.field("flags")?.integer(0)?,
        modified: reader.field("modified")?.boolean()?,
        modification_count: reader.field("modificationCount")?.integer(0)?,
        numeric_value: reader.field("numericValue")?.number()?,
        integer_value: reader.field("integerValue")?.integer(0)?,
    })
}

/// Port of `readModuleEntity`: read a slot and resolve it in the pool.
pub fn read_module_entity<'a>(
    reader: &SaveReader<'_>,
    pool: &'a EntityPool,
) -> Result<&'a GameEntity, SaveFormatError> {
    let slot = reader.integer(0)?;
    if slot > 1023 {
        return reader.fail("module source entity slot exceeds table extent");
    }
    match pool.get(slot as i32) {
        Some(entity) => Ok(entity),
        None => reader.fail("module references an absent source entity slot"),
    }
}

/// Port of `captureModuleCvar`.
pub fn capture_module_cvar(value: &ModuleCvar) -> Value {
    serde_json::json!({
        "name": value.name,
        "value": value.value,
        "resetValue": value.reset_value,
        "latchedValue": value.latched_value,
        "flags": value.flags,
        "modified": value.modified,
        "modificationCount": value.modification_count,
        "numericValue": value.numeric_value,
        "integerValue": value.integer_value
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn round_trips_snapshot() {
        let value = json!({
            "name": "com_speed",
            "value": "2.5",
            "resetValue": "2.5",
            "latchedValue": null,
            "flags": 0,
            "modified": true,
            "modificationCount": 1,
            "numericValue": 2.5,
            "integerValue": 2
        });
        let decoded = read_module_cvar(&SaveReader::with_path(&value, "cvar")).unwrap();
        assert_eq!(decoded.name, "com_speed");
        assert_eq!(capture_module_cvar(&decoded), value);
    }

    #[test]
    fn reads_module_entity_slot() {
        let pool = EntityPool::new("q3", 1);
        let value = json!(7);
        let entity = read_module_entity(&SaveReader::with_path(&value, "entity"), &pool).unwrap();
        assert_eq!(entity.slot, 7);
        let big = json!(2048);
        assert!(read_module_entity(&SaveReader::with_path(&big, "entity"), &pool).is_err());
    }
}
