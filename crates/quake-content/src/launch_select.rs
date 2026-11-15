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
