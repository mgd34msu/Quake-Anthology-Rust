// SPDX-License-Identifier: GPL-2.0-or-later
//! Source item contracts. Port of `src/contracts/source-items.ts`.

use crate::gameplay::ItemId;
use crate::identity::{ActorId, OwnedActor, ProviderId};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceEquipmentContext {
    pub provider: ProviderId,
    pub item: Option<ItemId>,
}

/// `sourceEquipmentItem`: exactly one context per provider.
pub fn source_equipment_item(
    contexts: &[SourceEquipmentContext],
    provider: &ProviderId,
) -> Option<ItemId> {
    let mut matches = contexts.iter().filter(|c| c.provider == *provider);
    let context = matches.next()?;
    if matches.next().is_some() {
        panic!(
            "Equipment {} has duplicate original cadence contexts",
            provider
        );
    }
    context.item.clone()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SourceItemAction {
    Use,
    Drop,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SourceItemActionCalls<Call> {
    pub use_: Option<Call>,
    pub drop: Option<Call>,
}

/// `sourceItemActionNames`: present action names in source order.
pub fn source_item_action_names<Call>(
    calls: &SourceItemActionCalls<Call>,
) -> Vec<SourceItemAction> {
    let mut names = Vec::new();
    if calls.use_.is_some() {
        names.push(SourceItemAction::Use);
    }
    if calls.drop.is_some() {
        names.push(SourceItemAction::Drop);
    }
    names
}

/// `sourceItemNamed`: exact canonical IDs take precedence
/// over display names shared by composed sources.
pub fn source_item_named<'a, Item>(
    items: &'a [Item],
    text: &str,
    original: Option<&ItemId>,
) -> Option<&'a Item>
where
    Item: SourceItemNamed,
{
    let requested: String = text.to_lowercase().replace(' ', "");
    if let Some(exact) = items
        .iter()
        .find(|item| item.item_id().to_lowercase() == requested)
    {
        return Some(exact);
    }
    if let Some(original) = original {
        if let Some(primary) = items.iter().find(|item| item.item_id() == original) {
            return Some(primary);
        }
    }
    items
        .iter()
        .find(|item| item.label().to_lowercase().replace(' ', "") == requested)
}

pub trait SourceItemNamed {
    fn item_id(&self) -> &str;
    fn label(&self) -> &str;
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SourceItemIconDeclaration {
    Image { path: String },
    WadPicture { path: String, lump: String },
    Shader { name: String },
}

#[derive(Clone, Debug, PartialEq)]
pub enum HeldWeaponDeclaration {
    None,
    Model { path: String },
    Other { path: String },
}

#[derive(Clone, Debug, PartialEq)]
pub struct SourceWeaponItem {
    pub ammo: Option<ItemId>,
}

pub struct SourceItemStore {
    pub before: crate::gameplay::InventoryEntry,
    pub after: crate::gameplay::InventoryEntry,
}

/// Identifies only retirement of the exact source lease
/// delivering a committed store.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceItemRetired {
    pub actor: OwnedActor,
    pub owner: ProviderId,
}

impl SourceItemRetired {
    pub fn message() -> &'static str {
        "Committed inventory source is no longer current"
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WeaponReference {
    pub provider: ProviderId,
    pub item: ItemId,
}

#[cfg(test)]
mod tests_contracts {
    use super::*;

    struct NamedItem {
        id: String,
        name: String,
    }

    impl SourceItemNamed for NamedItem {
        fn item_id(&self) -> &str {
            &self.id
        }
        fn label(&self) -> &str {
            &self.name
        }
    }

    #[test]
    fn action_names_follow_source() {
        let calls = SourceItemActionCalls {
            use_: Some(()),
            drop: Some(()),
        };
        assert_eq!(
            source_item_action_names(&calls),
            vec![SourceItemAction::Use, SourceItemAction::Drop]
        );
        let empty = SourceItemActionCalls::<()> {
            use_: None,
            drop: None,
        };
        assert!(source_item_action_names(&empty).is_empty());
    }

    #[test]
    fn equipment_item_exact_match_wins() {
        let contexts = vec![SourceEquipmentContext {
            provider: "q3".to_string(),
            item: Some("shotgun".to_string()),
        }];
        assert_eq!(
            source_equipment_item(&contexts, &"q3".to_string()),
            Some("shotgun".to_string())
        );
        assert_eq!(
            source_equipment_item(&contexts, &"missing".to_string()),
            None
        );
    }

    #[test]
    fn named_prefers_exact() {
        let items = [
            NamedItem {
                id: "a".to_string(),
                name: "Same Label".to_string(),
            },
            NamedItem {
                id: "b".to_string(),
                name: "Same Label".to_string(),
            },
        ];
        let found = source_item_named(&items, "B", None).unwrap();
        assert_eq!(found.id, "b");
    }
}
