// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 guest recipe validation.
//! Port of `assertQ3GuestRecipe` from
//! `src/app/bootstrap/simulation/q3/guest-artifact.ts`: a Q3 QVM or
//! native server game must be the recipe's sole execution module, use
//! the recipe's map-entity provider, select one weapon provider, and
//! retain the Q3 clock.

use quake_persistence::recipe::{ExecutableRecipe, ProviderReference, ResolvedExecutionModule};

fn same_owner(left: &ProviderReference, right: &ProviderReference) -> bool {
    left.provider == right.provider && left.content == right.content
}

/// `prepareQ3Game` artifact path: only `vm/qagame.qvm` (case-insensitive).
pub fn q3_qagame_artifact_path_valid(path: &str) -> bool {
    path.to_lowercase() == "vm/qagame.qvm"
}

/// `prepareQ3Game` QVM ABI version: modern profiles use 8, else 7.
pub fn q3_qvm_abi_version(profile: &str) -> i32 {
    if profile == "q3-modern" {
        8
    } else {
        7
    }
}

/// `prepareQ3NativeGame`: Quake Live table-interface modules are rejected.
pub fn q3_native_profile_supported(profile: &str) -> bool {
    profile != "quake-live-elf"
}

/// `assertQ3GuestRecipe`.
pub fn assert_q3_guest_recipe(
    recipe: &ExecutableRecipe,
    execution: &ResolvedExecutionModule,
) -> Result<(), String> {
    let owner = &recipe.map_entities;
    let (api, execution_owner, role) = match execution {
        ResolvedExecutionModule::TypeScript { owner, role, api, .. }
        | ResolvedExecutionModule::Artifact { owner, role, api, .. } => (api, owner, role),
        ResolvedExecutionModule::Native { owner, role, api, .. } => (api, owner, role),
    };

    let message = "Q3 bytecode requires one native Q3 server game, map-defined actors and supported source providers";
    if api != "q3-qagame"
        || role != "server-game"
        || !same_owner(execution_owner, owner)
        || recipe.execution.len() != 1
        || recipe.execution[0] != *execution
        || recipe.weapons.len() != 1
        || ![
            &recipe.engine_behavior,
            &recipe.combat,
            &recipe.inventory,
            &recipe.match_provider,
            &recipe.transition,
        ]
        .iter()
        .all(|reference| same_owner(reference, owner))
        || matches!(recipe.enemies, quake_persistence::recipe::EnemySelection::Players { .. })
        || !recipe
            .timing
            .iter()
            .any(|(provider, clock, _)| provider == &owner.provider && clock.starts_with("Q3"))
    {
        return Err(message.to_string());
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use quake_persistence::recipe::{
        CampaignSelection, CharacterSelection, EnemySelection, EnvironmentSelection,
        EquipmentSelection, GrappleSelection, HandGrenadeSelection, PresentationSelection,
        ResolvedMountPlan, ResolvedResourceReference,
    };

    fn provider() -> ProviderReference {
        ProviderReference { provider: "q3:base".to_string(), content: "q3:base:id1:1".to_string() }
    }

    fn resource() -> ResolvedResourceReference {
        ResolvedResourceReference {
            id: "artifact".to_string(),
            requested_path: "vm/qagame.qvm".to_string(),
            provenance: quake_contracts::content::ResourceProvenance::Loose {
                mount: quake_contracts::content::MountIdentity { content: String::new(), id: String::new(), generation: 0 },
                root_path: String::new(),
                member_path: String::new(),
            },
            digest: String::new(),
            byte_length: 0,
            resolution: quake_contracts::content::ResourceResolution::DefaultOrder { plan: String::new(), rank: 0 },
        }
    }

    fn recipe(execution: ResolvedExecutionModule) -> ExecutableRecipe {
        let owner = provider();
        ExecutableRecipe {
            schema_version: 3,
            id: "recipe".to_string(),
            preset: "recipe".to_string(),
            map_geometry_content: "geometry".to_string(),
            map_geometry: resource(),
            map_entities: owner.clone(),
            campaign: CampaignSelection::None,
            movement: owner.clone(),
            character: CharacterSelection { definition: owner.clone(), appearance: owner.clone() },
            weapons: vec![owner.clone()],
            equipment: EquipmentSelection { grapple: GrappleSelection::Disabled, hand_grenades: HandGrenadeSelection::Disabled },
            enemies: EnemySelection::MapDefined,
            presentation: PresentationSelection {
                doppler: String::new(),
                environment: EnvironmentSelection::Disabled,
                assets: String::new(),
                hud: owner.clone(),
                effects: owner.clone(),
                audio: owner.clone(),
            },
            engine_behavior: owner.clone(),
            combat: owner.clone(),
            inventory: owner.clone(),
            match_provider: owner.clone(),
            transition: owner.clone(),
            execution: vec![execution],
            mounts: ResolvedMountPlan { id: "mounts".to_string(), mounts: Vec::new(), default_order: Vec::new(), prefix_orders: Vec::new() },
            resources: Vec::new(),
            timing: vec![("q3:base".to_string(), "Q3 { server_frame_milliseconds: 100 }".to_string(), "Binary64".to_string())],
            ordering: "recipe".to_string(),
        }
    }

    #[test]
    fn valid_artifact_recipe() {
        let execution = ResolvedExecutionModule::Artifact {
            owner: provider(),
            artifact: resource(),
            role: "server-game".to_string(),
            api: "q3-qagame".to_string(),
        };
        let valid_recipe = recipe(execution.clone());
        assert!(assert_q3_guest_recipe(&valid_recipe, &execution).is_ok());
    }

    #[test]
    fn rejects_extra_execution() {
        let execution = ResolvedExecutionModule::Native {
            owner: provider(),
            artifact: resource(),
            profile: "linux".to_string(),
            role: "server-game".to_string(),
            api: "q3-qagame".to_string(),
        };
        let mut valid_recipe = recipe(execution.clone());
        valid_recipe.execution.push(execution.clone());
        assert!(assert_q3_guest_recipe(&valid_recipe, &execution).is_err());
    }

    #[test]
    fn rejects_player_enemies() {
        let execution = ResolvedExecutionModule::Artifact {
            owner: provider(),
            artifact: resource(),
            role: "server-game".to_string(),
            api: "q3-qagame".to_string(),
        };
        let mut valid_recipe = recipe(execution.clone());
        valid_recipe.enemies = EnemySelection::Players { character: provider() };
        assert!(assert_q3_guest_recipe(&valid_recipe, &execution).is_err());
    }

    #[test]
    fn artifact_gates() {
        assert!(q3_qagame_artifact_path_valid("VM/QAGAME.QVM"));
        assert!(!q3_qagame_artifact_path_valid("vm/cgame.qvm"));
        assert_eq!(q3_qvm_abi_version("q3-modern"), 8);
        assert_eq!(q3_qvm_abi_version("q3-legacy"), 7);
        assert!(!q3_native_profile_supported("quake-live-elf"));
        assert!(q3_native_profile_supported("windows-i386"));
    }
}
