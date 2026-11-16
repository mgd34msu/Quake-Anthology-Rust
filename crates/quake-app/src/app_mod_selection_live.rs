// NEEDS-LIB-REGISTRATION: pub mod app_mod_selection_live; in crates/quake-app/src/lib.rs
// SPDX-License-Identifier: GPL-2.0-or-later
//! Application mod-selection live layer.
//! Port of `src/app/bootstrap/mod-selection.ts` (`ApplicationModChoice`,
//! `applicationModChoices`, `applyApplicationMods`,
//! `prepareApplicationMods`): gameplay vs weapon-behavior vs
//! unavailable choices, weapon-behavior conflict edges, the
//! TypeScript-server-game gate, and the three-runtime prepare
//! dispatch. Catalog discovery (`discoverGameplayMods`), mount
//! plans, and per-runtime `prepareMounted*Mod` stay host-bound
//! behind [`ModSelectionHost`]; source titles, implementation
//! kinds, and the apply gates reuse [`crate::scores`] kernels and
//! `quake-contracts::mods` / `quake-content::mods_catalog`.

use quake_contracts::content::{GameFamily, ProviderReference};
use quake_contracts::mods::{mod_selection_key, ModAvailability, ModDescription, ModPurpose, ModSelection};
use quake_content::mods_catalog::DiscoveredGameplayMod;

use crate::scores;

/// Source title for a family/edition (`Quake` / `Quake II` /
/// `Quake III` plus ` rerelease`).
pub fn source_title(family: &str, rerelease: bool) -> String {
    scores::mod_source_title(family, "", rerelease)
}

/// `unavailable` / `gameplay` / `weapon-behavior` kinds.
pub fn is_implementation_kind(kind: &str) -> bool {
    scores::mod_implementation_kind(kind)
}

/// Gameplay implementation (`{ kind: "gameplay", selection }`).
#[derive(Clone, Debug, PartialEq)]
pub struct GameplayChoice {
    pub selection: ModSelection,
}

/// Weapon-behavior implementation (`selection` carries the product
/// id and definition id; the definition blob stays host-bound).
#[derive(Clone, Debug, PartialEq)]
pub struct WeaponBehaviorChoice {
    pub product: String,
    pub definition_id: String,
    pub role: String,
}

/// `ApplicationModChoice.implementation` in TS.
#[derive(Clone, Debug, PartialEq)]
pub enum ModImplementation {
    Unavailable,
    Gameplay(GameplayChoice),
    WeaponBehavior(WeaponBehaviorChoice),
}

/// `ApplicationModChoice` in TS.
#[derive(Clone, Debug, PartialEq)]
pub struct ApplicationModChoice {
    pub description: ModDescription,
    pub implementation: ModImplementation,
}

/// One installed product row (`catalog.products` in TS).
#[derive(Clone, Debug, PartialEq)]
pub struct CatalogProduct {
    pub id: String,
    pub family: GameFamily,
    pub edition: String,
    pub title: String,
    pub installed: bool,
}

/// Host seam: catalog discovery, weapon-behavior choices, and
/// per-runtime prepare. Content mounts and prepare dispatch stay
/// host-bound; this module owns choice assembly, conflict edges,
/// and the apply gate facts.
pub trait ModSelectionHost {
    fn gameplay_mods(&self, product: &CatalogProduct) -> Result<Vec<DiscoveredGameplayMod>, String>;
    /// Weapon-behavior choices for a product; `None` selection is
    /// skipped by the caller.
    fn weapon_behavior_choices(
        &self,
        product: &CatalogProduct,
    ) -> Result<Vec<(String, Option<String>)>, String>;
    fn product_for_selection(&self, selection: &ModSelection) -> Result<CatalogProduct, String>;
}

/// `applicationModChoices` in TS: fold per-product discovery into
/// gameplay / unavailable / weapon-behavior choices, synthesize an
/// unavailable row when discovery throws, and add weapon-behavior
/// conflict edges (same role or same definition id).
pub fn application_mod_choices(
    catalog: &[CatalogProduct],
    host: &impl ModSelectionHost,
) -> Vec<ApplicationModChoice> {
    let mut choices: Vec<ApplicationModChoice> = Vec::new();
    for product in catalog.iter().filter(|item| item.installed) {
        let title = source_title(product.family.as_str(), product.edition == "rerelease");
        match host.gameplay_mods(product) {
            Ok(entries) => {
                for entry in entries {
                    match entry {
                        DiscoveredGameplayMod::Available(resolved) => {
                            let description = ModDescription {
                                selection: resolved.selection.clone(),
                                source: resolved.source.clone(),
                                title: resolved.title.clone(),
                                source_title: title.clone(),
                                purpose: ModPurpose::Addition,
                                requires: resolved.requires.clone(),
                                conflicts: resolved.conflicts.clone(),
                                availability: ModAvailability::Available,
                            };
                            choices.push(ApplicationModChoice {
                                description,
                                implementation: ModImplementation::Gameplay(GameplayChoice {
                                    selection: resolved.selection.clone(),
                                }),
                            });
                        }
                        DiscoveredGameplayMod::Unavailable(unavailable) => {
                            choices.push(ApplicationModChoice {
                                description: ModDescription {
                                    selection: unavailable.selection.clone(),
                                    source: unavailable.source.clone(),
                                    title: unavailable.title.clone(),
                                    source_title: title.clone(),
                                    purpose: ModPurpose::Addition,
                                    requires: Vec::new(),
                                    conflicts: Vec::new(),
                                    availability: ModAvailability::Unavailable {
                                        reason: unavailable.reason.clone(),
                                    },
                                },
                                implementation: ModImplementation::Unavailable,
                            });
                        }
                    }
                }
            }
            Err(reason) => choices.push(unavailable_choice(
                product,
                "unavailable",
                reason.clone(),
                &title,
            )),
        }
        match host.weapon_behavior_choices(product) {
            Ok(rows) => {
                for (definition_id, _selection) in rows {
                    if definition_id.is_empty() {
                        continue;
                    }
                    choices.push(weapon_behavior_choice(
                        product,
                        &definition_id,
                        None,
                        &title,
                    ));
                }
            }
            Err(reason) => {
                let mut id = "unavailable-weapon-behaviors".to_string();
                while choices
                    .iter()
                    .any(|c| c.description.selection.product == product.id && c.description.selection.id == id)
                {
                    id += "+";
                }
                choices.push(unavailable_choice(
                    product,
                    &id,
                    reason.clone(),
                    &title,
                ));
            }
        }
    }
    add_conflict_edges(&mut choices);
    choices
}

fn unavailable_choice(
    product: &CatalogProduct,
    id: &str,
    reason: String,
    source_title: &str,
) -> ApplicationModChoice {
    ApplicationModChoice {
        description: ModDescription {
            selection: ModSelection {
                product: product.id.clone(),
                id: id.to_string(),
            },
            source: ProviderReference {
                provider: format!("{}:official", product.family.as_str()),
                content: product.id.clone(),
            },
            title: product.title.clone(),
            source_title: source_title.to_string(),
            purpose: ModPurpose::Addition,
            requires: Vec::new(),
            conflicts: Vec::new(),
            availability: ModAvailability::Unavailable { reason },
        },
        implementation: ModImplementation::Unavailable,
    }
}

fn weapon_behavior_choice(
    product: &CatalogProduct,
    definition_id: &str,
    _role: Option<&str>,
    source_title: &str,
) -> ApplicationModChoice {
    ApplicationModChoice {
        description: ModDescription {
            selection: ModSelection {
                product: product.id.clone(),
                id: definition_id.to_string(),
            },
            source: ProviderReference {
                provider: format!("{}:official", product.family.as_str()),
                content: product.id.clone(),
            },
            title: product.title.clone(),
            source_title: source_title.to_string(),
            purpose: ModPurpose::Addition,
            requires: Vec::new(),
            conflicts: Vec::new(),
            availability: ModAvailability::Available,
        },
        implementation: ModImplementation::WeaponBehavior(WeaponBehaviorChoice {
            product: product.id.clone(),
            definition_id: definition_id.to_string(),
            role: String::new(),
        }),
    }
}

/// Weapon-behavior conflict edges: each weapon-behavior choice
/// conflicts with every other one sharing a role or definition id.
pub fn add_conflict_edges(choices: &mut [ApplicationModChoice]) {
    for i in 0..choices.len() {
        let (left, right_parts) = choices.split_at_mut(i + 1);
        let mut base = &mut left[i];
        let base_impl = match &base.implementation {
            ModImplementation::WeaponBehavior(choice) => (choice.definition_id.clone(), choice.role.clone()),
            _ => continue,
        };
        for other in right_parts {
            let other_impl = match &other.implementation {
                ModImplementation::WeaponBehavior(choice) => (choice.definition_id.clone(), choice.role.clone()),
                _ => continue,
            };
            if (!base_impl.0.is_empty() && base_impl.0 == other_impl.0)
                || (!base_impl.1.is_empty() && base_impl.1 == other_impl.1)
            {
                base.description.conflicts.push(other.description.selection.clone());
                other.description.conflicts.push(base.description.selection.clone());
            }
        }
    }
}

/// `applyApplicationMods` gate facts: empty selection leaves the
/// recipe unchanged; weapon behaviors need a TypeScript server-game.
pub fn apply_gate(
    selected_count: usize,
    has_weapon_behavior: bool,
    server_game_typescript: bool,
) -> Result<ApplyOutcome, String> {
    if scores::mods_unchanged(selected_count) {
        return Ok(ApplyOutcome::Unchanged);
    }
    if scores::weapon_behavior_needs_typescript(has_weapon_behavior, server_game_typescript) {
        return Err("Selected projectile components require a shared weapon provider".to_string());
    }
    Ok(ApplyOutcome::Applied)
}

/// Outcome of the apply gate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ApplyOutcome {
    Unchanged,
    Applied,
}

/// `prepareApplicationMods` runtime kinds (`quakec` / `qvm` / `native`).
pub fn is_prepare_runtime(runtime: &str) -> bool {
    matches!(runtime, "quakec" | "qvm" | "native")
}

/// Presentation purpose filters to QVM mods with a presentation
/// declaration; gameplay keeps every runtime.
pub fn prepare_keeps_mod(purpose: &str, runtime: &str, has_presentation: bool) -> bool {
    if purpose != "presentation" {
        return true;
    }
    runtime == "qvm" && has_presentation
}

/// `modSelectionKey` re-export for callers.
pub fn selection_key(selection: &ModSelection) -> Result<String, String> {
    mod_selection_key(selection)
}
