// SPDX-License-Identifier: GPL-2.0-or-later
//! Executable recipe declarations.
//! Port of `src/persistence/recipe.ts` (`readContentId`,
//! `readProvider`, `readResource`, `readCharacter`,
//! `readEquipment` and the mount/campaign/environment/
//! presentation/execution decoders).

use serde_json::Value;

use quake_contracts::content::{
    create_mount_id, create_mount_plan_id, create_recipe_id, create_resource_id, is_content_id,
};
use quake_contracts::source_match::SourceTeamAlias;

use crate::execution::{read_api, read_module, read_native_abi, read_native_call_abi};
use crate::save_profiles::{read_clock, read_digest, read_numeric, read_ordering};
use crate::save_value::{namespaced, SaveFormatError, SaveReader};

fn identity_parts(reader: &SaveReader<'_>, prefix: &str) -> Result<(String, String), SaveFormatError> {
    let text = reader.string()?;
    let parts: Vec<&str> = text.split(':').collect();
    if parts.len() != 3 || parts[0] != prefix || parts[1].is_empty() || parts[2].is_empty() {
        return reader.fail(format!("expected a {prefix} identity").as_str());
    }
    Ok((parts[1].to_string(), parts[2].to_string()))
}

pub fn read_recipe_id(reader: &SaveReader<'_>) -> Result<String, SaveFormatError> {
    let (name, revision) = identity_parts(reader, "recipe")?;
    Ok(create_recipe_id(&name, &revision))
}

pub fn read_mount_id(reader: &SaveReader<'_>) -> Result<String, SaveFormatError> {
    let (namespace, name) = identity_parts(reader, "mount")?;
    Ok(create_mount_id(&namespace, &name))
}

pub fn read_mount_plan_id(reader: &SaveReader<'_>) -> Result<String, SaveFormatError> {
    let (name, revision) = identity_parts(reader, "mount-plan")?;
    Ok(create_mount_plan_id(&name, &revision))
}

/// `readContentId`.
pub fn read_content_id(reader: &SaveReader<'_>) -> Result<String, SaveFormatError> {
    let value = reader.string()?;
    if !is_content_id(&value) {
        return reader.fail("expected a content identity");
    }
    Ok(value)
}

/// Provider reference.
#[derive(Clone, Debug, PartialEq)]
pub struct ProviderReference {
    pub provider: String,
    pub content: String,
}

/// `readProvider`.
pub fn read_provider(reader: &SaveReader<'_>) -> Result<ProviderReference, SaveFormatError> {
    Ok(ProviderReference {
        provider: namespaced(&reader.field("provider")?)?,
        content: read_content_id(&reader.field("content")?)?,
    })
}

/// Content mount identity.
#[derive(Clone, Debug, PartialEq)]
pub struct RecipeMountIdentity {
    pub id: String,
    pub content: String,
    pub generation: i64,
}

/// Content mount.
#[derive(Clone, Debug, PartialEq)]
pub enum ContentMount {
    Loose { identity: quake_contracts::content::MountIdentity, root_path: String },
    Archive { identity: quake_contracts::content::MountIdentity, format: String, archive_path: String, archive_digest: String },
}

fn read_mount(reader: &SaveReader<'_>) -> Result<ContentMount, SaveFormatError> {
    let identity = reader.field("identity")?;
    let identity = quake_contracts::content::MountIdentity {
        id: read_mount_id(&identity.field("id")?)?,
        content: read_content_id(&identity.field("content")?)?,
        generation: identity.field("generation")?.integer(0)?,
    };
    if reader.field("kind")?.choice(&["archive", "loose"])? == "loose" {
        Ok(ContentMount::Loose {
            identity,
            root_path: reader.field("rootPath")?.string()?,
        })
    } else {
        Ok(ContentMount::Archive {
            identity,
            format: reader.field("format")?.choice(&["pak", "pk3", "kpf", "zip"])?,
            archive_path: reader.field("archivePath")?.string()?,
            archive_digest: read_digest(
                reader.field("archiveDigest")?.raw().ok_or_else(|| SaveFormatError {
                    path: "archiveDigest".to_string(),
                    message: "expected a SHA-256 content digest".to_string(),
                })?,
            )?,
        })
    }
}

fn read_archive(reader: &SaveReader<'_>) -> Result<ContentMount, SaveFormatError> {
    match read_mount(reader)? {
        mount @ ContentMount::Archive { .. } => Ok(mount),
        _ => reader.fail("expected an archive mount"),
    }
}

/// Resource provenance.
#[derive(Clone, Debug, PartialEq)]
pub enum RecipeProvenance {
    Archive { member_path: String, mount: ContentMount, member_index: i64 },
    Loose { member_path: String, mount: ContentMount },
}

fn read_provenance(reader: &SaveReader<'_>) -> Result<quake_contracts::content::ResourceProvenance, SaveFormatError> {
    let member_path = reader.field("memberPath")?.string()?;
    if reader.field("kind")?.choice(&["archive", "loose"])? == "archive" {
        let mount = read_archive(&reader.field("mount")?)?;
        let ContentMount::Archive { identity, archive_path, archive_digest, .. } = mount else {
            return reader.fail("expected an archive mount");
        };
        Ok(quake_contracts::content::ResourceProvenance::Archive {
            mount: identity,
            archive_path,
            archive_digest,
            member_index: reader.field("memberIndex")?.integer(0)?,
            member_path,
        })
    } else {
        let mount = read_mount(&reader.field("mount")?)?;
        let ContentMount::Loose { identity, root_path } = mount else {
            return reader.fail("expected a loose mount");
        };
        Ok(quake_contracts::content::ResourceProvenance::Loose {
            mount: identity,
            root_path,
            member_path,
        })
    }
}

/// Resource resolution.
#[derive(Clone, Debug, PartialEq)]
pub enum RecipeResolution {
    DefaultOrder { plan: String, rank: i64 },
    PrefixOrder { plan: String, rank: i64, prefix: String },
    Link { plan: String, source_prefix: String, target_path: String },
}

fn read_resolution(reader: &SaveReader<'_>) -> Result<quake_contracts::content::ResourceResolution, SaveFormatError> {
    let plan = read_mount_plan_id(&reader.field("plan")?)?;
    let kind = reader.field("kind")?.choice(&["default-order", "prefix-order", "link"])?;
    match kind.as_str() {
        "default-order" => Ok(quake_contracts::content::ResourceResolution::DefaultOrder {
            plan,
            rank: reader.field("rank")?.integer(0)?,
        }),
        "prefix-order" => Ok(quake_contracts::content::ResourceResolution::PrefixOrder {
            plan,
            rank: reader.field("rank")?.integer(0)?,
            prefix: reader.field("prefix")?.string()?,
        }),
        _ => Ok(quake_contracts::content::ResourceResolution::Link {
            plan,
            source_prefix: reader.field("sourcePrefix")?.string()?,
            target_path: reader.field("targetPath")?.string()?,
        }),
    }
}

/// Resolved resource reference.
#[derive(Clone, Debug, PartialEq)]
pub struct ResolvedResourceReference {
    pub id: String,
    pub requested_path: String,
    pub provenance: quake_contracts::content::ResourceProvenance,
    pub digest: String,
    pub byte_length: i64,
    pub resolution: quake_contracts::content::ResourceResolution,
}

/// `readResource`.
pub fn read_resource(reader: &SaveReader<'_>) -> Result<ResolvedResourceReference, SaveFormatError> {
    let requested_path = reader.field("requestedPath")?.string()?;
    let provenance = read_provenance(&reader.field("provenance")?)?;
    let digest = read_digest(
        reader.field("digest")?.raw().ok_or_else(|| SaveFormatError {
            path: "digest".to_string(),
            message: "expected a SHA-256 content digest".to_string(),
        })?,
    )?;
    let byte_length = reader.field("byteLength")?.integer(0)?;
    let resolution = read_resolution(&reader.field("resolution")?)?;
    let contracts_provenance = provenance.clone();
    let contracts_resolution = resolution.clone();
    let id = create_resource_id(&requested_path, &contracts_provenance, &digest, byte_length, &contracts_resolution);
    if reader.field("id")?.string()? != id {
        return reader.fail("resource identity differs from its provenance");
    }
    Ok(ResolvedResourceReference {
        id,
        requested_path,
        provenance,
        digest,
        byte_length,
        resolution,
    })
}

/// Resolved mount plan.
#[derive(Clone, Debug, PartialEq)]
pub struct ResolvedMountPlan {
    pub id: String,
    pub mounts: Vec<ContentMount>,
    pub default_order: Vec<String>,
    pub prefix_orders: Vec<(String, Vec<String>)>,
}

fn read_mount_plan(reader: &SaveReader<'_>) -> Result<ResolvedMountPlan, SaveFormatError> {
    Ok(ResolvedMountPlan {
        id: read_mount_plan_id(&reader.field("id")?)?,
        mounts: reader.field("mounts")?.list(|entry| read_mount(&entry))?,
        default_order: reader
            .field("defaultOrder")?
            .list(|entry| read_mount_id(&entry))?,
        prefix_orders: reader
            .field("prefixOrders")?
            .list(|order| {
                Ok((
                    order.field("prefix")?.string()?,
                    order
                        .field("mounts")?
                        .list(|entry| read_mount_id(&entry))?,
                ))
            })?,
    })
}

/// Campaign selection.
#[derive(Clone, Debug, PartialEq)]
pub enum CampaignSelection {
    None,
    Campaign { mission: ProviderReference, gamecode: ProviderReference },
}

fn read_campaign(reader: &SaveReader<'_>) -> Result<CampaignSelection, SaveFormatError> {
    if reader.field("kind")?.choice(&["none", "campaign"])? == "none" {
        Ok(CampaignSelection::None)
    } else {
        Ok(CampaignSelection::Campaign {
            mission: read_provider(&reader.field("mission")?)?,
            gamecode: read_provider(&reader.field("gamecode")?)?,
        })
    }
}

/// Character selection.
#[derive(Clone, Debug, PartialEq)]
pub struct CharacterSelection {
    pub definition: ProviderReference,
    pub appearance: ProviderReference,
}

/// `readCharacter`.
pub fn read_character(reader: &SaveReader<'_>) -> Result<CharacterSelection, SaveFormatError> {
    Ok(CharacterSelection {
        definition: read_provider(&reader.field("definition")?)?,
        appearance: read_provider(&reader.field("appearance")?)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_identity_parts() {
        let value = json!("recipe:base:1");
        let reader = SaveReader::with_path(&value, "id");
        assert_eq!(read_recipe_id(&reader).unwrap(), "recipe:base:1");
        let bad = json!("wrong:base:1");
        assert!(read_recipe_id(&SaveReader::with_path(&bad, "id")).is_err());
    }

    #[test]
    fn projects_components() {
        let reference = |content: &str| ProviderReference {
            provider: "p".to_string(),
            content: content.to_string(),
        };
        let unused_resource = |id: &str| ResolvedResourceReference {
            id: id.to_string(),
            requested_path: String::new(),
            provenance: quake_contracts::content::ResourceProvenance::Loose {
                mount: quake_contracts::content::MountIdentity {
                    content: String::new(),
                    id: String::new(),
                    generation: 0,
                },
                root_path: String::new(),
                member_path: String::new(),
            },
            digest: String::new(),
            byte_length: 0,
            resolution: quake_contracts::content::ResourceResolution::DefaultOrder {
                plan: String::new(),
                rank: 0,
            },
        };
        let recipe = ExecutableRecipe {
            schema_version: 3,
            id: "r".to_string(),
            preset: "r".to_string(),
            map_geometry_content: "g".to_string(),
            map_geometry: unused_resource("g"),
            map_entities: reference("q1:classic:id1:1"),
            campaign: CampaignSelection::None,
            movement: reference("q1:classic:id1:2"),
            character: CharacterSelection {
                definition: reference("d"),
                appearance: reference("a"),
            },
            weapons: Vec::new(),
            equipment: EquipmentSelection {
                grapple: GrappleSelection::Disabled,
                hand_grenades: HandGrenadeSelection::Disabled,
            },
            enemies: EnemySelection::MapDefined,
            presentation: PresentationSelection {
                doppler: String::new(),
                environment: EnvironmentSelection::Disabled,
                assets: String::new(),
                hud: reference("h"),
                effects: reference("e"),
                audio: reference("a2"),
            },
            engine_behavior: reference("q1:classic:id1:3"),
            combat: reference("q1:classic:id1:4"),
            inventory: reference("q1:classic:id1:5"),
            match_provider: reference("q1:classic:id1:6"),
            transition: reference("q1:classic:id1:7"),
            execution: Vec::new(),
            mounts: ResolvedMountPlan {
                id: "m".to_string(),
                mounts: Vec::new(),
                default_order: Vec::new(),
                prefix_orders: Vec::new(),
            },
            resources: Vec::new(),
            timing: Vec::new(),
            ordering: "r".to_string(),
        };
        assert_eq!(
            recipe_components(&recipe),
            ["q1:classic:id1:1", "q1:classic:id1:3", "q1:classic:id1:6", "q1:classic:id1:4", "q1:classic:id1:2"]
        );
    }

    #[test]
    fn reads_provider() {
        let value = json!({"provider": "world:gameplay", "content": "q1:classic:id1:1"});
        let reader = SaveReader::with_path(&value, "provider");
        let provider = read_provider(&reader).unwrap();
        assert_eq!(provider.provider, "world:gameplay");
        assert_eq!(provider.content, "q1:classic:id1:1");
    }

    #[test]
    fn reads_equipment() {
        let value = json!({
            "grapple": {"kind": "disabled"},
            "handGrenades": {
                "kind": "enabled",
                "source": {"provider": "world:gameplay", "content": "q1:classic:id1:1"},
                "binding": "offhand",
                "edition": "classic",
                "initialAmmo": 1,
                "capacity": 2
            }
        });
        let reader = SaveReader::with_path(&value, "equipment");
        let equipment = read_equipment(&reader).unwrap();
        assert_eq!(equipment.grapple, GrappleSelection::Disabled);
    }

    #[test]
    fn rejects_over_capacity_grenades() {
        let value = json!({
            "grapple": {"kind": "disabled"},
            "handGrenades": {
                "kind": "enabled",
                "source": {"provider": "world:gameplay", "content": "q1:classic:id1:1"},
                "binding": "offhand",
                "edition": "classic",
                "initialAmmo": 5,
                "capacity": 2
            }
        });
        let reader = SaveReader::with_path(&value, "equipment");
        assert!(read_equipment(&reader).is_err());
    }

    #[test]
    fn recipe_requires_schema_version() {
        let value = json!({"schemaVersion": 2});
        let reader = SaveReader::with_path(&value, "recipe");
        assert!(read_recipe(&reader).is_err());
    }

    #[test]
    fn reads_character() {
        let value = json!({
            "definition": {"provider": "world:actors", "content": "q1:classic:id1:1"},
            "appearance": {"provider": "world:actors", "content": "q1:classic:id1:1"}
        });
        let reader = SaveReader::with_path(&value, "character");
        let character = read_character(&reader).unwrap();
        assert_eq!(character.definition.provider, "world:actors");
    }
}


/// Monster selection target.
#[derive(Clone, Debug, PartialEq)]
pub enum MonsterSelectionTarget {
    Native { kind: String },
    Source { source: ProviderReference, classname: String },
}

/// Enemy selection.
#[derive(Clone, Debug, PartialEq)]
pub enum EnemySelection {
    MapDefined,
    Players { character: ProviderReference },
    Replace {
        default: MonsterSelectionTarget,
        by_classname: Vec<(String, MonsterSelectionTarget)>,
    },
}

fn read_monster_target(reader: &SaveReader<'_>) -> Result<MonsterSelectionTarget, SaveFormatError> {
    if reader.field("kind").is_ok_and(|kind| kind.raw().is_some_and(|raw| raw.is_string())) {
        let kind = reader.field("kind")?.literal_string("map-defined")?;
        let Some(Value::Object(map)) = reader.raw() else {
            return reader.fail("expected only a native monster target kind");
        };
        if map.keys().any(|key| key != "kind") {
            return reader.fail("expected only a native monster target kind");
        }
        return Ok(MonsterSelectionTarget::Native { kind });
    }
    Ok(MonsterSelectionTarget::Source {
        source: read_provider(&reader.field("source")?)?,
        classname: reader.field("classname")?.string()?,
    })
}

/// `readEnemies`.
pub fn read_enemies(reader: &SaveReader<'_>) -> Result<EnemySelection, SaveFormatError> {
    let kind = reader.field("kind")?.choice(&["map-defined", "replace", "players"])?;
    match kind.as_str() {
        "map-defined" => Ok(EnemySelection::MapDefined),
        "players" => Ok(EnemySelection::Players {
            character: read_provider(&reader.field("character")?)?,
        }),
        _ => {
            let default = read_monster_target(&reader.field("default")?)?;
            let overrides = reader.field("byClassname")?;
            let Some(Value::Object(map)) = overrides.raw() else {
                return overrides.fail("expected authored classname replacements");
            };
            let names: Vec<String> = map.keys().cloned().collect();
            let mut by_classname = Vec::new();
            for name in names {
                by_classname.push((name.clone(), read_monster_target(&overrides.field(&name)?)?));
            }
            Ok(EnemySelection::Replace {
                default,
                by_classname,
            })
        }
    }
}

/// Environment selection.
#[derive(Clone, Debug, PartialEq)]
pub enum EnvironmentSelection {
    AudioContent,
    Disabled,
    Selected { content: String, path: String },
}

/// `readEnvironment`.
pub fn read_environment(reader: &SaveReader<'_>) -> Result<EnvironmentSelection, SaveFormatError> {
    if reader.raw().is_none() || matches!(reader.raw(), Some(Value::Null)) {
        return Ok(EnvironmentSelection::AudioContent);
    }
    let kind = reader.field("kind")?.choice(&["audio-content", "disabled", "selected"])?;
    match kind.as_str() {
        "audio-content" => Ok(EnvironmentSelection::AudioContent),
        "disabled" => Ok(EnvironmentSelection::Disabled),
        _ => {
            let resource = reader.field("resource")?;
            Ok(EnvironmentSelection::Selected {
                content: read_content_id(&resource.field("content")?)?,
                path: resource.field("path")?.string()?,
            })
        }
    }
}

/// Presentation selection.
#[derive(Clone, Debug, PartialEq)]
pub struct PresentationSelection {
    pub doppler: String,
    pub environment: EnvironmentSelection,
    pub assets: String,
    pub hud: ProviderReference,
    pub effects: ProviderReference,
    pub audio: ProviderReference,
}

/// `readPresentation`.
pub fn read_presentation(reader: &SaveReader<'_>) -> Result<PresentationSelection, SaveFormatError> {
    let doppler = reader.field("doppler")?;
    let doppler = if doppler.raw().is_none() || matches!(doppler.raw(), Some(Value::Null)) {
        "source".to_string()
    } else {
        doppler.field("kind")?.choice(&["source", "disabled"])?
    };
    Ok(PresentationSelection {
        doppler,
        environment: read_environment(&reader.field("environment")?)?,
        assets: read_content_id(&reader.field("assets")?)?,
        hud: read_provider(&reader.field("hud")?)?,
        effects: read_provider(&reader.field("effects")?)?,
        audio: read_provider(&reader.field("audio")?)?,
    })
}

/// Resolved execution module.
#[derive(Clone, Debug, PartialEq)]
pub enum ResolvedExecutionModule {
    TypeScript { owner: ProviderReference, implementation: String, role: String, api: String },
    Artifact { owner: ProviderReference, artifact: ResolvedResourceReference, role: String, api: String },
    Native { owner: ProviderReference, artifact: ResolvedResourceReference, profile: String, role: String, api: String },
}

fn api_kind(reader: &SaveReader<'_>) -> Result<String, SaveFormatError> {
    reader.field("api")?.field("kind")?.string()
}

/// `readExecution`.
pub fn read_execution(reader: &SaveReader<'_>) -> Result<ResolvedExecutionModule, SaveFormatError> {
    let owner = read_provider(&reader.field("owner")?)?;
    let api = api_kind(reader)?;
    let role = reader.field("role")?.choice(&["server-game", "client-game", "ui"])?;
    let kind = reader.field("kind")?.choice(&["typescript", "quakec", "qvm", "native"])?;
    if kind == "typescript" {
        let implementation = namespaced(&reader.field("implementation")?)?;
        let game_roles = ["q1-netquake", "q1-quakeworld", "q2-classic-game", "q2-rerelease-game", "q3-qagame"];
        if game_roles.contains(&api.as_str()) && role != "server-game" {
            return reader.fail("game API requires server-game role");
        }
        if api == "q2-rerelease-cgame" || api == "q3-cgame" {
            if role != "client-game" {
                return reader.fail("cgame API requires client-game role");
            }
        }
        if api == "q3-ui" && role != "ui" {
            return reader.fail("UI API requires ui role");
        }
        return Ok(ResolvedExecutionModule::TypeScript {
            owner,
            implementation,
            role,
            api,
        });
    }
    let artifact = read_resource(&reader.field("artifact")?)?;
    if kind == "quakec" {
        if role != "server-game" || (api != "q1-netquake" && api != "q1-quakeworld") {
            return reader.fail("QuakeC requires a Q1 server-game API");
        }
        return Ok(ResolvedExecutionModule::Artifact {
            owner,
            artifact,
            role,
            api,
        });
    }
    if kind == "qvm" {
        match api.as_str() {
            "q3-qagame" => {
                if role != "server-game" {
                    return reader.fail("qagame requires server-game role");
                }
            }
            "q3-cgame" => {
                if role != "client-game" {
                    return reader.fail("cgame requires client-game role");
                }
            }
            "q3-ui" => {
                if role != "ui" {
                    return reader.fail("UI requires ui role");
                }
            }
            _ => return reader.fail("QVM requires a Q3 API"),
        }
        return Ok(ResolvedExecutionModule::Artifact {
            owner,
            artifact,
            role,
            api,
        });
    }
    let profile = reader.field("profile")?.string()?;
    let _ = (read_api, read_native_abi, read_native_call_abi);
    Ok(ResolvedExecutionModule::Native {
        owner,
        artifact,
        profile,
        role,
        api,
    })
}

/// Grapple selection.
#[derive(Clone, Debug, PartialEq)]
pub enum GrappleSelection {
    Disabled,
    Enabled {
        source: ProviderReference,
        binding: String,
        mechanic: String,
        edition: String,
        profile: Option<crate::qvm_grapple::QvmGrappleDefinition>,
    },
}

/// `readGrapple`.
pub fn read_grapple(reader: &SaveReader<'_>) -> Result<GrappleSelection, SaveFormatError> {
    if reader.field("kind")?.choice(&["disabled", "enabled"])? == "disabled" {
        return Ok(GrappleSelection::Disabled);
    }
    let source = read_provider(&reader.field("source")?)?;
    let binding = reader.field("binding")?.choice(&["slot", "offhand"])?;
    let mechanic = reader.field("mechanic")?.choice(&["q1-threewave", "q2-ctf", "q2-lmctf", "q3-qvm"])?;
    match mechanic.as_str() {
        "q3-qvm" => Ok(GrappleSelection::Enabled {
            source,
            binding,
            mechanic,
            edition: reader.field("edition")?.literal_string("classic")?,
            profile: Some(crate::qvm_grapple::read_qvm_grapple_definition(&reader.field("profile")?)?),
        }),
        "q2-lmctf" => Ok(GrappleSelection::Enabled {
            source,
            binding,
            mechanic,
            edition: reader.field("edition")?.literal_string("classic")?,
            profile: None,
        }),
        _ => Ok(GrappleSelection::Enabled {
            source,
            binding,
            mechanic,
            edition: reader.field("edition")?.choice(&["classic", "rerelease"])?,
            profile: None,
        }),
    }
}

/// Hand grenade selection.
#[derive(Clone, Debug, PartialEq)]
pub enum HandGrenadeSelection {
    Disabled,
    Enabled {
        source: ProviderReference,
        edition: String,
        initial_ammo: i64,
        capacity: i64,
    },
}

/// `readHandGrenades`.
pub fn read_hand_grenades(reader: &SaveReader<'_>) -> Result<HandGrenadeSelection, SaveFormatError> {
    if reader.field("kind")?.choice(&["disabled", "enabled"])? == "disabled" {
        return Ok(HandGrenadeSelection::Disabled);
    }
    let initial_ammo = reader.field("initialAmmo")?.integer(0)?;
    let capacity = reader.field("capacity")?.integer(0)?;
    if initial_ammo > capacity {
        return reader.fail("hand grenade allowance exceeds capacity");
    }
    Ok(HandGrenadeSelection::Enabled {
        source: read_provider(&reader.field("source")?)?,
        edition: reader.field("edition")?.choice(&["classic", "rerelease"])?,
        initial_ammo,
        capacity,
    })
}

/// Equipment selection.
#[derive(Clone, Debug, PartialEq)]
pub struct EquipmentSelection {
    pub grapple: GrappleSelection,
    pub hand_grenades: HandGrenadeSelection,
}

/// `readEquipment`.
pub fn read_equipment(reader: &SaveReader<'_>) -> Result<EquipmentSelection, SaveFormatError> {
    Ok(EquipmentSelection {
        grapple: read_grapple(&reader.field("grapple")?)?,
        hand_grenades: read_hand_grenades(&reader.field("handGrenades")?)?,
    })
}

/// `recipeComponents` in `src/app/bootstrap/native-settings.ts`: the
/// components a recipe takes from products.
pub fn recipe_components(recipe: &ExecutableRecipe) -> [String; 5] {
    [
        recipe.map_entities.content.clone(),
        recipe.engine_behavior.content.clone(),
        recipe.match_provider.content.clone(),
        recipe.combat.content.clone(),
        recipe.movement.content.clone(),
    ]
}

/// Executable recipe (weapon behaviors deferred with the
/// native weapon declaration).
#[derive(Clone, Debug, PartialEq)]
pub struct ExecutableRecipe {
    pub schema_version: i64,
    pub id: String,
    pub preset: String,
    pub map_geometry_content: String,
    pub map_geometry: ResolvedResourceReference,
    pub map_entities: ProviderReference,
    pub campaign: CampaignSelection,
    pub movement: ProviderReference,
    pub character: CharacterSelection,
    pub weapons: Vec<ProviderReference>,
    pub equipment: EquipmentSelection,
    pub enemies: EnemySelection,
    pub presentation: PresentationSelection,
    pub engine_behavior: ProviderReference,
    pub combat: ProviderReference,
    pub inventory: ProviderReference,
    pub match_provider: ProviderReference,
    pub transition: ProviderReference,
    pub execution: Vec<ResolvedExecutionModule>,
    pub mounts: ResolvedMountPlan,
    pub resources: Vec<ResolvedResourceReference>,
    pub timing: Vec<(String, String, String)>,
    pub ordering: String,
}

/// `readRecipe` without weapon behaviors (deferred with the
/// native weapon declaration).
pub fn read_recipe(reader: &SaveReader<'_>) -> Result<ExecutableRecipe, SaveFormatError> {
    let map = reader.field("map")?;
    let timing = reader.field("timing")?.list(|entry| {
        Ok((
            namespaced(&entry.field("provider")?)?,
            format!("{:?}", read_clock(&entry.field("clock")?)?),
            format!("{:?}", read_numeric(&entry.field("numeric")?)?),
        ))
    })?;
    let ordering = read_ordering(&reader.field("ordering")?)?;
    Ok(ExecutableRecipe {
        schema_version: reader.field("schemaVersion")?.literal_i64(3)?,
        id: read_recipe_id(&reader.field("id")?)?,
        preset: read_recipe_id(&reader.field("preset")?)?,
        map_geometry_content: read_content_id(&map.field("geometryContent")?)?,
        map_geometry: read_resource(&map.field("geometry")?)?,
        map_entities: read_provider(&map.field("entities")?)?,
        campaign: read_campaign(&reader.field("campaign")?)?,
        movement: read_provider(&reader.field("movement")?)?,
        character: read_character(&reader.field("character")?)?,
        weapons: reader.field("weapons")?.list(|entry| read_provider(&entry))?,
        equipment: read_equipment(&reader.field("equipment")?)?,
        enemies: read_enemies(&reader.field("enemies")?)?,
        presentation: read_presentation(&reader.field("presentation")?)?,
        engine_behavior: read_provider(&reader.field("engineBehavior")?)?,
        combat: read_provider(&reader.field("combat")?)?,
        inventory: read_provider(&reader.field("inventory")?)?,
        match_provider: read_provider(&reader.field("match")?)?,
        transition: read_provider(&reader.field("transition")?)?,
        execution: reader.field("execution")?.list(|entry| read_execution(&entry))?,
        mounts: read_mount_plan(&reader.field("mounts")?)?,
        resources: reader.field("resources")?.list(|entry| read_resource(&entry))?,
        timing,
        ordering: format!("{ordering:?}"),
    })
}
