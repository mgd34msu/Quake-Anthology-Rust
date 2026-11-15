// SPDX-License-Identifier: GPL-2.0-or-later
//! QVM mod item declarations.
//! Port of `src/content/mods/qvm-items.ts` (`readQvmModItems`,
//! `readQvmItemStorage`) and the `Qvm*Item*/QvmWeaponStage` shapes in
//! `src/contracts/qvm-mod-items.ts`.

use crate::item_icon::{read_item_icon_declaration, SourceItemIcon};
use crate::mod_aux::{read_item_actions, SourceItemActionCalls};
use crate::qvm_callbacks::{QvmInputPointer, QvmModSourceCall};
use crate::save_value::{namespaced, SaveFormatError, SaveReader};

/// `QvmItemField`
#[derive(Clone, Debug, PartialEq)]
pub struct QvmItemField {
    pub record: String,
    pub offset: i64,
}

fn qvm_item_field(reader: &SaveReader<'_>) -> Result<QvmItemField, SaveFormatError> {
    Ok(QvmItemField { record: reader.field("record")?.string()?, offset: reader.field("offset")?.integer(0)? })
}

/// `QvmItemTest`
#[derive(Clone, Debug, PartialEq)]
pub struct QvmItemTest {
    pub field: QvmItemField,
    pub mask: Option<i64>,
    pub comparison: String,
    pub value: i64,
}

fn qvm_item_test(reader: &SaveReader<'_>) -> Result<QvmItemTest, SaveFormatError> {
    Ok(QvmItemTest {
        field: qvm_item_field(&reader.field("field")?)?,
        mask: reader.field("mask")?.nullable(|value| value.integer(0))?,
        comparison: reader.field("comparison")?.choice(&["equals", "at-most"])?,
        value: reader.field("value")?.integer(i64::MIN)?,
    })
}

fn qvm_pointer(reader: &SaveReader<'_>) -> Result<QvmInputPointer, SaveFormatError> {
    let kind = reader.field("kind")?.choice(&["argument", "global"])?;
    let indirections = reader.field("indirections")?.list(|value| value.integer(0))?;
    let offset = reader.field("offset")?.integer(0)?;
    if kind == "argument" {
        Ok(QvmInputPointer::Argument { index: reader.field("index")?.integer(0)?, indirections, offset })
    } else {
        Ok(QvmInputPointer::Global { address: reader.field("address")?.integer(0)?, indirections, offset })
    }
}

/// `QvmWeaponActor`
#[derive(Clone, Debug, PartialEq)]
pub struct QvmWeaponActor {
    pub record: String,
    pub pointer: QvmInputPointer,
}

fn qvm_weapon_actor(reader: &SaveReader<'_>) -> Result<QvmWeaponActor, SaveFormatError> {
    Ok(QvmWeaponActor { record: reader.field("record")?.string()?, pointer: qvm_pointer(&reader.field("pointer")?)? })
}

/// `QvmItemCapacity`
#[derive(Clone, Debug, PartialEq)]
pub enum QvmItemCapacity {
    Constant { value: i64 },
    Field { field: QvmItemField },
    Source { instruction: i64, overrides: Vec<(i64, String, i64, i64)> },
}

fn qvm_capacity(reader: &SaveReader<'_>) -> Result<QvmItemCapacity, SaveFormatError> {
    match reader.field("kind")?.choice(&["constant", "field", "source"])?.as_str() {
        "constant" => Ok(QvmItemCapacity::Constant { value: reader.field("value")?.integer(0)? }),
        "field" => Ok(QvmItemCapacity::Field { field: qvm_item_field(&reader.field("field")?)? }),
        _ => Ok(QvmItemCapacity::Source {
            instruction: reader.field("instruction")?.integer(0)?,
            overrides: reader.field("overrides")?.list(|value| {
                Ok((
                    value.field("address")?.integer(0)?,
                    value.field("comparison")?.choice(&["equals", "not-equals"])?,
                    value.field("value")?.integer(i64::MIN)?,
                    value.field("instruction")?.integer(0)?,
                ))
            })?,
        }),
    }
}

/// `QvmItemStorage`
#[derive(Clone, Debug, PartialEq)]
pub enum QvmItemStorage {
    Counter { field: QvmItemField, item: String, capacity: QvmItemCapacity },
    Bits { field: QvmItemField, private_mask: i64, items: Vec<(String, i64)> },
}

/// `readQvmItemStorage`
pub fn read_qvm_item_storage(reader: &SaveReader<'_>) -> Result<QvmItemStorage, SaveFormatError> {
    let source = qvm_item_field(&reader.field("field")?)?;
    if reader.field("kind")?.choice(&["counter", "bits"])? == "counter" {
        Ok(QvmItemStorage::Counter {
            field: source,
            item: namespaced(&reader.field("item")?)?,
            capacity: qvm_capacity(&reader.field("capacity")?)?,
        })
    } else {
        Ok(QvmItemStorage::Bits {
            field: source,
            private_mask: reader.field("privateMask")?.integer(0)?,
            items: reader.field("items")?.list(|entry| {
                Ok((namespaced(&entry.field("item")?)?, entry.field("mask")?.integer(1)?))
            })?,
        })
    }
}

/// `QvmWeaponStage`
#[derive(Clone, Debug, PartialEq)]
pub struct QvmWeaponStage {
    pub dispatcher_entry: i64,
    pub dispatcher_actor: QvmWeaponActor,
    pub predicates: Vec<(i64, bool)>,
    pub settled: Vec<QvmItemTest>,
    pub selection_field: QvmItemField,
    pub selection_values: Vec<(i64, String)>,
    pub request_entry: i64,
    pub request_argument: i64,
    pub request_accepted: Vec<QvmItemTest>,
    pub continuation_entry: i64,
    pub continuation_actor: QvmWeaponActor,
    pub continuation_instruction: i64,
    pub original_taken: bool,
    pub continuation_when: Vec<QvmItemTest>,
    pub continuation_predicates: Vec<(i64, bool)>,
    pub projection_movement: QvmInputPointer,
    pub projection_byte_length: i64,
    pub projection_minimum: i64,
    pub projection_maximum: i64,
    pub projection_view_height: QvmItemField,
    pub projection_ground: QvmItemField,
    pub continuation_calls: Vec<(i64, QvmModSourceCall)>,
}

/// One item definition.
#[derive(Clone, Debug, PartialEq)]
pub enum QvmItemDefinition {
    Counter { item: String, label: String, icon: Option<SourceItemIcon>, admission: String, actions: Option<SourceItemActionCalls<QvmModSourceCall>> },
    Weapon { item: String, label: String, icon: Option<SourceItemIcon>, admission: String, actions: Option<SourceItemActionCalls<QvmModSourceCall>>, held: Option<crate::held_weapon_decl::HeldWeapon>, ammo: Option<String> },
}

/// `QvmModItems`
#[derive(Clone, Debug, PartialEq)]
pub struct QvmModItems {
    pub definitions: Vec<QvmItemDefinition>,
    pub storage: Vec<QvmItemStorage>,
    pub weapons: Option<QvmItemsWeapons>,
}

/// Weapons input + stage.
#[derive(Clone, Debug, PartialEq)]
pub struct QvmItemsWeapons {
    pub input_entry: i64,
    pub input_clock: QvmItemField,
    pub stage: QvmWeaponStage,
}

/// `readQvmModItems`
pub fn read_qvm_mod_items(
    reader: &SaveReader<'_>,
    read_call: impl Fn(&SaveReader<'_>) -> Result<QvmModSourceCall, SaveFormatError>,
) -> Result<QvmModItems, SaveFormatError> {
    let weapons_field = reader.field("weapons")?;
    Ok(QvmModItems {
        definitions: reader.field("definitions")?.list(|value| {
            let item = namespaced(&value.field("item")?)?;
            let label = value.field("label")?.string()?;
            let icon_field = value.field("icon")?;
            let icon = icon_field.nullable(|inner| read_item_icon_declaration(&inner))?;
            let admission = value.field("admission")?.choice(&["add", "replace-primary"])?;
            let actions_field = value.field("actions")?;
            let actions = if actions_field.raw().is_none() {
                None
            } else {
                Some(read_item_actions(&actions_field, |inner| read_call(inner))?)
            };
            if value.field("kind")?.choice(&["counter", "weapon"])? == "counter" {
                Ok(QvmItemDefinition::Counter { item, label, icon, admission, actions })
            } else {
                let held_field = value.field("held")?;
                let held = if held_field.raw().is_none() {
                    None
                } else {
                    let raw = held_field.raw().ok_or(SaveFormatError {
                        path: "held".to_string(),
                        message: "expected a held weapon declaration".to_string(),
                    })?;
                    Some(crate::held_weapon_decl::read_held_weapon_declaration(raw)?)
                };
                Ok(QvmItemDefinition::Weapon {
                    item,
                    label,
                    icon,
                    admission,
                    actions,
                    held,
                    ammo: value.field("ammo")?.nullable(|field| namespaced(&field))?,
                })
            }
        })?,
        storage: reader.field("storage")?.list(|entry| read_qvm_item_storage(&entry))?,
        weapons: if weapons_field.raw().is_none() {
            None
        } else {
            Some(read_qvm_items_weapons(&weapons_field, read_call)?)
        },
    })
}

fn read_qvm_items_weapons(
    weapons: &SaveReader<'_>,
    read_call: impl Fn(&SaveReader<'_>) -> Result<QvmModSourceCall, SaveFormatError>,
) -> Result<QvmItemsWeapons, SaveFormatError> {
    let stage = weapons.field("stage")?;
    let dispatcher = stage.field("dispatcher")?;
    let selection = stage.field("selection")?;
    let request = stage.field("request")?;
    let continuation = stage.field("continuation")?;
    let projection = continuation.field("projection")?;
    Ok(QvmItemsWeapons {
        input_entry: weapons.field("input")?.field("entry")?.integer(0)?,
        input_clock: qvm_item_field(&weapons.field("input")?.field("clock")?)?,
        stage: QvmWeaponStage {
            dispatcher_entry: dispatcher.field("entry")?.integer(0)?,
            dispatcher_actor: qvm_weapon_actor(&dispatcher.field("actor")?)?,
            predicates: stage.field("predicates")?.list(|value| {
                Ok((value.field("instruction")?.integer(0)?, value.field("unselected")?.boolean()?))
            })?,
            settled: stage.field("settled")?.list(|entry| qvm_item_test(&entry))?,
            selection_field: qvm_item_field(&selection.field("field")?)?,
            selection_values: selection.field("values")?.list(|value| {
                Ok((value.field("value")?.integer(i64::MIN)?, namespaced(&value.field("item")?)?))
            })?,
            request_entry: request.field("entry")?.integer(0)?,
            request_argument: request.field("argument")?.integer(0)?,
            request_accepted: request.field("accepted")?.list(|entry| qvm_item_test(&entry))?,
            continuation_entry: continuation.field("entry")?.integer(0)?,
            continuation_actor: qvm_weapon_actor(&continuation.field("actor")?)?,
            continuation_instruction: continuation.field("instruction")?.integer(0)?,
            original_taken: continuation.field("originalTaken")?.boolean()?,
            continuation_when: continuation.field("when")?.list(|entry| qvm_item_test(&entry))?,
            continuation_predicates: continuation.field("predicates")?.list(|value| {
                Ok((value.field("instruction")?.integer(0)?, value.field("unselected")?.boolean()?))
            })?,
            projection_movement: qvm_pointer(&projection.field("movement")?)?,
            projection_byte_length: projection.field("byteLength")?.integer(1)?,
            projection_minimum: projection.field("minimum")?.integer(0)?,
            projection_maximum: projection.field("maximum")?.integer(0)?,
            projection_view_height: qvm_item_field(&projection.field("viewHeight")?)?,
            projection_ground: qvm_item_field(&projection.field("ground")?)?,
            continuation_calls: continuation.field("calls")?.list(|value| {
                Ok((value.field("instruction")?.integer(0)?, read_call(&value.field("call")?)?))
            })?,
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::qvm_callbacks::read_qvm_source_call;
    use serde_json::{json, Value};

    fn read(value: &Value) -> Result<QvmModItems, SaveFormatError> {
        read_qvm_mod_items(&SaveReader::with_path(value, "mod"), read_qvm_source_call)
    }

    #[test]
    fn reads_counter_and_weapon_definitions() {
        let value = json!({
            "definitions": [
                {"kind": "counter", "item": "mod:shells", "label": "Shells", "admission": "add"},
                {"kind": "weapon", "item": "mod:shotgun", "label": "Shotgun", "admission": "replace-primary", "ammo": "mod:shells"}
            ],
            "storage": []
        });
        let decoded = read(&value).unwrap();
        assert_eq!(decoded.definitions.len(), 2);
        assert!(matches!(decoded.definitions[0], QvmItemDefinition::Counter { .. }));
        assert!(matches!(decoded.definitions[1], QvmItemDefinition::Weapon { .. }));
        let QvmItemDefinition::Weapon { ammo, .. } = &decoded.definitions[1] else {
            unreachable!()
        };
        assert_eq!(ammo.as_deref(), Some("mod:shells"));
    }

    #[test]
    fn reads_storage_kinds() {
        let value = json!({
            "definitions": [],
            "storage": [
                {"kind": "counter", "field": {"record": "entity", "offset": 0}, "item": "mod:shells", "capacity": {"kind": "constant", "value": 8}},
                {"kind": "bits", "field": {"record": "entity", "offset": 4}, "privateMask": 1, "items": [{"item": "mod:rocket", "mask": 2}]}
            ]
        });
        let decoded = read(&value).unwrap();
        assert!(matches!(decoded.storage[0], QvmItemStorage::Counter { .. }));
        assert!(matches!(decoded.storage[1], QvmItemStorage::Bits { .. }));
    }

    #[test]
    fn rejects_bad_admission() {
        let value = json!({
            "definitions": [{"kind": "counter", "item": "mod:x", "label": "X", "admission": "bogus"}],
            "storage": []
        });
        assert!(read(&value).is_err());
    }
}
