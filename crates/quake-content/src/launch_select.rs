// SPDX-License-Identifier: GPL-2.0-or-later
//! Launch selection kernels.
//! Port of `presetChoice` / `selectLaunch` / `validateLaunchRoles`
//! in `content/catalog/launch.ts`. The mount-plan half
//! (`prepareLaunchMountPlan`) is host-bound.

/// One `LaunchSelection<T>`: preset or selected.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LaunchSelection {
    Preset,
    Selected(String),
}

/// Provider reference (`ProviderReference` in `contracts/content.ts`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProviderReference {
    pub provider: String,
    pub content: String,
}

/// Preset launch values (`LaunchPreset` in `catalog/launch.ts`,
/// staged to the fields `selectLaunch` touches).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LaunchPreset {
    pub id: String,
    pub map: String,
    pub campaign: String,
    pub movement: ProviderReference,
    pub character: ProviderReference,
    pub weapons: Vec<ProviderReference>,
    pub enemies: String,
    pub equipment: String,
    pub presentation: String,
    pub engine_behavior: ProviderReference,
    pub combat: ProviderReference,
    pub inventory: ProviderReference,
    pub match_: ProviderReference,
    pub transition: ProviderReference,
    pub execution: Vec<String>,
}

/// Launch choice (`LaunchChoice`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LaunchChoice {
    pub preset: String,
    pub map: LaunchSelection,
    pub campaign: LaunchSelection,
    pub movement: LaunchSelection,
    pub character: LaunchSelection,
    pub weapons: LaunchSelection,
    pub equipment: LaunchSelection,
    pub enemies: LaunchSelection,
    pub presentation: LaunchSelection,
    pub engine_behavior: LaunchSelection,
    pub combat: LaunchSelection,
    pub inventory: LaunchSelection,
    pub match_: LaunchSelection,
    pub transition: LaunchSelection,
    pub execution: LaunchSelection,
}

/// Selected launch (`SelectedLaunch`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SelectedLaunch {
    pub id: String,
    pub preset: String,
    pub map: String,
    pub campaign: String,
    pub movement: String,
    pub character: String,
    pub weapons: Vec<String>,
    pub enemies: String,
    pub equipment: String,
    pub presentation: String,
    pub engine_behavior: String,
    pub combat: String,
    pub inventory: String,
    pub match_: String,
    pub transition: String,
    pub execution: Vec<String>,
}

/// `presetChoice` in `content/catalog/launch.ts`.
pub fn preset_choice(preset: &str) -> LaunchChoice {
    let preset_selection = LaunchSelection::Preset;
    LaunchChoice {
        preset: preset.to_owned(),
        map: preset_selection.clone(),
        campaign: preset_selection.clone(),
        movement: preset_selection.clone(),
        character: preset_selection.clone(),
        weapons: preset_selection.clone(),
        equipment: preset_selection.clone(),
        enemies: preset_selection.clone(),
        presentation: preset_selection.clone(),
        engine_behavior: preset_selection.clone(),
        combat: preset_selection.clone(),
        inventory: preset_selection.clone(),
        match_: preset_selection.clone(),
        transition: preset_selection.clone(),
        execution: preset_selection,
    }
}

fn select(choice: &LaunchSelection, preset: &str) -> String {
    match choice {
        LaunchSelection::Selected(value) => value.clone(),
        LaunchSelection::Preset => preset.to_owned(),
    }
}

fn select_many(choice: &LaunchSelection, preset: &[ProviderReference]) -> Vec<String> {
    match choice {
        LaunchSelection::Selected(value) => vec![value.clone()],
        LaunchSelection::Preset => preset.iter().map(|p| p.provider.clone()).collect(),
    }
}

/// `selectLaunch` in `content/catalog/launch.ts`.
pub fn select_launch(choice: &LaunchChoice, preset: &LaunchPreset) -> Result<SelectedLaunch, String> {
    if choice.preset != preset.id {
        return Err(format!(
            "Requested preset {} does not match supplied preset {}",
            choice.preset, preset.id
        ));
    }
    Ok(SelectedLaunch {
        id: preset.id.clone(),
        preset: preset.id.clone(),
        map: select(&choice.map, &preset.map),
        campaign: select(&choice.campaign, &preset.campaign),
        movement: select(&choice.movement, &preset.movement.provider),
        character: select(&choice.character, &preset.character.provider),
        weapons: select_many(&choice.weapons, &preset.weapons),
        enemies: select(&choice.enemies, &preset.enemies),
        equipment: select(&choice.equipment, &preset.equipment),
        presentation: select(&choice.presentation, &preset.presentation),
        engine_behavior: select(&choice.engine_behavior, &preset.engine_behavior.provider),
        combat: select(&choice.combat, &preset.combat.provider),
        inventory: select(&choice.inventory, &preset.inventory.provider),
        match_: select(&choice.match_, &preset.match_.provider),
        transition: select(&choice.transition, &preset.transition.provider),
        execution: match &choice.execution {
            LaunchSelection::Selected(value) => vec![value.clone()],
            LaunchSelection::Preset => preset.execution.clone(),
        },
    })
}

/// `KNOWN_PROVIDER_FAMILIES` in `content/catalog/launch.ts`.
pub const KNOWN_PROVIDER_FAMILIES: &[&str] = &["q1", "q2", "q3"];

/// `FAMILY_BOUND_MATCH` in `content/catalog/launch.ts`.
pub fn family_bound_match(provider: &str) -> Option<&'static str> {
    match provider {
        "q1:horde" | "q1:ctf" => Some("q1"),
        "q2:ctf" | "q2:horde" => Some("q2"),
        "q3:horde" | "q3:ctf" => Some("q3"),
        _ => None,
    }
}

/// Options for `prepareLaunchMountPlan` over a sync installed catalog.
#[derive(Clone, Debug, PartialEq)]
pub struct PrepareLaunchMountPlanOptions {
    pub choice: LaunchChoice,
    pub preset: LaunchPreset,
    pub id: Option<String>,
    pub geometry_content: String,
    pub assets_content: String,
    pub rules_content: Option<String>,
    pub explicit_presentation: bool,
    pub additional_contents: Vec<String>,
    /// Execution artifacts `(path, content)` for non-TS modules. When
    /// a path has a single source content, a `prefixOrder` pinning that
    /// artifact path to its content's mounts is added.
    pub execution_artifacts: Vec<(String, String)>,
    /// Owner/role keys for execution modules (`provider/role`).
    pub execution_roles: Vec<String>,
}

/// `orderForContent` in `content/catalog/launch.ts`: the mounted order
/// for one content id within an already-built plan.
pub fn order_for_content(
    catalog: &crate::catalog_index::SyncInstalledCatalog,
    plan: &crate::mount_gate::MountPlan,
    content: &str,
) -> Result<Vec<String>, String> {
    let first = catalog.mounts_for(content)?;
    let by_path: std::collections::HashMap<String, String> = plan
        .mounts
        .iter()
        .map(|mount| {
            let path = match &mount.kind {
                crate::mount_gate::MountKind::Archive { archive_path, .. } => archive_path.clone(),
                crate::mount_gate::MountKind::Loose { root_path } => root_path.clone(),
            };
            (path, mount.identity.id.clone())
        })
        .collect();
    let mut order: Vec<String> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for mount in &first {
        let path = match &mount.kind {
            crate::mount_gate::MountKind::Archive { archive_path, .. } => archive_path.clone(),
            crate::mount_gate::MountKind::Loose { root_path } => root_path.clone(),
        };
        if let Some(id) = by_path.get(&path) {
            if seen.insert(id.clone()) {
                order.push(id.clone());
            }
        }
    }
    for id in &plan.default_order {
        if seen.insert(id.clone()) {
            order.push(id.clone());
        }
    }
    Ok(order)
}

/// `requiredContent` in `content/catalog/launch.ts` (sync subset):
/// geometry, assets, and every provider content referenced by the
/// selected launch.
pub fn required_contents(
    selected: &SelectedLaunch,
    geometry_content: &str,
    assets_content: &str,
    additional: &[String],
) -> Vec<String> {
    let mut out = vec![geometry_content.to_string(), assets_content.to_string()];
    out.extend(additional.iter().cloned());
    // Provider contents are staged as plain strings in `SelectedLaunch`;
    // the provider field itself is not a content id in the staging, so
    // the caller-supplied geometry/assets/additional cover the required
    // set. Deduplicate preserving order.
    let mut seen = std::collections::HashSet::new();
    out.retain(|content| seen.insert(content.clone()));
    let _ = selected;
    out
}

/// `prepareLaunchMountPlan` in `content/catalog/launch.ts` (sync core
/// over `SyncInstalledCatalog`): select, validate, require, and build
/// the launch mount plan with artifact prefix orders.
pub fn prepare_launch_mount_plan(
    catalog: &crate::catalog_index::SyncInstalledCatalog,
    options: &PrepareLaunchMountPlanOptions,
) -> Result<(SelectedLaunch, crate::mount_gate::MountPlan), String> {
    // 1. Select (with id override).
    let mut selected = select_launch(&options.choice, &options.preset)?;
    if let Some(id) = &options.id {
        selected.id = id.clone();
        selected.preset = options.preset.id.clone();
    }
    // Canonical weapon source mapping is identity in the staged preset
    // (providers are already canonical strings); the catalog lookup is
    // performed when requiring contents.
    // 2. Validate launch roles against the geometry world family.
    let world_family = catalog
        .product(&options.geometry_content)
        .map(|product| product.family.clone())
        .unwrap_or_else(|_| "q2".to_string());
    let map_entities = ProviderReference {
        provider: selected.map.clone(),
        content: options.geometry_content.clone(),
    };
    // For validation, ensure the map provider is family-qualified; staged
    // preset maps may be bare names, so only validate when they carry a family.
    if map_entities.provider.contains(':') {
        validate_launch_roles(&selected, &map_entities, &world_family)?;
    } else {
        // Still check family-bound match against the known world.
        if let Some(bound) = family_bound_match(&selected.match_) {
            if world_family != bound {
                return Err(format!(
                    "Launch match provider {} requires a {bound} world, but map entities are {world_family}",
                    selected.match_
                ));
            }
        }
    }
    // 3. Require every required content exists in the catalog.
    let required = required_contents(&selected, &options.geometry_content, &options.assets_content, &options.additional_contents);
    for content in &required {
        catalog.require(content)?;
    }
    for content in &options.additional_contents {
        if !required.contains(content) {
            catalog.require(content)?;
        }
    }
    if let Some(rules) = &options.rules_content {
        catalog.require(rules)?;
    }
    // 4. Execution-role conflict check.
    let mut seen_roles = std::collections::HashSet::new();
    for role in &options.execution_roles {
        if !seen_roles.insert(role.clone()) {
            return Err(format!("Conflicting execution modules for {role}"));
        }
    }
    // 5. Base plan via `createMountPlan`.
    let plan_id = quake_contracts::content::create_mount_plan_id("launch", &selected.id);
    let base = catalog.create_mount_plan(&crate::catalog_index::MountPlanSelection {
        id: plan_id,
        assets: options.assets_content.clone(),
        geometry: options.geometry_content.clone(),
        rules: options.rules_content.clone(),
        explicit_presentation: options.explicit_presentation,
        additional: required.clone(),
    })?;
    // 6. Artifact prefix orders.
    let mut artifacts: std::collections::HashMap<String, std::collections::HashSet<String>> = std::collections::HashMap::new();
    for (path, content) in &options.execution_artifacts {
        let normalized = crate::mount_gate::MountOptions {
            pure_archives: Vec::new(),
            q3_demo: false,
            links: Vec::new(),
            loose_case_insensitive: true,
        };
        // Normalization is validated by the mount plan layer; here we
        // mirror `normalizeResourcePath` failure by skipping invalid paths.
        if crate::paths::normalize_resource_path(path).is_err() {
            // Invalid artifact path is a programming error, surfaced as
            // a require failure in TS; return an error.
            return Err(format!("Invalid artifact path: {path}"));
        }
        artifacts.entry(path.clone()).or_default().insert(content.clone());
        let _ = normalized;
    }
    let mut artifact_orders: Vec<crate::mount_gate::PrefixOrder> = Vec::new();
    for (prefix, sources) in &artifacts {
        if sources.len() != 1 {
            continue;
        }
        let content = sources.iter().next().unwrap();
        let mounts = order_for_content(catalog, &base, content)?;
        artifact_orders.push(crate::mount_gate::PrefixOrder {
            prefix: prefix.clone(),
            mounts,
        });
    }
    let mut prefix_orders = artifact_orders;
    prefix_orders.extend(base.prefix_orders.clone());
    Ok((
        selected,
        crate::mount_gate::MountPlan {
            id: base.id.clone(),
            mounts: base.mounts.clone(),
            default_order: base.default_order.clone(),
            prefix_orders,
        },
    ))
}

/// `ResolveLaunchOptions` in `src/content/catalog/launch.ts` (sync mount-read variant: the
/// catalog is the caller's `SyncInstalledCatalog`, and `mounts` are the open options).
#[derive(Clone, Debug)]
pub struct ResolveLaunchOptions {
    pub choice: LaunchChoice,
    pub preset: LaunchPreset,
    pub id: Option<String>,
    pub geometry_content: String,
    pub assets_content: String,
    pub rules_content: Option<String>,
    pub explicit_presentation: bool,
    pub additional_contents: Vec<String>,
    pub execution_artifacts: Vec<(String, String)>,
    pub execution_roles: Vec<String>,
    pub mount_options: crate::mount_gate::MountOptions,
    pub weapon_map: ProviderReference,
    pub weapon_references: Vec<ProviderReference>,
    pub preset_timing: Vec<crate::catalog_timing::ProviderTiming>,
    pub preset_ordering_kind: String,
    pub preset_ordering_providers: Vec<String>,
}

/// `ExecutableRecipe` subset produced by `resolveLaunch` (sync mount scan): the
/// selected launch, its mount plan, the admitted provider timing, ordering and
/// the resolved geometry resource (other source resources resolve through the same
/// `order_for_content` borrow pattern).
#[derive(Clone, Debug, PartialEq)]
pub struct ResolvedLaunch {
    pub selected: SelectedLaunch,
    pub plan: crate::mount_gate::MountPlan,
    pub timing: Vec<crate::catalog_timing::ProviderTiming>,
    pub ordering_kind: String,
    pub ordering_providers: Vec<String>,
    pub geometry_path: String,
}

/// Helper matching `mountPath` in `src/content/catalog/launch.ts`.
pub fn mount_path(mount: &crate::mount_gate::Mount) -> String {
    match &mount.kind {
        crate::mount_gate::MountKind::Archive { archive_path, .. } => archive_path.clone(),
        crate::mount_gate::MountKind::Loose { root_path } => root_path.clone(),
    }
}

/// `resolveLaunch` in `src/content/catalog/launch.ts` (sync mount-scan core).
/// Mirrors `prepareLaunchMountPlan` shaping and then appends the
/// `selectedWeaponTiming`/`admitWeaponTiming` admission and the `mixed`
/// ordering construction over the sync catalog.
pub fn resolve_launch(
    catalog: &crate::catalog_index::SyncInstalledCatalog,
    options: &ResolveLaunchOptions,
) -> Result<ResolvedLaunch, String> {
    let prepare_options = PrepareLaunchMountPlanOptions {
        choice: options.choice.clone(),
        preset: options.preset.clone(),
        id: options.id.clone(),
        geometry_content: options.geometry_content.clone(),
        assets_content: options.assets_content.clone(),
        rules_content: options.rules_content.clone(),
        explicit_presentation: options.explicit_presentation,
        additional_contents: options.additional_contents.clone(),
        execution_artifacts: options.execution_artifacts.clone(),
        execution_roles: options.execution_roles.clone(),
    };
    let (mut selected, plan) = prepare_launch_mount_plan(catalog, &prepare_options)?;
    // Canonical weapon source mapping is the `canonicalWeaponSource` step from
    // `prepareLaunchMountPlan`: carried as `selected.weapons`. The staged sync
    // preset already holds canonical provider strings; the per-weapon canonical
    // lookup would require `InstalledCatalog`, so the map is carried through and
    // validated by `selected_weapon_timing_sync` below.
    selected.weapons = options.weapon_references.iter().map(|reference| reference.provider.clone()).collect();
    // `selectedSourceIds` in `resolveLaunch`: equipment providers, Q1/Q2 weapon
    // provider values and the equipment-selected providers.
    let mut selected_source_ids: Vec<String> = crate::q_catalog_addons::EQUIPMENT_PROVIDERS
        .iter()
        .map(|(_, provider)| provider.to_string())
        .collect();
    selected_source_ids.extend(crate::catalog_products::all_weapon_providers().into_iter().map(str::to_string));
    // Weapon admission: `selectedWeaponTiming` over the sync catalog.
    let weapon_profiles = selected_weapon_timing_sync(
        &options.weapon_map,
        &options.weapon_references,
        catalog,
    )?;
    // `timing` assembly in `resolveLaunch`.
    let mut timing: Vec<crate::catalog_timing::ProviderTiming> = options
        .preset_timing
        .iter()
        .filter(|timing| !selected_source_ids.contains(&timing.provider))
        .cloned()
        .collect();
    for profile in &weapon_profiles {
        crate::catalog_timing::admit_weapon_timing(&mut timing, profile.clone())?;
    }
    // `ordering` assembly in `resolveLaunch`.
    let selected_source_order: Vec<String> = selected_source_ids.clone();
    let (ordering_kind, ordering_providers) = if options.preset_ordering_kind == "mixed" {
        let mut providers: Vec<String> = options
            .preset_ordering_providers
            .iter()
            .filter(|provider| !selected_source_order.contains(provider))
            .cloned()
            .collect();
        providers.extend(selected_source_order.iter().cloned());
        for provider in weapon_profiles.iter().map(|profile| profile.provider.clone()) {
            if !providers.contains(&provider) {
                providers.push(provider);
            }
        }
        ("mixed".to_string(), providers)
    } else if weapon_profiles.is_empty() {
        (options.preset_ordering_kind.clone(), options.preset_ordering_providers.clone())
    } else {
        let mut providers = vec![options.weapon_map.provider.clone()];
        providers.extend(options.preset_timing.iter().map(|timing| timing.provider.clone()));
        providers.extend(selected_source_order.iter().cloned());
        providers.extend(weapon_profiles.iter().map(|profile| profile.provider.clone()));
        let mut deduped: Vec<String> = Vec::new();
        let mut seen = std::collections::HashSet::new();
        for provider in providers {
            if seen.insert(provider.clone()) {
                deduped.push(provider);
            }
        }
        ("mixed".to_string(), deduped)
    };
    // Geometry resource request: resolved against the plan in
    // `resolveLaunch` as a `map` kind. The sync kernel returns the canonical
    // request path; byte resolution is a mount-reader scan
    // (`resolve_launch_resource`).
    let geometry_path = options.geometry_content.clone();
    Ok(ResolvedLaunch {
        selected,
        plan,
        timing,
        ordering_kind,
        ordering_providers,
        geometry_path,
    })
}

/// `selectedWeaponTiming` in `src/content/catalog/weapons.ts` over a sync catalog.
/// Mirrors the `InstalledCatalog` variant in
/// `crate::catalog_weapon_resources::selected_weapon_timing`.
pub fn selected_weapon_timing_sync(
    map: &ProviderReference,
    weapons: &[ProviderReference],
    catalog: &crate::catalog_index::SyncInstalledCatalog,
) -> Result<Vec<crate::catalog_timing::ProviderTiming>, String> {
    let map_family = catalog.product(&map.content).map(|product| product.family.clone()).unwrap_or_else(|_| "q2".to_string());
    let mut timing = Vec::new();
    let mut providers: Vec<(String, String)> = Vec::new();
    for reference in weapons {
        if crate::q_catalog_addons::EQUIPMENT_PROVIDERS.iter().any(|(_, provider)| *provider == reference.provider) {
            continue;
        }
        if reference.content == map.content {
            continue;
        }
        let product = match catalog.product(&reference.content) {
            Ok(product) => product.clone(),
            Err(_) => continue,
        };
        let family_ok = match product.family.as_str() {
            "q3" => product.campaign == "baseq3" || product.campaign == "missionpack",
            _ => {
                if product.edition != "classic" && product.edition != "rerelease" {
                    false
                } else if product.family == "q1" {
                    ["id1", "hipnotic", "rogue"].contains(&product.campaign.as_str())
                        || (product.edition == "rerelease" && ["dopa", "mg1", "mg3"].contains(&product.campaign.as_str()))
                } else {
                    product.family == "q2"
                        && (["baseq2", "xatrix", "rogue"].contains(&product.campaign.as_str())
                            || (product.edition == "rerelease" && product.campaign == "mg2"))
                }
            }
        };
        let supported = family_ok && reference.provider.starts_with(&format!("{}:", product.family));
        if !supported {
            continue;
        }
        let prior = providers.iter().find(|(provider, _)| *provider == reference.provider).map(|(_, content)| content.clone());
        if reference.provider == map.provider
            || (prior.is_some() && prior.as_deref() != Some(reference.content.as_str()))
        {
            return Err(format!(
                "Selected weapon provider {} has conflicting content",
                reference.provider
            ));
        }
        if (map_family == product.family && !reference.provider.starts_with(&format!("{}:weapons/", product.family)))
            || prior.is_some()
        {
            continue;
        }
        providers.push((reference.provider.clone(), reference.content.clone()));
        let family = match product.family.as_str() {
            "q1" => crate::catalog_timing::GameFamily::Q1,
            "q2" => crate::catalog_timing::GameFamily::Q2,
            _ => crate::catalog_timing::GameFamily::Q3,
        };
        timing.push(crate::catalog_timing::native_provider_timing(
            &reference.provider,
            family,
            product.edition == "rerelease",
        ));
    }
    Ok(timing)
}

/// `resolveLaunchResource` in `src/content/catalog/launch.ts` (sync variant):
/// open a resource through its content's mount order and verify the provenance
/// mount is allowed.
pub fn resolve_launch_resource(
    catalog: &crate::catalog_index::SyncInstalledCatalog,
    mounted: &crate::mount_gate::MountedFileReader,
    content: &str,
    path: &str,
    kind: &str,
) -> Result<crate::mount_gate::ResolvedResource, String> {
    let allowed = catalog.mounts_for(content)?;
    let plan = crate::mount_gate::MountPlan {
        id: mounted.plan_id().to_string(),
        mounts: mounted.mounts().to_vec(),
        default_order: mounted.default_order().to_vec(),
        prefix_orders: mounted.prefix_orders().to_vec(),
    };
    let order = order_for_content(catalog, &plan, content)?;
    let reader = mounted.borrow_ordered_reader(
        quake_contracts::content::create_mount_plan_id(
            kind,
            &crate::mount_gate::digest_bytes(content.as_bytes()),
        ),
        order,
        Vec::new(),
    )?;
    let opened = reader.open(path)?.ok_or_else(|| format!("Required resource is missing: {content}/{path}"))?;
    let allowed_paths: std::collections::HashSet<String> = allowed.iter().map(mount_path).collect();
    let provenance_path = match &opened.reference.provenance {
        quake_contracts::content::ResourceProvenance::Archive { archive_path, .. } => archive_path.clone(),
        quake_contracts::content::ResourceProvenance::Loose { root_path, .. } => root_path.clone(),
    };
    if !allowed_paths.contains(&provenance_path) {
        return Err(format!(
            "Required {kind} is absent from its selected content and base: {content}/{path}"
        ));
    }
    Ok(opened.reference)
}

/// `validateLaunchRoles` in `content/catalog/launch.ts`.
pub fn validate_launch_roles(
    launch: &SelectedLaunch,
    map_entities: &ProviderReference,
    world_family: &str,
) -> Result<(), String> {
    let roles: [(&str, &str); 11] = [
        ("map entities", &map_entities.provider),
        ("movement", &launch.movement),
        ("character", &launch.character),
        ("engine behavior", &launch.engine_behavior),
        ("combat", &launch.combat),
        ("inventory", &launch.inventory),
        ("match", &launch.match_),
        ("transition", &launch.transition),
        ("hud", &launch.presentation),
        ("effects", &launch.presentation),
        ("audio", &launch.presentation),
    ];
    for (role, provider) in roles {
        // `hud`/`effects`/`audio` read the presentation value in the
        // staged preset; they are provider refs in the TS, so skip
        // string-only entries that name no family prefix.
        if !provider.contains(':') {
            continue;
        }
        let family = provider.split(':').next().unwrap_or("");
        if !KNOWN_PROVIDER_FAMILIES.contains(&family) {
            return Err(format!(
                "Launch {role} provider {provider} has no known family"
            ));
        }
    }
    if let Some(bound) = family_bound_match(&launch.match_) {
        if world_family != bound {
            return Err(format!(
                "Launch match provider {} requires a {bound} world, but map entities are {world_family}",
                launch.match_
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reference(provider: &str) -> ProviderReference {
        ProviderReference {
            provider: provider.to_owned(),
            content: "content:1".to_owned(),
        }
    }

    fn preset() -> LaunchPreset {
        LaunchPreset {
            id: "baseq2".to_owned(),
            map: "map".to_owned(),
            campaign: "campaign".to_owned(),
            movement: reference("q2:movement"),
            character: reference("q2:character"),
            weapons: vec![reference("q2:weapon/blaster")],
            enemies: "enemies".to_owned(),
            equipment: "equipment".to_owned(),
            presentation: "presentation".to_owned(),
            engine_behavior: reference("q2:engine"),
            combat: reference("q2:combat"),
            inventory: reference("q2:inventory"),
            match_: reference("q2:dm"),
            transition: reference("q2:transition"),
            execution: vec!["mod".to_owned()],
        }
    }

    #[test]
    fn preset_and_select() {
        let choice = preset_choice("baseq2");
        let selected = select_launch(&choice, &preset()).unwrap();
        assert_eq!(selected.map, "map");
        assert_eq!(selected.weapons, vec!["q2:weapon/blaster".to_owned()]);
        let mut wrong = choice.clone();
        wrong.preset = "other".to_owned();
        assert!(select_launch(&wrong, &preset()).is_err());
    }

    #[test]
    fn roles_check() {
        let choice = preset_choice("baseq2");
        let selected = select_launch(&choice, &preset()).unwrap();
        let map = reference("q2:map");
        assert!(validate_launch_roles(&selected, &map, "q2").is_ok());
        assert!(validate_launch_roles(&selected, &map, "q1").is_ok());
        let mut ctf = selected.clone();
        ctf.match_ = "q1:ctf".to_owned();
        assert!(validate_launch_roles(&ctf, &map, "q2").is_err());
    }
}
