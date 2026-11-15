// SPDX-License-Identifier: GPL-2.0-or-later
//! Source item definitions.
//! Port of the `definition` decoder of
//! `src/persistence/source-items.ts` (source item admission
//! rows): counter and weapon declarations with sources,
//! icons, and optional held-weapon bindings.

use serde_json::Value;

use crate::held_weapon_decl::read_held_weapon_declaration;
use crate::item_icon::read_source_item_icon;
use crate::recipe::read_provider;
use crate::save_value::{namespaced, SaveFormatError, SaveReader};

/// Source item definition.
#[derive(Clone, Debug, PartialEq)]
pub struct SourceItemDefinition {
    pub item: String,
    pub label: String,
    pub source: String,
    pub source_content: String,
    pub icon: Option<crate::item_icon::WeaponHudIcon>,
    pub actions: Option<Vec<String>>,
    pub kind: String,
    pub held: Option<crate::held_weapon_decl::HeldWeapon>,
    pub ammo: Option<Option<String>>,
}

/// `definition` in `source-items.ts`.
pub fn read_source_item_definition(
    reader: &SaveReader<'_>,
) -> Result<SourceItemDefinition, SaveFormatError> {
    let source = read_provider(&reader.field("source")?)?;
    let icon_reader = reader.field("icon")?;
    let icon = match icon_reader.raw() {
        None | Some(Value::Null) => None,
        Some(_) => Some(read_source_item_icon(&icon_reader, &source.content)?),
    };
    let actions_reader = reader.field("actions")?;
    let actions = match actions_reader.raw() {
        None => None,
        Some(_) => Some(actions_reader.list(|action| action.choice(&["use", "drop"]))?),
    };
    if let Some(actions) = &actions {
        let mut distinct = actions.clone();
        distinct.sort();
        distinct.dedup();
        if actions.is_empty() || distinct.len() != actions.len() {
            return reader.fail("Source item actions are empty or duplicated");
        }
    }
    let label = reader.field("label")?.string()?;
    if label.is_empty() {
        return reader.fail("source item label is empty");
    }
    let item = namespaced(&reader.field("item")?)?;
    let kind = reader.field("kind")?.choice(&["counter", "weapon"])?;
    match kind.as_str() {
        "counter" => Ok(SourceItemDefinition {
            item,
            label,
            source: source.provider,
            source_content: source.content,
            icon,
            actions,
            kind: "counter".to_string(),
            held: None,
            ammo: None,
        }),
        _ => {
            let held_reader = reader.field("held")?;
            let held = match held_reader.raw() {
                None => None,
                Some(value) => Some(read_held_weapon_declaration(value)?),
            };
            let ammo_reader = reader.field("ammo")?;
            let ammo = match ammo_reader.raw() {
                Some(Value::Null) => Some(None),
                _ => Some(Some(namespaced(&ammo_reader)?)),
            };
            Ok(SourceItemDefinition {
                item,
                label,
                source: source.provider,
                source_content: source.content,
                icon,
                actions,
                kind: "weapon".to_string(),
                held,
                ammo,
            })
        }
    }
}


/// One source items record (`SourceItems` in `source-items.ts`).
#[derive(Clone, Debug, PartialEq)]
pub struct SourceItems {
    pub actor: crate::save_image::SavedActorId,
    pub owner: String,
    pub primary: Vec<crate::armor::InventoryEntry>,
    pub groups: Vec<SourceItemGroup>,
}

/// One owner group of admissions.
#[derive(Clone, Debug, PartialEq)]
pub struct SourceItemGroup {
    pub owner: String,
    pub items: Vec<SourceItemAdmission>,
}

/// One admission row.
#[derive(Clone, Debug, PartialEq)]
pub struct SourceItemAdmission {
    pub definition: SourceItemDefinition,
    pub admission: String,
}

/// Effective inventory rows for one actor.
#[derive(Clone, Debug, PartialEq)]
pub struct InventoryRows {
    pub actor: crate::save_image::SavedActorId,
    pub entries: Vec<crate::armor::InventoryEntry>,
}

fn actor_key(actor: &crate::save_image::SavedActorId) -> String {
    format!("{}/{}", actor.slot, actor.generation)
}

/// `readSourceItems` in `persistence/source-items.ts`.
pub fn read_source_items(
    providers: &[crate::save_image::ProviderCheckpoint],
    inventories: &[InventoryRows],
) -> Result<Vec<SourceItems>, SaveFormatError> {
    let schema = "world:source-items";
    let records: Vec<&crate::save_image::ProviderCheckpoint> = providers
        .iter()
        .filter(|provider| provider.schema == schema)
        .collect();
    if records.len() > 1
        || records
            .first()
            .is_some_and(|record| record.provider != "world:gameplay" || record.version != 1)
    {
        return Err(SaveFormatError {
            path: schema.to_string(),
            message: "unsupported or duplicate source item checkpoint".to_string(),
        });
    }
    let Some(record) = records.first() else {
        return Ok(Vec::new());
    };
    let value = crate::save_value::decode_checkpoint_value(&record.bytes)?;
    let mut actors = std::collections::HashSet::new();
    let mut out = Vec::new();
    let reader = SaveReader::with_path(&value, schema);
    let entries = reader.list(|item| Ok(item))?;
    for item in entries {
        let actor = crate::q1_foundation::read_saved_actor(&item.field("actor")?)?;
        let owner = namespaced(&item.field("owner")?)?;
        let primary = item
            .field("primary")?
            .list(|value| crate::armor::read_inventory_entry(&value))?;
        let primary_items: std::collections::HashSet<&str> =
            primary.iter().map(|entry| entry.item.as_str()).collect();
        if actors.contains(&actor_key(&actor)) || primary_items.len() != primary.len() {
            return Err(SaveFormatError {
                path: schema.to_string(),
                message: "duplicate primary inventory or actor".to_string(),
            });
        }
        actors.insert(actor_key(&actor));
        let groups = item
            .field("groups")?
            .list(|group| {
                let provider = namespaced(&group.field("owner")?)?;
                let admissions = group.field("items")?.list(|entry| {
                    let definition = read_source_item_definition(&entry.field("definition")?)?;
                    let admission = entry.field("admission")?.choice(&["add", "replace-primary"])?;
                    Ok(SourceItemAdmission {
                        definition,
                        admission,
                    })
                })?;
                if admissions.is_empty() {
                    return Err(SaveFormatError {
                        path: "group".to_string(),
                        message: "empty source item group".to_string(),
                    });
                }
                Ok(SourceItemGroup {
                    owner: provider,
                    items: admissions,
                })
            })?;
        // Admission validation runs after the list closes (Fn closures
        // cannot mutate the seen-item set).
        let mut items = std::collections::HashSet::new();
        for group in &groups {
            for admission in &group.items {
                let definition = &admission.definition;
                let admission_ok = if admission.admission == "add" {
                    !primary_items.contains(definition.item.as_str())
                } else {
                    primary_items.contains(definition.item.as_str())
                };
                if definition.source != group.owner
                    || items.contains(&definition.item)
                    || !admission_ok
                {
                    return Err(SaveFormatError {
                        path: "admission".to_string(),
                        message:
                            "source item admission differs from primary ownership".to_string(),
                    });
                }
                items.insert(definition.item.clone());
            }
        }
        let effective: Vec<&InventoryRows> = inventories
            .iter()
            .filter(|entry| actor_key(&entry.actor) == actor_key(&actor))
            .collect();
        if groups.is_empty() || effective.len() != 1 {
            return Err(SaveFormatError {
                path: schema.to_string(),
                message: "source items have no distinct effective inventory".to_string(),
            });
        }
        let rows = &effective[0].entries;
        let distinct: std::collections::HashSet<&str> =
            rows.iter().map(|entry| entry.item.as_str()).collect();
        let primary_rest: Vec<&crate::armor::InventoryEntry> = primary
            .iter()
            .filter(|entry| !items.contains(&entry.item))
            .collect();
        let rows_rest: Vec<&crate::armor::InventoryEntry> = rows
            .iter()
            .filter(|entry| !items.contains(&entry.item))
            .collect();
        if distinct.len() != rows.len()
            || items.iter().any(|item| !rows.iter().any(|entry| &entry.item == item))
            || primary_rest != rows_rest
        {
            return Err(SaveFormatError {
                path: schema.to_string(),
                message: "source item coverage differs from effective inventory".to_string(),
            });
        }
        out.push(SourceItems {
            actor,
            owner,
            primary,
            groups,
        });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_counter() {
        let value = json!({
            "item": "mod:shells",
            "label": "Shells",
            "source": {"provider": "world:gameplay", "content": "q1:classic:id1:1"},
            "kind": "counter"
        });
        let decoded =
            read_source_item_definition(&SaveReader::with_path(&value, "definition")).unwrap();
        assert_eq!(decoded.item, "mod:shells");
        assert_eq!(decoded.kind, "counter");
    }

    #[test]
    fn rejects_empty_label() {
        let value = json!({
            "item": "mod:shells",
            "label": "",
            "source": {"provider": "world:gameplay", "content": "q1:classic:id1:1"},
            "kind": "counter"
        });
        assert!(read_source_item_definition(&SaveReader::with_path(&value, "definition")).is_err());
    }

    #[test]
    fn no_record_is_empty() {
        let providers = Vec::new();
        let inventories = Vec::new();
        assert_eq!(read_source_items(&providers, &inventories).unwrap(), Vec::new());
    }

    #[test]
    fn icon_must_match_source_content() {
        let value = json!({
            "item": "mod:shells",
            "label": "Shells",
            "source": {"provider": "world:gameplay", "content": "q1:classic:id1:1"},
            "icon": {"kind": "image", "resource": {"content": "q1:classic:id1:1", "path": "sprites/shells.png"}},
            "kind": "counter"
        });
        let decoded =
            read_source_item_definition(&SaveReader::with_path(&value, "definition")).unwrap();
        assert_eq!(
            decoded.icon,
            Some(crate::item_icon::WeaponHudIcon::Image {
                content: "q1:classic:id1:1".to_string(),
                path: "sprites/shells.png".to_string(),
            })
        );
        assert_eq!(decoded.source, "world:gameplay");
        assert_eq!(decoded.source_content, "q1:classic:id1:1");
        let wrong_content = json!({
            "item": "mod:shells",
            "label": "Shells",
            "source": {"provider": "world:gameplay", "content": "q1:classic:id1:1"},
            "icon": {"kind": "image", "resource": {"content": "q2:classic:baseq2:1", "path": "sprites/shells.png"}},
            "kind": "counter"
        });
        assert!(read_source_item_definition(&SaveReader::with_path(&wrong_content, "definition")).is_err());
        let null_icon = json!({
            "item": "mod:shells",
            "label": "Shells",
            "source": {"provider": "world:gameplay", "content": "q1:classic:id1:1"},
            "icon": null,
            "kind": "counter"
        });
        assert_eq!(
            read_source_item_definition(&SaveReader::with_path(&null_icon, "definition"))
                .unwrap()
                .icon,
            None
        );
    }

    #[test]
    fn weapon_requires_ammo_and_rejects_null_actions() {
        let missing_ammo = json!({
            "item": "mod:shotgun",
            "label": "Shotgun",
            "source": {"provider": "world:gameplay", "content": "q1:classic:id1:1"},
            "kind": "weapon"
        });
        assert!(read_source_item_definition(&SaveReader::with_path(&missing_ammo, "definition")).is_err());
        let null_ammo = json!({
            "item": "mod:shotgun",
            "label": "Shotgun",
            "source": {"provider": "world:gameplay", "content": "q1:classic:id1:1"},
            "kind": "weapon",
            "ammo": null
        });
        assert_eq!(
            read_source_item_definition(&SaveReader::with_path(&null_ammo, "definition"))
                .unwrap()
                .ammo,
            Some(None)
        );
        let null_actions = json!({
            "item": "mod:shotgun",
            "label": "Shotgun",
            "source": {"provider": "world:gameplay", "content": "q1:classic:id1:1"},
            "actions": null,
            "kind": "weapon",
            "ammo": null
        });
        assert!(read_source_item_definition(&SaveReader::with_path(&null_actions, "definition")).is_err());
        let with_actions = json!({
            "item": "mod:shotgun",
            "label": "Shotgun",
            "source": {"provider": "world:gameplay", "content": "q1:classic:id1:1"},
            "actions": ["use"],
            "kind": "weapon",
            "ammo": "mod:shells"
        });
        let decoded =
            read_source_item_definition(&SaveReader::with_path(&with_actions, "definition")).unwrap();
        assert_eq!(decoded.actions, Some(vec!["use".to_string()]));
        assert_eq!(decoded.ammo, Some(Some("mod:shells".to_string())));
        let null_held = json!({
            "item": "mod:shotgun",
            "label": "Shotgun",
            "source": {"provider": "world:gameplay", "content": "q1:classic:id1:1"},
            "held": null,
            "kind": "weapon",
            "ammo": null
        });
        assert!(read_source_item_definition(&SaveReader::with_path(&null_held, "definition")).is_err());
    }
}
