// SPDX-License-Identifier: GPL-2.0-or-later
//! Application mod-selection live layer.
//! Port of `src/app/bootstrap/mod-selection.ts` (`ApplicationModChoice`,
//! `applicationModChoices`, `applyApplicationMods`,
//! `prepareApplicationMods`): gameplay vs weapon-behavior vs
//! unavailable choices, weapon-behavior conflict edges, the
//! TypeScript-server-game gate, declaration re-validation against
//! the installed catalog, and the three-runtime prepare dispatch.
//! Mount plans, catalog discovery (`discoverGameplayMods`),
//! weapon-behavior discovery (`applicationWeaponBehaviorChoices`),
//! and per-runtime `prepareMounted*Mod` stay host-bound behind
//! [`ModSelectionHost`] / [`PrepareModsHost`]; source titles and the
//! apply-gate facts reuse [`crate::scores`] kernels, selection
//! resolution reuses `quake-content::mod_selection_set`, and the
//! value shapes reuse `quake-contracts::mods` /
//! `quake-contracts::content` / `quake-content::mods_catalog`.
//!
//! The Rust `ExecutableRecipe` subset carries `weapon_behaviors`
//! but no `mods` field, so [`apply_application_mods`] returns the
//! selected gameplay mods beside the recipe
//! ([`AppliedApplicationMods`]) and [`prepare_application_mods`]
//! takes the gameplay selections as its own slice; together they
//! carry exactly the TS `recipe.mods ?? []` /
//! `recipe.weaponBehaviors ?? []` pair.

use std::collections::HashSet;

use quake_content::mod_selection_set::ModSelectionSet;
use quake_content::mods_catalog::{DiscoveredGameplayMod, ResolvedGameplayMod};
use quake_contracts::content::{
    create_mount_plan_id, ExecutableRecipe, ExecutionSelection, GameFamily, ProviderReference,
    ResolvedWeaponBehaviorSelection,
};
use quake_contracts::mods::{
    mod_selection_key, read_mod_selection, ModAvailability, ModDescription, ModPurpose,
    ModSelection,
};

use crate::scores;

/// Source title for a family/edition (`Quake` / `Quake II` /
/// `Quake III` plus ` rerelease`). The `sourceTitle` local in
/// `applicationModChoices`; discovered gameplay rows keep the
/// `sourceTitle` discovery stamped on them instead.
pub fn source_title(family: &str, rerelease: bool) -> String {
    scores::mod_source_title(family, "", rerelease)
}

/// `unavailable` / `gameplay` / `weapon-behavior` kinds.
pub fn is_implementation_kind(kind: &str) -> bool {
    scores::mod_implementation_kind(kind)
}

/// Gameplay implementation (`{ kind: "gameplay", selection }`); the
/// selection is the whole resolved declaration, as in TS.
#[derive(Clone, Debug, PartialEq)]
pub struct GameplayChoice {
    pub selection: ResolvedGameplayMod,
}

/// Weapon-behavior implementation (`{ kind: "weapon-behavior",
/// selection }`).
#[derive(Clone, Debug, PartialEq)]
pub struct WeaponBehaviorChoice {
    pub selection: ResolvedWeaponBehaviorSelection,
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

/// One installed product row (`catalog.products` in TS). `id`
/// carries both the expectation id and the content id, matching
/// the `quake-content::mods_catalog` discovery view; `installed`
/// is `availability.kind === "installed"`.
#[derive(Clone, Debug, PartialEq)]
pub struct CatalogProduct {
    pub id: String,
    pub family: GameFamily,
    pub edition: String,
    pub title: String,
    pub installed: bool,
}

/// One `ApplicationWeaponBehaviorChoice` row from
/// `weapon-behavior-selection.ts`, consumed by
/// `applicationModChoices`: `id` is the full
/// `PRODUCT/DEFINITION_ID` key, `selection: None` rows are
/// skipped, and `unavailable: Some(reason)` still publishes the
/// row with an unavailable description.
#[derive(Clone, Debug, PartialEq)]
pub struct WeaponBehaviorChoiceRow {
    pub id: String,
    pub title: String,
    pub unavailable: Option<String>,
    pub selection: Option<ResolvedWeaponBehaviorSelection>,
}

/// `Buffer.from(value).toString("hex")`.
pub fn hex_encode(value: &str) -> String {
    value.bytes().map(|byte| format!("{byte:02x}")).collect()
}

/// The mount-plan id `applicationModChoices` opens for gameplay
/// discovery (`createMountPlanId("gameplay-mods", hex(product.id))`).
pub fn gameplay_mods_mount_plan_id(product_id: &str) -> String {
    create_mount_plan_id("gameplay-mods", &hex_encode(product_id))
}

/// Host seam: per-product discovery behind `applicationModChoices`.
/// Mount opening (`MountPreparationScope`, `catalog.mountsFor`)
/// stays inside the host; an `Err` is the TS `catch` that
/// synthesizes the unavailable row for that product.
pub trait ModSelectionHost {
    /// `discoverGameplayMods` over the product's opened mounts.
    fn gameplay_mods(&self, product: &CatalogProduct)
        -> Result<Vec<DiscoveredGameplayMod>, String>;
    /// `applicationWeaponBehaviorChoices(catalog, expectation.id, …)`.
    fn weapon_behavior_choices(
        &self,
        product: &CatalogProduct,
    ) -> Result<Vec<WeaponBehaviorChoiceRow>, String>;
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
                            // `{ ...entry.mod, purpose: "addition",
                            // availability: available }`: the discovered
                            // source title travels with the row.
                            let description = ModDescription {
                                selection: resolved.selection.clone(),
                                source: resolved.source.clone(),
                                title: resolved.title.clone(),
                                source_title: resolved.source_title.clone(),
                                purpose: ModPurpose::Addition,
                                requires: resolved.requires.clone(),
                                conflicts: resolved.conflicts.clone(),
                                availability: ModAvailability::Available,
                            };
                            choices.push(ApplicationModChoice {
                                description,
                                implementation: ModImplementation::Gameplay(GameplayChoice {
                                    selection: resolved,
                                }),
                            });
                        }
                        DiscoveredGameplayMod::Unavailable(unavailable) => {
                            // `description: entry.description` as discovered.
                            choices.push(ApplicationModChoice {
                                description: ModDescription {
                                    selection: unavailable.selection.clone(),
                                    source: unavailable.source.clone(),
                                    title: unavailable.title.clone(),
                                    source_title: unavailable.source_title.clone(),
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
                &product.title,
                reason,
                &title,
            )),
        }
        // The whole weapon block sits in one TS `try`: rows are
        // pushed as they are read, so a discovery failure or an
        // unreadable selection key keeps the rows already pushed
        // and appends the single catch row below.
        let mut weapon_failure: Option<String> = None;
        match host.weapon_behavior_choices(product) {
            Ok(entries) => {
                for entry in entries {
                    let Some(selection) = entry.selection else {
                        continue;
                    };
                    let parsed = match read_mod_selection(&entry.id) {
                        Ok(parsed) => parsed,
                        Err(error) => {
                            weapon_failure = Some(error);
                            break;
                        }
                    };
                    choices.push(ApplicationModChoice {
                        description: ModDescription {
                            selection: parsed,
                            source: selection.source.clone(),
                            title: entry.title.clone(),
                            source_title: title.clone(),
                            purpose: ModPurpose::Addition,
                            requires: Vec::new(),
                            conflicts: Vec::new(),
                            availability: match entry.unavailable.clone() {
                                None => ModAvailability::Available,
                                Some(reason) => ModAvailability::Unavailable { reason },
                            },
                        },
                        implementation: ModImplementation::WeaponBehavior(WeaponBehaviorChoice {
                            selection,
                        }),
                    });
                }
            }
            Err(reason) => weapon_failure = Some(reason),
        }
        if let Some(reason) = weapon_failure {
            let mut id = "unavailable-weapon-behaviors".to_string();
            while choices.iter().any(|choice| {
                choice.description.selection.product == product.id
                    && choice.description.selection.id == id
            }) {
                id += "+";
            }
            choices.push(unavailable_choice(
                product,
                &id,
                &format!("{} weapon behaviors", product.title),
                reason,
                &title,
            ));
        }
    }
    add_conflict_edges(&mut choices);
    choices
}

/// The synthesized unavailable row both `catch` blocks publish:
/// official-provider source, `addition` purpose, no edges.
fn unavailable_choice(
    product: &CatalogProduct,
    id: &str,
    title: &str,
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
            title: title.to_string(),
            source_title: source_title.to_string(),
            purpose: ModPurpose::Addition,
            requires: Vec::new(),
            conflicts: Vec::new(),
            availability: ModAvailability::Unavailable { reason },
        },
        implementation: ModImplementation::Unavailable,
    }
}

/// Weapon-behavior conflict edges: each trajectory adapter owns
/// that launcher's path, so every weapon-behavior choice
/// conflicts with every other one sharing a definition role or
/// definition id (appended after the row's authored conflicts, in
/// choice order).
pub fn add_conflict_edges(choices: &mut [ApplicationModChoice]) {
    let weapons: Vec<(usize, String, String, ModSelection)> = choices
        .iter()
        .enumerate()
        .filter_map(|(index, choice)| match &choice.implementation {
            ModImplementation::WeaponBehavior(behavior) => Some((
                index,
                behavior.selection.definition.id.clone(),
                behavior.selection.definition.role.clone(),
                choice.description.selection.clone(),
            )),
            _ => None,
        })
        .collect();
    for (index, id, role, _) in &weapons {
        let extra: Vec<ModSelection> = weapons
            .iter()
            .filter(|(other_index, other_id, other_role, _)| {
                other_index != index && (other_role == role || other_id == id)
            })
            .map(|(_, _, _, selection)| selection.clone())
            .collect();
        choices[*index].description.conflicts.extend(extra);
    }
}

/// `module.role` of a resolved execution module.
pub fn execution_role(module: &ExecutionSelection) -> &str {
    match module {
        ExecutionSelection::Typescript { role, .. } => role,
        ExecutionSelection::Quakec { role, .. } => role,
        ExecutionSelection::Qvm { role, .. } => role,
        ExecutionSelection::Native { role, .. } => role,
    }
}

/// `module.kind` of a resolved execution module.
pub fn execution_kind(module: &ExecutionSelection) -> &'static str {
    match module {
        ExecutionSelection::Typescript { .. } => "typescript",
        ExecutionSelection::Quakec { .. } => "quakec",
        ExecutionSelection::Qvm { .. } => "qvm",
        ExecutionSelection::Native { .. } => "native",
    }
}

/// `execution.some(module => module.role === "server-game" &&
/// module.kind !== "typescript")`.
pub fn has_non_typescript_server_game(execution: &[ExecutionSelection]) -> bool {
    execution.iter().any(|module| {
        execution_role(module) == "server-game" && execution_kind(module) != "typescript"
    })
}

/// `applyApplicationMods` result: the recipe with its
/// `weapon_behaviors` replaced, plus the gameplay selections the
/// TS recipe carries in its `mods` field.
#[derive(Clone, Debug)]
pub struct AppliedApplicationMods {
    pub recipe: ExecutableRecipe,
    pub mods: Vec<ResolvedGameplayMod>,
}

/// `applyApplicationMods` in TS: resolve the enabled selections
/// through `ModSelectionSet` (dependency order, cycles and
/// conflicts fail), leave the recipe untouched when nothing is
/// selected, reject weapon behaviors without a TypeScript
/// server-game, then split the selection into gameplay mods and
/// weapon behaviors. A resolved selection with no matching
/// choice — or an unavailable implementation — fails with
/// `Selected mod is unavailable: {key}`.
pub fn apply_application_mods(
    mut recipe: ExecutableRecipe,
    choices: &[ApplicationModChoice],
    enabled: &[ModSelection],
) -> Result<AppliedApplicationMods, String> {
    let descriptions: Vec<ModDescription> = choices
        .iter()
        .map(|choice| choice.description.clone())
        .collect();
    let selection = ModSelectionSet::new(&descriptions, enabled)?;
    let mut selected: Vec<&ApplicationModChoice> = Vec::new();
    for selected_mod in selection.enabled() {
        let key = mod_selection_key(selected_mod)?;
        let choice = choices
            .iter()
            .find(|candidate| {
                mod_selection_key(&candidate.description.selection)
                    .map(|candidate_key| candidate_key == key)
                    .unwrap_or(false)
            })
            .ok_or_else(|| format!("Selected mod is unavailable: {key}"))?;
        selected.push(choice);
    }
    if selected.is_empty() {
        // `return recipe`: prior mods/weapon behaviors stand, so an
        // empty `mods` here means "keep what the caller already had".
        return Ok(AppliedApplicationMods {
            recipe,
            mods: Vec::new(),
        });
    }
    if selected
        .iter()
        .any(|choice| matches!(choice.implementation, ModImplementation::WeaponBehavior(_)))
        && has_non_typescript_server_game(&recipe.execution)
    {
        return Err("Selected projectile components require a shared weapon provider".to_string());
    }
    let mods: Vec<ResolvedGameplayMod> = selected
        .iter()
        .filter_map(|choice| match &choice.implementation {
            ModImplementation::Gameplay(gameplay) => Some(gameplay.selection.clone()),
            _ => None,
        })
        .collect();
    let mut weapon_behaviors: Vec<ResolvedWeaponBehaviorSelection> = Vec::new();
    for choice in &selected {
        match &choice.implementation {
            ModImplementation::Unavailable => {
                return Err(format!(
                    "Selected mod is unavailable: {}",
                    mod_selection_key(&choice.description.selection)?
                ));
            }
            ModImplementation::WeaponBehavior(behavior) => {
                weapon_behaviors.push(behavior.selection.clone());
            }
            ModImplementation::Gameplay(_) => {}
        }
    }
    recipe.weapon_behaviors = weapon_behaviors;
    Ok(AppliedApplicationMods { recipe, mods })
}

/// `applyApplicationMods` gate facts: empty selection leaves the
/// recipe unchanged; weapon behaviors fail when a non-TypeScript
/// server-game module is present. The third argument is therefore
/// [`has_non_typescript_server_game`]'s result (the TS `some`
/// check), not a "has a TypeScript server-game" flag: a recipe
/// carrying both a TypeScript and a native server-game still
/// fails.
pub fn apply_gate(
    selected_count: usize,
    has_weapon_behavior: bool,
    has_non_typescript_server_game: bool,
) -> Result<ApplyOutcome, String> {
    if scores::mods_unchanged(selected_count) {
        return Ok(ApplyOutcome::Unchanged);
    }
    if scores::weapon_behavior_needs_typescript(
        has_weapon_behavior,
        !has_non_typescript_server_game,
    ) {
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

/// `prepareApplicationMods` purpose (`"gameplay"` default).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PreparePurpose {
    Gameplay,
    Presentation,
}

impl PreparePurpose {
    pub fn name(self) -> &'static str {
        match self {
            PreparePurpose::Gameplay => "gameplay",
            PreparePurpose::Presentation => "presentation",
        }
    }

    pub fn from_name(name: &str) -> Option<PreparePurpose> {
        match name {
            "gameplay" => Some(PreparePurpose::Gameplay),
            "presentation" => Some(PreparePurpose::Presentation),
            _ => None,
        }
    }
}

/// Host seam: catalog lookups, mounted discovery, and the
/// per-runtime `prepareMounted*Mod` dispatch behind
/// `prepareApplicationMods`. `forContent` mounting stays inside
/// `discover`/`prepare_*`; this module owns re-validation of each
/// selected declaration against what discovery finds installed.
pub trait PrepareModsHost {
    /// The host's `PreparedMod` value (per-runtime prepared owner).
    type Prepared;

    /// `catalog.require(selection.selection.product)`.
    fn require_product(&self, product: &str) -> Result<CatalogProduct, String>;
    /// `catalog.product(source.content).expectation.id`.
    fn expectation_id(&self, content: &str) -> Result<String, String>;
    /// `discoverGameplayMods(product, await forContent(product.id))`.
    fn discover(&self, product: &CatalogProduct) -> Result<Vec<DiscoveredGameplayMod>, String>;
    /// `declaration.presentation !== undefined` (only QVM
    /// declarations carry one).
    fn has_presentation(&self, current: &ResolvedGameplayMod) -> bool;
    /// `prepareMountedQuakeCMod({ description, declaration, … })`.
    fn prepare_quakec(
        &self,
        description: &ModDescription,
        current: &ResolvedGameplayMod,
    ) -> Result<Self::Prepared, String>;
    /// `prepareMountedQvmMod({ description, declaration, … })`.
    fn prepare_qvm(
        &self,
        description: &ModDescription,
        current: &ResolvedGameplayMod,
    ) -> Result<Self::Prepared, String>;
    /// `prepareMountedNativeMod({ description, declaration, … })`.
    fn prepare_native(
        &self,
        description: &ModDescription,
        current: &ResolvedGameplayMod,
    ) -> Result<Self::Prepared, String>;
}

/// `prepareApplicationMods` in TS: re-discover every selected
/// gameplay mod from its mounted product and fail unless the
/// installed declaration still matches the selection (source
/// provider/content, declaration digest, and the declaration
/// itself — the TS `JSON.stringify` comparison over the
/// runtime/program view discovery retains). `requires` must be
/// covered by the enabled set (gameplay selections plus weapon
/// behaviors keyed by expectation id and definition id) and
/// `conflicts` must miss it. The published description keeps only
/// the `requires` edges that are themselves selected gameplay
/// mods, so projectile components initialize before the general
/// operation registrations. Presentation purpose keeps only QVM
/// mods with a presentation declaration; an unrecognized runtime
/// prepares nothing, matching the TS `switch` with no default.
pub fn prepare_application_mods<H: PrepareModsHost>(
    selections: &[ResolvedGameplayMod],
    weapon_behaviors: &[ResolvedWeaponBehaviorSelection],
    host: &H,
    purpose: PreparePurpose,
) -> Result<Vec<H::Prepared>, String> {
    let mut dependencies: HashSet<String> = HashSet::new();
    for selection in selections {
        dependencies.insert(mod_selection_key(&selection.selection)?);
    }
    let mut enabled: HashSet<String> = dependencies.clone();
    for behavior in weapon_behaviors {
        enabled.insert(mod_selection_key(&ModSelection {
            product: host.expectation_id(&behavior.source.content)?,
            id: behavior.definition.id.clone(),
        })?);
    }
    let mut prepared: Vec<H::Prepared> = Vec::new();
    for selection in selections {
        let product = host.require_product(&selection.selection.product)?;
        let declarations = host.discover(&product)?;
        let wanted = mod_selection_key(&selection.selection)?;
        let mut entry: Option<&DiscoveredGameplayMod> = None;
        for candidate in &declarations {
            let candidate_selection = match candidate {
                DiscoveredGameplayMod::Available(resolved) => &resolved.selection,
                DiscoveredGameplayMod::Unavailable(unavailable) => &unavailable.selection,
            };
            if mod_selection_key(candidate_selection)? == wanted {
                entry = Some(candidate);
                break;
            }
        }
        if let Some(DiscoveredGameplayMod::Unavailable(unavailable)) = entry {
            return Err(format!("{}: {}", unavailable.title, unavailable.reason));
        }
        let current = match entry {
            Some(DiscoveredGameplayMod::Available(resolved)) => resolved,
            _ => {
                return Err(format!(
                    "Selected mod differs from its installed declaration: {wanted}"
                ));
            }
        };
        if current.source.content != selection.source.content
            || current.source.provider != selection.source.provider
            || current.declaration_digest != selection.declaration_digest
            || current.declaration != selection.declaration
        {
            return Err(format!(
                "Selected mod differs from its installed declaration: {wanted}"
            ));
        }
        for dependency in &current.requires {
            let key = mod_selection_key(dependency)?;
            if !enabled.contains(&key) {
                return Err(format!("{} requires {key}", current.title));
            }
        }
        for conflict in &current.conflicts {
            let key = mod_selection_key(conflict)?;
            if enabled.contains(&key) {
                return Err(format!("{} conflicts with {key}", current.title));
            }
        }
        let mut requires: Vec<ModSelection> = Vec::new();
        for dependency in &current.requires {
            if dependencies.contains(&mod_selection_key(dependency)?) {
                requires.push(dependency.clone());
            }
        }
        let description = ModDescription {
            selection: current.selection.clone(),
            source: current.source.clone(),
            title: current.title.clone(),
            source_title: current.source_title.clone(),
            purpose: ModPurpose::Addition,
            requires,
            conflicts: current.conflicts.clone(),
            availability: ModAvailability::Available,
        };
        if !prepare_keeps_mod(
            purpose.name(),
            &current.declaration.runtime,
            host.has_presentation(current),
        ) {
            continue;
        }
        match current.declaration.runtime.as_str() {
            "quakec" => prepared.push(host.prepare_quakec(&description, current)?),
            "qvm" => prepared.push(host.prepare_qvm(&description, current)?),
            "native" => prepared.push(host.prepare_native(&description, current)?),
            _ => {}
        }
    }
    Ok(prepared)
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

/// `readModSelection` re-export for callers.
pub fn read_selection(value: &str) -> Result<ModSelection, String> {
    read_mod_selection(value)
}
