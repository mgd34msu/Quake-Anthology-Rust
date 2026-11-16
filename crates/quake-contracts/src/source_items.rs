// SPDX-License-Identifier: GPL-2.0-or-later
//! Source item contracts. Port of `src/contracts/source-items.ts`.

use crate::gameplay::ItemId;
use crate::identity::{ActorId, OwnedActor, ProviderId};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceEquipmentContext {
    pub provider: ProviderId,
    pub item: Option<ItemId>,
}

/// `sourceEquipmentItem`: exactly one context per provider; missing or
/// duplicate contexts throw in TS (`contracts/source-items.ts`).
pub fn source_equipment_item(
    contexts: &[SourceEquipmentContext],
    provider: &ProviderId,
) -> Option<ItemId> {
    let mut matches = contexts.iter().filter(|c| c.provider == *provider);
    let Some(context) = matches.next() else {
        panic!(
            "Equipment {} has no declared original cadence context",
            provider
        );
    };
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

/// `sourceItemNamed` result in `contracts/source-items.ts`: a match with
/// its exactness, an ambiguous label set, or no match.
#[derive(Clone, Debug, PartialEq)]
pub enum SourceItemMatch<'a, Item> {
    Match { item: &'a Item, exact: bool },
    Ambiguous { items: Vec<&'a Item> },
}

/// `sourceItemNamed`: exact canonical IDs take precedence
/// over display names shared by composed sources.
pub fn source_item_named<'a, Item>(
    items: &'a [Item],
    text: &str,
    original: Option<&ItemId>,
) -> Option<SourceItemMatch<'a, Item>>
where
    Item: SourceItemNamed,
{
    let requested: String = text.to_lowercase().replace(' ', "");
    if let Some(exact) = items
        .iter()
        .find(|item| item.item_id().to_lowercase() == requested)
    {
        return Some(SourceItemMatch::Match {
            item: exact,
            exact: true,
        });
    }
    if let Some(original) = original {
        if let Some(primary) = items.iter().find(|item| item.item_id() == original) {
            return Some(SourceItemMatch::Match {
                item: primary,
                exact: false,
            });
        }
    }
    let matches: Vec<&Item> = items
        .iter()
        .filter(|item| item.label().to_lowercase().replace(' ', "") == requested)
        .collect();
    match matches.len() {
        0 => None,
        1 => Some(SourceItemMatch::Match {
            item: matches[0],
            exact: false,
        }),
        _ => Some(SourceItemMatch::Ambiguous { items: matches }),
    }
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

/// `SourceWeaponItem` in `contracts/source-items.ts`: the weapon kind
/// carries its ammo item and optional held declaration.
#[derive(Clone, Debug, PartialEq)]
pub struct SourceWeaponItem {
    pub ammo: Option<ItemId>,
    pub held: Option<crate::held_weapon::HeldWeaponDeclaration>,
}

/// `SourceItemDefinition` in `contracts/source-items.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum SourceItemDefinition {
    Counter {
        item: ItemId,
        label: String,
        source: ProviderReferenceShim,
    },
    Weapon {
        item: ItemId,
        label: String,
        source: ProviderReferenceShim,
        weapon: SourceWeaponItem,
    },
}

/// Provider reference shim mirroring `ProviderReference` in
/// `contracts/content.ts` without a cross-module import cycle.
#[derive(Clone, Debug, PartialEq)]
pub struct ProviderReferenceShim {
    pub provider: ProviderId,
    pub content: String,
}

/// `SourceItemAdmission` in `contracts/source-items.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct SourceItemAdmission {
    pub definition: SourceItemDefinition,
    pub admission: SourceItemAdmissionKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SourceItemAdmissionKind {
    Add,
    ReplacePrimary,
}

/// `SourceItemLease` in `contracts/source-items.ts`: identifies only
/// retirement of the exact source lease delivering a committed store.
pub trait SourceItemLease {
    fn current(&self) -> bool;
    fn stored(&mut self, changes: &[SourceItemStore]);
    fn close(&mut self);
}

/// `SourceWeaponPresentation` in `contracts/source-items.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct SourceWeaponPresentation {
    pub source_provider: ProviderId,
    pub source_content: String,
    pub active: Option<ItemId>,
    pub pending: Option<ItemId>,
    pub model_path: Option<String>,
    pub model_frame: i64,
    pub items: Vec<SourceItemDefinition>,
}

/// `SourceWeaponBinding` in `contracts/source-items.ts`.
pub trait SourceWeaponBinding {
    fn current(&self) -> bool;
    fn read(&self) -> SourceWeaponPresentation;
}

/// `SourceWeaponServices` in `contracts/source-items.ts`: implemented by
/// the actor's existing weapon slot, with no independent selection state.
pub trait SourceWeaponServices {
    fn bind(&mut self, actor: &OwnedActor, binding: &dyn SourceWeaponBinding) -> Box<dyn FnOnce()>;
    fn selected(&self, actor: &ActorId, provider: &ProviderId) -> bool;
    fn presented(&self, actor: &ActorId, provider: &ProviderId) -> bool;
    fn request(&mut self, actor: &ActorId, weapon: &WeaponReference) -> bool;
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
    }

    #[test]
    #[should_panic(expected = "has no declared original cadence context")]
    fn equipment_item_missing_throws() {
        // `sourceEquipmentItem` in `contracts/source-items.ts` throws when
        // no context is declared; the Rust port panics the same way.
        let contexts: Vec<SourceEquipmentContext> = Vec::new();
        let _ = source_equipment_item(&contexts, &"missing".to_string());
    }

    #[test]
    #[should_panic(expected = "duplicate original cadence contexts")]
    fn equipment_item_duplicate_throws() {
        let contexts = vec![
            SourceEquipmentContext {
                provider: "q3".to_string(),
                item: None,
            },
            SourceEquipmentContext {
                provider: "q3".to_string(),
                item: Some("shotgun".to_string()),
            },
        ];
        let _ = source_equipment_item(&contexts, &"q3".to_string());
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
        match source_item_named(&items, "B", None) {
            Some(SourceItemMatch::Match { item, exact }) => {
                assert_eq!(item.id, "b");
                assert!(exact);
            }
            _ => panic!("expected exact match"),
        }
    }

    #[test]
    fn named_label_ambiguity_matches_ts() {
        // `sourceItemNamed` in `contracts/source-items.ts` reports the
        // ambiguous set when a display name is shared by composed sources.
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
        match source_item_named(&items, "same label", None) {
            Some(SourceItemMatch::Ambiguous { items: matches }) => {
                assert_eq!(matches.len(), 2);
            }
            _ => panic!("expected ambiguous match"),
        }
        assert!(source_item_named(&items, "unknown", None).is_none());
    }
}
