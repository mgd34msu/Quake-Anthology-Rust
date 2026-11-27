// SPDX-License-Identifier: GPL-2.0-or-later
//! Executable recipe declarations.
//! Port of `src/persistence/recipe.ts` (`readContentId`,
//! `readProvider`, `readResource`, `readCharacter`,
//! `readEquipment` and the mount/campaign/environment/
//! presentation/execution decoders), plus the `contracts`
//! `ExecutableRecipe` projection pair (`read_executable_recipe` /
//! `write_executable_recipe`) the unified offer legs consume.

use serde_json::{json, Value};

use quake_contracts::content as contracts;
use quake_contracts::content::{
    create_mount_id, create_mount_plan_id, create_recipe_id, create_resource_id, is_content_id,
};
use quake_contracts::mods::ModuleIdentity as ContractsModuleIdentity;
use quake_contracts::numeric::{ArithmeticProfile, FloatToIntProfile, NumericProfile};
use quake_contracts::time::{ClockProfile, FrameOrdering};
use quake_contracts::weapon_behaviors::{
    QvmWeaponBehaviorLayout, WeaponBehaviorCallback, WeaponBehaviorDefinition,
};

use crate::execution::{
    read_api, read_module, read_native_abi, read_native_call_abi, GameApiIdentity, ModuleIdentity,
};
use crate::native_weapon::read_saved_native_weapon_declaration;
use crate::native_weapon_declaration::capture_native_weapon_declaration;
use crate::save_profiles::{read_clock, read_digest, read_numeric, read_ordering};
use crate::save_value::{namespaced, SaveFormatError, SaveReader};

fn identity_parts(
    reader: &SaveReader<'_>,
    prefix: &str,
) -> Result<(String, String), SaveFormatError> {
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
    Loose {
        identity: quake_contracts::content::MountIdentity,
        root_path: String,
    },
    Archive {
        identity: quake_contracts::content::MountIdentity,
        format: String,
        archive_path: String,
        archive_digest: String,
    },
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
            format: reader
                .field("format")?
                .choice(&["pak", "pk3", "kpf", "zip"])?,
            archive_path: reader.field("archivePath")?.string()?,
            archive_digest: read_digest(reader.field("archiveDigest")?.raw().ok_or_else(
                || SaveFormatError {
                    path: "archiveDigest".to_string(),
                    message: "expected a SHA-256 content digest".to_string(),
                },
            )?)?,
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
    Archive {
        member_path: String,
        mount: ContentMount,
        member_index: i64,
    },
    Loose {
        member_path: String,
        mount: ContentMount,
    },
}

fn read_provenance(
    reader: &SaveReader<'_>,
) -> Result<quake_contracts::content::ResourceProvenance, SaveFormatError> {
    let member_path = reader.field("memberPath")?.string()?;
    if reader.field("kind")?.choice(&["archive", "loose"])? == "archive" {
        let mount = read_archive(&reader.field("mount")?)?;
        let ContentMount::Archive {
            identity,
            archive_path,
            archive_digest,
            ..
        } = mount
        else {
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
        let ContentMount::Loose {
            identity,
            root_path,
        } = mount
        else {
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
    DefaultOrder {
        plan: String,
        rank: i64,
    },
    PrefixOrder {
        plan: String,
        rank: i64,
        prefix: String,
    },
    Link {
        plan: String,
        source_prefix: String,
        target_path: String,
    },
}

fn read_resolution(
    reader: &SaveReader<'_>,
) -> Result<quake_contracts::content::ResourceResolution, SaveFormatError> {
    let plan = read_mount_plan_id(&reader.field("plan")?)?;
    let kind = reader
        .field("kind")?
        .choice(&["default-order", "prefix-order", "link"])?;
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
pub fn read_resource(
    reader: &SaveReader<'_>,
) -> Result<ResolvedResourceReference, SaveFormatError> {
    let requested_path = reader.field("requestedPath")?.string()?;
    let provenance = read_provenance(&reader.field("provenance")?)?;
    let digest = read_digest(
        reader
            .field("digest")?
            .raw()
            .ok_or_else(|| SaveFormatError {
                path: "digest".to_string(),
                message: "expected a SHA-256 content digest".to_string(),
            })?,
    )?;
    let byte_length = reader.field("byteLength")?.integer(0)?;
    let resolution = read_resolution(&reader.field("resolution")?)?;
    let contracts_provenance = provenance.clone();
    let contracts_resolution = resolution.clone();
    let id = create_resource_id(
        &requested_path,
        &contracts_provenance,
        &digest,
        byte_length,
        &contracts_resolution,
    );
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
        prefix_orders: reader.field("prefixOrders")?.list(|order| {
            Ok((
                order.field("prefix")?.string()?,
                order.field("mounts")?.list(|entry| read_mount_id(&entry))?,
            ))
        })?,
    })
}

/// Campaign selection.
#[derive(Clone, Debug, PartialEq)]
pub enum CampaignSelection {
    None,
    Campaign {
        mission: ProviderReference,
        gamecode: ProviderReference,
    },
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

/// Monster selection target.
#[derive(Clone, Debug, PartialEq)]
pub enum MonsterSelectionTarget {
    Native {
        kind: String,
    },
    Source {
        source: ProviderReference,
        classname: String,
    },
}

/// Enemy selection.
#[derive(Clone, Debug, PartialEq)]
pub enum EnemySelection {
    MapDefined,
    Players {
        character: ProviderReference,
    },
    Replace {
        default: MonsterSelectionTarget,
        by_classname: Vec<(String, MonsterSelectionTarget)>,
    },
}

fn read_monster_target(reader: &SaveReader<'_>) -> Result<MonsterSelectionTarget, SaveFormatError> {
    if reader
        .field("kind")
        .is_ok_and(|kind| kind.raw().is_some_and(|raw| raw.is_string()))
    {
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
    let kind = reader
        .field("kind")?
        .choice(&["map-defined", "replace", "players"])?;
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
    let kind = reader
        .field("kind")?
        .choice(&["audio-content", "disabled", "selected"])?;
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
pub fn read_presentation(
    reader: &SaveReader<'_>,
) -> Result<PresentationSelection, SaveFormatError> {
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
    TypeScript {
        owner: ProviderReference,
        implementation: String,
        role: String,
        api: String,
    },
    Artifact {
        owner: ProviderReference,
        artifact: ResolvedResourceReference,
        role: String,
        api: String,
    },
    Native {
        owner: ProviderReference,
        artifact: ResolvedResourceReference,
        profile: String,
        role: String,
        api: String,
    },
}

fn api_kind_str(api: &GameApiIdentity) -> &'static str {
    match api {
        GameApiIdentity::Q1Netquake { .. } => "q1-netquake",
        GameApiIdentity::Q1Quakeworld { .. } => "q1-quakeworld",
        GameApiIdentity::Q2ClassicGame { .. } => "q2-classic-game",
        GameApiIdentity::Q2RereleaseGame { .. } => "q2-rerelease-game",
        GameApiIdentity::Q2RereleaseCgame { .. } => "q2-rerelease-cgame",
        GameApiIdentity::Q3Qagame { .. } => "q3-qagame",
        GameApiIdentity::Q3Cgame { .. } => "q3-cgame",
        GameApiIdentity::Q3Ui { .. } => "q3-ui",
    }
}

/// API/role validation shared by the typescript and native arms of
/// `readExecution` in `src/persistence/recipe.ts` (the native arm
/// refuses QuakeC APIs with a different message).
fn check_api_role(
    reader: &SaveReader<'_>,
    native: bool,
    api_kind: &str,
    role: &str,
) -> Result<(), SaveFormatError> {
    let server_game = matches!(
        api_kind,
        "q2-classic-game" | "q2-rerelease-game" | "q3-qagame"
    );
    let quake_c = matches!(api_kind, "q1-netquake" | "q1-quakeworld");
    if quake_c && native {
        return reader.fail("native game module cannot use a QuakeC API");
    }
    if (server_game || (quake_c && !native)) && role != "server-game" {
        return reader.fail("game API requires server-game role");
    }
    if (api_kind == "q2-rerelease-cgame" || api_kind == "q3-cgame") && role != "client-game" {
        return reader.fail("cgame API requires client-game role");
    }
    if api_kind == "q3-ui" && role != "ui" {
        return reader.fail("UI API requires ui role");
    }
    Ok(())
}

/// `readExecution`.
pub fn read_execution(reader: &SaveReader<'_>) -> Result<ResolvedExecutionModule, SaveFormatError> {
    let owner = read_provider(&reader.field("owner")?)?;
    let api = read_api(&reader.field("api")?)?;
    let api_kind = api_kind_str(&api);
    let role = reader
        .field("role")?
        .choice(&["server-game", "client-game", "ui"])?;
    let kind = reader
        .field("kind")?
        .choice(&["typescript", "quakec", "qvm", "native"])?;
    if kind == "typescript" {
        let implementation = namespaced(&reader.field("implementation")?)?;
        check_api_role(reader, false, api_kind, &role)?;
        return Ok(ResolvedExecutionModule::TypeScript {
            owner,
            implementation,
            role,
            api: api_kind.to_string(),
        });
    }
    let artifact = read_resource(&reader.field("artifact")?)?;
    if kind == "quakec" {
        if role != "server-game" || (api_kind != "q1-netquake" && api_kind != "q1-quakeworld") {
            return reader.fail("QuakeC requires a Q1 server-game API");
        }
        return Ok(ResolvedExecutionModule::Artifact {
            owner,
            artifact,
            role,
            api: api_kind.to_string(),
        });
    }
    if kind == "qvm" {
        match api_kind {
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
            api: api_kind.to_string(),
        });
    }
    let profile = read_native_abi(&reader.field("profile")?)?;
    check_api_role(reader, true, api_kind, &role)?;
    Ok(ResolvedExecutionModule::Native {
        owner,
        artifact,
        profile: profile.kind,
        role,
        api: api_kind.to_string(),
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
    let mechanic =
        reader
            .field("mechanic")?
            .choice(&["q1-threewave", "q2-ctf", "q2-lmctf", "q3-qvm"])?;
    match mechanic.as_str() {
        "q3-qvm" => Ok(GrappleSelection::Enabled {
            source,
            binding,
            mechanic,
            edition: reader.field("edition")?.literal_string("classic")?,
            profile: Some(crate::qvm_grapple::read_qvm_grapple_definition(
                &reader.field("profile")?,
            )?),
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
pub fn read_hand_grenades(
    reader: &SaveReader<'_>,
) -> Result<HandGrenadeSelection, SaveFormatError> {
    if reader.field("kind")?.choice(&["disabled", "enabled"])? == "disabled" {
        return Ok(HandGrenadeSelection::Disabled);
    }
    reader.field("binding")?.literal_string("offhand")?;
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
        weapons: reader
            .field("weapons")?
            .list(|entry| read_provider(&entry))?,
        equipment: read_equipment(&reader.field("equipment")?)?,
        enemies: read_enemies(&reader.field("enemies")?)?,
        presentation: read_presentation(&reader.field("presentation")?)?,
        engine_behavior: read_provider(&reader.field("engineBehavior")?)?,
        combat: read_provider(&reader.field("combat")?)?,
        inventory: read_provider(&reader.field("inventory")?)?,
        match_provider: read_provider(&reader.field("match")?)?,
        transition: read_provider(&reader.field("transition")?)?,
        execution: reader
            .field("execution")?
            .list(|entry| read_execution(&entry))?,
        mounts: read_mount_plan(&reader.field("mounts")?)?,
        resources: reader
            .field("resources")?
            .list(|entry| read_resource(&entry))?,
        timing,
        ordering: format!("{ordering:?}"),
    })
}

// ---------------------------------------------------------------------------
// `contracts` `ExecutableRecipe` codec (the typed recipe wire the unified
// offer legs decode into the subscription-side `SessionComposition`).
//
// The `contracts` recipe is the subset shape of `ExecutableRecipe` in
// `src/contracts/content.ts`: `map.geometry` and weapon-behavior
// artifacts are stripped (`{id, requestedPath, digest, byteLength}`),
// execution artifacts are requested paths, execution APIs and the QVM
// grapple profile are not carried, and the definition title is dropped.
// `read_executable_recipe` accepts the full TS wire (including the
// fields this subset drops, validating them) plus the reduced wire
// `write_executable_recipe` emits (no `api`, string artifacts/profiles).
// `write_executable_recipe` emits TS wire names for every field the
// subset carries; the dropped fields are omitted, never invented, so
// `read_executable_recipe` must tolerate them absent. The TS `mods`
// leg has no counterpart in the subset and is ignored.
// ---------------------------------------------------------------------------

fn contracts_provider(reference: ProviderReference) -> contracts::ProviderReference {
    contracts::ProviderReference {
        provider: reference.provider,
        content: reference.content,
    }
}

fn contracts_module(module: ModuleIdentity) -> ContractsModuleIdentity {
    ContractsModuleIdentity {
        id: module.id,
        artifact_path: module.artifact_path,
        digest: module.digest,
        revision: module.revision,
    }
}

fn read_contracts_provider(
    reader: &SaveReader<'_>,
) -> Result<contracts::ProviderReference, SaveFormatError> {
    read_provider(reader).map(contracts_provider)
}

fn read_contracts_resource(
    reader: &SaveReader<'_>,
) -> Result<contracts::ResolvedResourceReference, SaveFormatError> {
    let resource = read_resource(reader)?;
    Ok(contracts::ResolvedResourceReference {
        id: resource.id,
        requested_path: resource.requested_path,
        provenance: resource.provenance,
        digest: resource.digest,
        byte_length: resource.byte_length,
        resolution: resource.resolution,
    })
}

/// Full-or-stripped resource read for the subset's stripped geometry
/// and weapon-artifact legs: a `provenance` field selects the full
/// resource read, otherwise the stripped `{id, requestedPath, digest,
/// byteLength}` form is read.
fn read_stripped_resource(
    reader: &SaveReader<'_>,
) -> Result<contracts::ResolvedResourceReferenceStripped, SaveFormatError> {
    if reader.field("provenance")?.raw().is_some() {
        let resource = read_resource(reader)?;
        return Ok(contracts::ResolvedResourceReferenceStripped {
            id: resource.id,
            requested_path: resource.requested_path,
            digest: resource.digest,
            byte_length: resource.byte_length,
        });
    }
    let digest_reader = reader.field("digest")?;
    let digest = digest_reader.raw().ok_or_else(|| SaveFormatError {
        path: "digest".to_string(),
        message: "expected a SHA-256 content digest".to_string(),
    })?;
    Ok(contracts::ResolvedResourceReferenceStripped {
        id: reader.field("id")?.string()?,
        requested_path: reader.field("requestedPath")?.string()?,
        digest: read_digest(digest)?,
        byte_length: reader.field("byteLength")?.integer(0)?,
    })
}

fn contracts_mount(mount: ContentMount) -> contracts::ContentMount {
    match mount {
        ContentMount::Loose {
            identity,
            root_path,
        } => contracts::ContentMount::Loose(contracts::LooseMount {
            identity,
            root_path,
        }),
        ContentMount::Archive {
            identity,
            format,
            archive_path,
            archive_digest,
        } => contracts::ContentMount::Archive(contracts::ArchiveMount {
            format: match format.as_str() {
                "pak" => contracts::ArchiveFormat::Pak,
                "pk3" => contracts::ArchiveFormat::Pk3,
                "kpf" => contracts::ArchiveFormat::Kpf,
                _ => contracts::ArchiveFormat::Zip,
            },
            identity,
            archive_path,
            archive_digest,
        }),
    }
}

fn read_contracts_mount_plan(
    reader: &SaveReader<'_>,
) -> Result<contracts::ResolvedMountPlan, SaveFormatError> {
    let plan = read_mount_plan(reader)?;
    Ok(contracts::ResolvedMountPlan {
        id: plan.id,
        mounts: plan.mounts.into_iter().map(contracts_mount).collect(),
        default_order: plan.default_order,
        prefix_orders: plan
            .prefix_orders
            .into_iter()
            .map(|(prefix, mounts)| contracts::PrefixMountOrder { prefix, mounts })
            .collect(),
    })
}

fn read_contracts_campaign(
    reader: &SaveReader<'_>,
) -> Result<contracts::CampaignSelection, SaveFormatError> {
    match read_campaign(reader)? {
        CampaignSelection::None => Ok(contracts::CampaignSelection::None),
        CampaignSelection::Campaign { mission, gamecode } => {
            Ok(contracts::CampaignSelection::Campaign {
                mission: contracts_provider(mission),
                gamecode: contracts_provider(gamecode),
            })
        }
    }
}

fn read_contracts_character(
    reader: &SaveReader<'_>,
) -> Result<contracts::CharacterSelection, SaveFormatError> {
    let character = read_character(reader)?;
    Ok(contracts::CharacterSelection {
        definition: contracts_provider(character.definition),
        appearance: contracts_provider(character.appearance),
    })
}

fn read_contracts_environment(
    reader: &SaveReader<'_>,
) -> Result<contracts::EnvironmentSelection, SaveFormatError> {
    match read_environment(reader)? {
        EnvironmentSelection::AudioContent => Ok(contracts::EnvironmentSelection::AudioContent),
        EnvironmentSelection::Disabled => Ok(contracts::EnvironmentSelection::Disabled),
        EnvironmentSelection::Selected { content, path } => {
            Ok(contracts::EnvironmentSelection::Selected {
                resource: contracts::ResourceRequest { content, path },
            })
        }
    }
}

fn read_contracts_presentation(
    reader: &SaveReader<'_>,
) -> Result<contracts::PresentationSelection, SaveFormatError> {
    let presentation = read_presentation(reader)?;
    Ok(contracts::PresentationSelection {
        doppler: if presentation.doppler == "source" {
            contracts::DopplerSelection::Source
        } else {
            contracts::DopplerSelection::Disabled
        },
        environment: read_contracts_environment(&reader.field("environment")?)?,
        assets: presentation.assets,
        hud: contracts_provider(presentation.hud),
        effects: contracts_provider(presentation.effects),
        audio: contracts_provider(presentation.audio),
    })
}

fn read_contracts_grapple(
    reader: &SaveReader<'_>,
) -> Result<contracts::GrappleSelection, SaveFormatError> {
    match read_grapple(reader)? {
        GrappleSelection::Disabled => Ok(contracts::GrappleSelection::Disabled),
        GrappleSelection::Enabled {
            source,
            binding,
            mechanic,
            edition,
            ..
        } => Ok(contracts::GrappleSelection::Enabled {
            source: contracts_provider(source),
            binding,
            mechanic,
            edition,
        }),
    }
}

fn read_contracts_grenades(
    reader: &SaveReader<'_>,
) -> Result<contracts::HandGrenadeSelection, SaveFormatError> {
    match read_hand_grenades(reader)? {
        HandGrenadeSelection::Disabled => Ok(contracts::HandGrenadeSelection::Disabled),
        HandGrenadeSelection::Enabled {
            source,
            edition,
            initial_ammo,
            capacity,
        } => Ok(contracts::HandGrenadeSelection::Enabled {
            source: contracts_provider(source),
            edition,
            binding: "offhand".to_string(),
            initial_ammo: initial_ammo as i32,
            capacity: capacity as i32,
        }),
    }
}

fn read_contracts_equipment(
    reader: &SaveReader<'_>,
) -> Result<contracts::EquipmentSelection, SaveFormatError> {
    Ok(contracts::EquipmentSelection {
        grapple: read_contracts_grapple(&reader.field("grapple")?)?,
        hand_grenades: read_contracts_grenades(&reader.field("handGrenades")?)?,
    })
}

fn contracts_target(target: MonsterSelectionTarget) -> contracts::MonsterSelectionTarget {
    match target {
        MonsterSelectionTarget::Native { .. } => contracts::MonsterSelectionTarget::MapDefined,
        MonsterSelectionTarget::Source { source, classname } => {
            contracts::MonsterSelectionTarget::Monster {
                reference: contracts::MonsterDefinitionReference {
                    source: contracts_provider(source),
                    classname,
                },
            }
        }
    }
}

fn read_contracts_enemies(
    reader: &SaveReader<'_>,
) -> Result<contracts::EnemySelection, SaveFormatError> {
    match read_enemies(reader)? {
        EnemySelection::MapDefined => Ok(contracts::EnemySelection::MapDefined),
        EnemySelection::Players { character } => Ok(contracts::EnemySelection::Players {
            character: contracts_provider(character),
        }),
        EnemySelection::Replace {
            default,
            by_classname,
        } => Ok(contracts::EnemySelection::Replace {
            default: contracts_target(default),
            by_classname: by_classname
                .into_iter()
                .map(|(name, target)| (name, contracts_target(target)))
                .collect(),
        }),
    }
}

/// Subset execution read for `contracts::ExecutionSelection`: the
/// `contracts` shape drops the API identity (kept only for validation
/// when present) and reduces the artifact to its requested path.
/// `api` is optional here so the reduced `write_executable_recipe`
/// wire round-trips; the artifact and a native `profile` accept both
/// the full resource/ABI objects of the TS wire and the reduced
/// path/profile strings.
fn read_contracts_execution(
    reader: &SaveReader<'_>,
) -> Result<contracts::ExecutionSelection, SaveFormatError> {
    let owner = read_contracts_provider(&reader.field("owner")?)?;
    let role = reader
        .field("role")?
        .choice(&["server-game", "client-game", "ui"])?;
    let kind = reader
        .field("kind")?
        .choice(&["typescript", "quakec", "qvm", "native"])?;
    let api_field = reader.field("api")?;
    let api_kind = if api_field.raw().is_some() {
        Some(api_kind_str(&read_api(&api_field)?))
    } else {
        None
    };
    if kind == "typescript" {
        let implementation = namespaced(&reader.field("implementation")?)?;
        if let Some(api_kind) = api_kind {
            check_api_role(reader, false, api_kind, &role)?;
        }
        return Ok(contracts::ExecutionSelection::Typescript {
            owner,
            implementation,
            role,
        });
    }
    let artifact_field = reader.field("artifact")?;
    let artifact = match artifact_field.raw() {
        Some(Value::String(path)) => path.clone(),
        _ => read_resource(&artifact_field)?.requested_path,
    };
    if let Some(api_kind) = api_kind {
        match kind.as_str() {
            "quakec" => {
                if role != "server-game"
                    || (api_kind != "q1-netquake" && api_kind != "q1-quakeworld")
                {
                    return reader.fail("QuakeC requires a Q1 server-game API");
                }
            }
            "qvm" => match api_kind {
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
            },
            _ => {}
        }
        if kind == "native" {
            check_api_role(reader, true, api_kind, &role)?;
        }
    }
    if kind == "native" {
        let profile_field = reader.field("profile")?;
        let profile = match profile_field.raw() {
            Some(Value::String(profile)) => profile.clone(),
            Some(_) => {
                let abi = read_native_abi(&profile_field)?;
                format!(
                    "{}:{}:{}:{}",
                    abi.kind, abi.image, abi.pointer_bytes, abi.call
                )
            }
            None => return profile_field.fail("expected a native profile"),
        };
        return Ok(contracts::ExecutionSelection::Native {
            owner,
            artifact,
            role,
            profile,
        });
    }
    if kind == "quakec" {
        return Ok(contracts::ExecutionSelection::Quakec {
            owner,
            role,
            artifact,
        });
    }
    Ok(contracts::ExecutionSelection::Qvm {
        owner,
        artifact,
        role,
    })
}

fn read_weapon_callback(
    reader: &SaveReader<'_>,
    module: &ContractsModuleIdentity,
) -> Result<WeaponBehaviorCallback, SaveFormatError> {
    let kind = reader
        .field("kind")?
        .choice(&["quakec", "qvm", "native-artifact"])?;
    let owner = contracts_module(read_module(&reader.field("module")?)?);
    if owner.id != module.id
        || owner.digest != module.digest
        || owner.revision != module.revision
        || owner.artifact_path != module.artifact_path
    {
        return reader.fail("weapon behavior callback differs from selected module");
    }
    match kind.as_str() {
        "quakec" => Ok(WeaponBehaviorCallback::Quakec {
            module: owner,
            function_index: reader.field("functionIndex")?.integer(1)?,
        }),
        "qvm" => Ok(WeaponBehaviorCallback::Qvm {
            module: owner,
            instruction_index: reader.field("instructionIndex")?.integer(0)?,
        }),
        _ => {
            let abi = read_native_call_abi(&reader.field("abi")?)?;
            let maximum: i128 = if abi.pointer_bytes == 4 {
                0xffff_ffff
            } else {
                0xffff_ffff_ffff_ffff
            };
            let image_offset = reader.field("imageOffset")?.bigint()?;
            if image_offset < 0 || image_offset > maximum {
                return reader
                    .fail("native behavior image offset is outside its ABI address width");
            }
            Ok(WeaponBehaviorCallback::NativeArtifact {
                module: owner,
                image_offset: image_offset as i64,
                abi_kind: abi.kind,
                abi_call: abi.call,
                abi_image: abi.image,
                abi_pointer_bytes: abi.pointer_bytes,
            })
        }
    }
}

fn qvm_layout_offset(
    fields: &SaveReader<'_>,
    occupied: &mut std::collections::HashSet<i64>,
    entity_stride: i64,
    name: &str,
) -> Result<i64, SaveFormatError> {
    let field = fields.field(name)?;
    let offset = field.integer(0)?;
    if offset % 4 != 0 || offset > entity_stride - 4 || occupied.contains(&offset) {
        return field.fail("overlapping or out-of-range QVM behavior field");
    }
    occupied.insert(offset);
    Ok(offset)
}

/// `readWeaponBehavior` in `src/persistence/recipe.ts` projected onto
/// `contracts::ResolvedWeaponBehaviorSelection` (the definition
/// title and the native-weapon component declaration wrapper carry no
/// extra subset state).
fn read_weapon_behavior(
    reader: &SaveReader<'_>,
) -> Result<contracts::ResolvedWeaponBehaviorSelection, SaveFormatError> {
    let definition_reader = reader.field("definition")?;
    let module = contracts_module(read_module(&definition_reader.field("module")?)?);
    let source = read_contracts_provider(&reader.field("source")?)?;
    let artifact = read_stripped_resource(&reader.field("artifact")?)?;
    if source.provider != module.id
        || artifact.digest != module.digest
        || artifact.requested_path != module.artifact_path
    {
        return reader.fail("weapon behavior source differs from selected artifact");
    }
    let fire = read_weapon_callback(&definition_reader.field("fire")?, &module)?;
    let activate = definition_reader
        .field("activate")?
        .nullable(|entry| read_weapon_callback(&entry, &module))?;
    let definition = WeaponBehaviorDefinition {
        id: namespaced(&definition_reader.field("id")?)?,
        role: definition_reader.field("role")?.choice(&[
            "rocket", "grenade", "nail", "bolt", "plasma", "energy", "grapple",
        ])?,
        aspect: definition_reader
            .field("aspect")?
            .literal_string("trajectory")?,
        module,
        activate,
        fire,
    };
    let saved_component = reader.field("component")?;
    let component_kind = if saved_component.raw().is_none() {
        None
    } else {
        Some(
            saved_component
                .field("kind")?
                .choice(&["qvm", "rerelease-native"])?,
        )
    };
    let mut component = None;
    if component_kind.as_deref() == Some("rerelease-native")
        || (component_kind.is_none()
            && matches!(
                definition.fire,
                WeaponBehaviorCallback::NativeArtifact { .. }
            ))
    {
        let declaration_reader = match component_kind.as_deref() {
            None => saved_component,
            _ => saved_component.field("declaration")?,
        };
        component = Some(
            contracts::ResolvedWeaponBehaviorComponent::RereleaseNative {
                declaration: read_saved_native_weapon_declaration(
                    &declaration_reader,
                    &definition,
                )?,
            },
        );
    } else if component_kind.as_deref() == Some("qvm") {
        let layout = saved_component.field("layout")?;
        let fields = layout.field("fields")?;
        let entity_stride = layout.field("entityStride")?.integer(4)?;
        let level_time = layout.field("levelTime")?.integer(4)?;
        if entity_stride % 4 != 0 || level_time % 4 != 0 {
            return layout.fail("unaligned QVM behavior layout");
        }
        let mut occupied = std::collections::HashSet::new();
        let layout_value = QvmWeaponBehaviorLayout {
            entity_stride,
            level_time,
            allocate: layout.field("allocate")?.integer(1)?,
            free: layout.field("free")?.integer(1)?,
            fields_inuse: qvm_layout_offset(&fields, &mut occupied, entity_stride, "inuse")?,
            fields_nextthink: qvm_layout_offset(
                &fields,
                &mut occupied,
                entity_stride,
                "nextthink",
            )?,
            fields_think: qvm_layout_offset(&fields, &mut occupied, entity_stride, "think")?,
            fields_health: qvm_layout_offset(&fields, &mut occupied, entity_stride, "health")?,
            fire_abi: layout
                .field("fireAbi")?
                .literal_string("entity-pointer-start-direction")?,
        };
        component = Some(contracts::ResolvedWeaponBehaviorComponent::Qvm {
            abi_profile: saved_component
                .field("abiProfile")?
                .choice(&["q3-modern", "q3-1.16n-base"])?,
            layout: layout_value,
        });
    }
    if matches!(definition.fire, WeaponBehaviorCallback::Qvm { .. })
        && (!matches!(
            component,
            Some(contracts::ResolvedWeaponBehaviorComponent::Qvm { .. })
        ) || matches!(&definition.activate, Some(callback) if !matches!(callback, WeaponBehaviorCallback::Qvm { .. })))
    {
        return reader.fail("QVM behavior requires its source layout and QVM callbacks");
    }
    if (matches!(
        definition.fire,
        WeaponBehaviorCallback::NativeArtifact { .. }
    ) && (!matches!(
        component,
        Some(contracts::ResolvedWeaponBehaviorComponent::RereleaseNative { .. })
    ) || matches!(&definition.activate, Some(callback) if !matches!(callback, WeaponBehaviorCallback::NativeArtifact { .. }))))
        || (matches!(definition.fire, WeaponBehaviorCallback::Quakec { .. })
            && (component.is_some()
                || matches!(&definition.activate, Some(callback) if !matches!(callback, WeaponBehaviorCallback::Quakec { .. }))))
    {
        return reader.fail("weapon behavior callbacks and component declaration do not match");
    }
    Ok(contracts::ResolvedWeaponBehaviorSelection {
        component,
        source,
        artifact,
        definition,
    })
}

/// `readRecipe` in `src/persistence/recipe.ts` projected onto the
/// `contracts` subset type: every TS wire field the subset carries is
/// read with the same validation `read_recipe` applies, timing and
/// ordering keep their typed `ClockProfile`/`NumericProfile`/
/// `FrameOrdering` forms, and `weaponBehaviors` (when present) is
/// decoded. The `mods` leg is ignored (no subset counterpart).
pub fn read_executable_recipe(
    reader: &SaveReader<'_>,
) -> Result<contracts::ExecutableRecipe, SaveFormatError> {
    let map = reader.field("map")?;
    let recipe_map = contracts::ResolvedMap {
        geometry_content: read_content_id(&map.field("geometryContent")?)?,
        geometry: read_stripped_resource(&map.field("geometry")?)?,
        entities: read_contracts_provider(&map.field("entities")?)?,
    };
    let behaviors_field = reader.field("weaponBehaviors")?;
    let weapon_behaviors = match behaviors_field.raw() {
        None => Vec::new(),
        Some(_) => behaviors_field.list(|entry| read_weapon_behavior(&entry))?,
    };
    Ok(contracts::ExecutableRecipe {
        schema_version: reader.field("schemaVersion")?.literal_i64(3)? as u32,
        id: read_recipe_id(&reader.field("id")?)?,
        preset: read_recipe_id(&reader.field("preset")?)?,
        movement: read_contracts_provider(&reader.field("movement")?)?,
        character: read_contracts_character(&reader.field("character")?)?,
        weapons: reader
            .field("weapons")?
            .list(|entry| read_contracts_provider(&entry))?,
        equipment: read_contracts_equipment(&reader.field("equipment")?)?,
        enemies: read_contracts_enemies(&reader.field("enemies")?)?,
        presentation: read_contracts_presentation(&reader.field("presentation")?)?,
        engine_behavior: read_contracts_provider(&reader.field("engineBehavior")?)?,
        combat: read_contracts_provider(&reader.field("combat")?)?,
        inventory: read_contracts_provider(&reader.field("inventory")?)?,
        match_: read_contracts_provider(&reader.field("match")?)?,
        transition: read_contracts_provider(&reader.field("transition")?)?,
        execution: reader
            .field("execution")?
            .list(|entry| read_contracts_execution(&entry))?,
        mounts: read_contracts_mount_plan(&reader.field("mounts")?)?,
        resources: reader
            .field("resources")?
            .list(|entry| read_contracts_resource(&entry))?,
        timing: reader.field("timing")?.list(|entry| {
            Ok(contracts::ProviderTiming {
                provider: namespaced(&entry.field("provider")?)?,
                clock: read_clock(&entry.field("clock")?)?,
                numeric: read_numeric(&entry.field("numeric")?)?,
            })
        })?,
        ordering: read_ordering(&reader.field("ordering")?)?,
        weapon_behaviors,
        recipe_map,
        campaign: read_contracts_campaign(&reader.field("campaign")?)?,
    })
}

// ---------------------------------------------------------------------------
// Write side for the subset wire (TS names for every carried field).
// Fields the subset does not carry are omitted: execution `api`,
// the QVM grapple `profile`, the definition `title`, and full
// provenance on stripped geometry/artifacts. The arithmetic
// `rounding` the typed profiles drop is written as the canonical
// `"nearest-even"` default (the reader drops it again).
// ---------------------------------------------------------------------------

fn write_provider(reference: &contracts::ProviderReference) -> Value {
    json!({ "provider": reference.provider, "content": reference.content })
}

fn write_module(module: &ContractsModuleIdentity) -> Value {
    json!({
        "id": module.id,
        "artifactPath": module.artifact_path,
        "digest": module.digest,
        "revision": module.revision,
    })
}

fn write_mount(mount: &contracts::ContentMount) -> Value {
    match mount {
        contracts::ContentMount::Loose(loose) => json!({
            "identity": { "id": loose.identity.id, "content": loose.identity.content, "generation": loose.identity.generation },
            "kind": "loose",
            "rootPath": loose.root_path,
        }),
        contracts::ContentMount::Archive(archive) => json!({
            "identity": { "id": archive.identity.id, "content": archive.identity.content, "generation": archive.identity.generation },
            "kind": "archive",
            "format": match archive.format {
                contracts::ArchiveFormat::Pak => "pak",
                contracts::ArchiveFormat::Pk3 => "pk3",
                contracts::ArchiveFormat::Kpf => "kpf",
                contracts::ArchiveFormat::Zip => "zip",
            },
            "archivePath": archive.archive_path,
            "archiveDigest": archive.archive_digest,
        }),
    }
}

fn write_resolution(resolution: &contracts::ResourceResolution) -> Value {
    match resolution {
        contracts::ResourceResolution::DefaultOrder { plan, rank } => {
            json!({ "kind": "default-order", "plan": plan, "rank": rank })
        }
        contracts::ResourceResolution::PrefixOrder { plan, rank, prefix } => {
            json!({ "kind": "prefix-order", "plan": plan, "rank": rank, "prefix": prefix })
        }
        contracts::ResourceResolution::Link {
            plan,
            source_prefix,
            target_path,
        } => {
            json!({ "kind": "link", "plan": plan, "sourcePrefix": source_prefix, "targetPath": target_path })
        }
    }
}

fn write_provenance(provenance: &contracts::ResourceProvenance) -> Value {
    match provenance {
        // The subset drops the archive mount format; "pak" is the
        // canonical constant (re-reads as a plain archive mount).
        contracts::ResourceProvenance::Archive {
            mount,
            archive_path,
            archive_digest,
            member_index,
            member_path,
        } => json!({
            "kind": "archive",
            "memberPath": member_path,
            "mount": write_mount(&contracts::ContentMount::Archive(contracts::ArchiveMount {
                identity: mount.clone(),
                format: contracts::ArchiveFormat::Pak,
                archive_path: archive_path.clone(),
                archive_digest: archive_digest.clone(),
            })),
            "memberIndex": member_index,
        }),
        contracts::ResourceProvenance::Loose {
            mount,
            root_path,
            member_path,
        } => json!({
            "kind": "loose",
            "memberPath": member_path,
            "mount": write_mount(&contracts::ContentMount::Loose(contracts::LooseMount {
                identity: mount.clone(),
                root_path: root_path.clone(),
            })),
        }),
    }
}

fn write_resource(resource: &contracts::ResolvedResourceReference) -> Value {
    json!({
        "requestedPath": resource.requested_path,
        "provenance": write_provenance(&resource.provenance),
        "digest": resource.digest,
        "byteLength": resource.byte_length,
        "resolution": write_resolution(&resource.resolution),
        "id": resource.id,
    })
}

fn write_stripped_resource(resource: &contracts::ResolvedResourceReferenceStripped) -> Value {
    json!({
        "id": resource.id,
        "requestedPath": resource.requested_path,
        "digest": resource.digest,
        "byteLength": resource.byte_length,
    })
}

fn write_mount_plan(plan: &contracts::ResolvedMountPlan) -> Value {
    json!({
        "id": plan.id,
        "mounts": plan.mounts.iter().map(write_mount).collect::<Vec<Value>>(),
        "defaultOrder": plan.default_order,
        "prefixOrders": plan.prefix_orders.iter().map(|order| json!({
            "prefix": order.prefix,
            "mounts": order.mounts,
        })).collect::<Vec<Value>>(),
    })
}

fn write_campaign(campaign: &contracts::CampaignSelection) -> Value {
    match campaign {
        contracts::CampaignSelection::None => json!({ "kind": "none" }),
        contracts::CampaignSelection::Campaign { mission, gamecode } => json!({
            "kind": "campaign",
            "mission": write_provider(mission),
            "gamecode": write_provider(gamecode),
        }),
    }
}

fn write_character(character: &contracts::CharacterSelection) -> Value {
    json!({
        "definition": write_provider(&character.definition),
        "appearance": write_provider(&character.appearance),
    })
}

fn write_target(target: &contracts::MonsterSelectionTarget) -> Value {
    match target {
        contracts::MonsterSelectionTarget::MapDefined => json!({ "kind": "map-defined" }),
        contracts::MonsterSelectionTarget::Monster { reference } => json!({
            "source": write_provider(&reference.source),
            "classname": reference.classname,
        }),
    }
}

fn write_enemies(enemies: &contracts::EnemySelection) -> Value {
    match enemies {
        contracts::EnemySelection::MapDefined => json!({ "kind": "map-defined" }),
        contracts::EnemySelection::Players { character } => {
            json!({ "kind": "players", "character": write_provider(character) })
        }
        contracts::EnemySelection::Replace {
            default,
            by_classname,
        } => {
            let mut object = serde_json::Map::new();
            let mut names: Vec<&String> = by_classname.keys().collect();
            names.sort();
            for name in names {
                object.insert(name.clone(), write_target(&by_classname[name]));
            }
            json!({
                "kind": "replace",
                "default": write_target(default),
                "byClassname": Value::Object(object),
            })
        }
    }
}

fn write_environment(environment: &contracts::EnvironmentSelection) -> Value {
    match environment {
        contracts::EnvironmentSelection::AudioContent => json!({ "kind": "audio-content" }),
        contracts::EnvironmentSelection::Disabled => json!({ "kind": "disabled" }),
        contracts::EnvironmentSelection::Selected { resource } => json!({
            "kind": "selected",
            "resource": { "content": resource.content, "path": resource.path },
        }),
    }
}

fn write_presentation(presentation: &contracts::PresentationSelection) -> Value {
    json!({
        "doppler": { "kind": match presentation.doppler {
            contracts::DopplerSelection::Source => "source",
            contracts::DopplerSelection::Disabled => "disabled",
        } },
        "environment": write_environment(&presentation.environment),
        "assets": presentation.assets,
        "hud": write_provider(&presentation.hud),
        "effects": write_provider(&presentation.effects),
        "audio": write_provider(&presentation.audio),
    })
}

fn write_grapple(grapple: &contracts::GrappleSelection) -> Value {
    match grapple {
        contracts::GrappleSelection::Disabled => json!({ "kind": "disabled" }),
        contracts::GrappleSelection::Enabled {
            source,
            binding,
            mechanic,
            edition,
        } => json!({
            "kind": "enabled",
            "source": write_provider(source),
            "binding": binding,
            "mechanic": mechanic,
            "edition": edition,
        }),
    }
}

fn write_grenades(grenades: &contracts::HandGrenadeSelection) -> Value {
    match grenades {
        contracts::HandGrenadeSelection::Disabled => json!({ "kind": "disabled" }),
        contracts::HandGrenadeSelection::Enabled {
            source,
            edition,
            binding,
            initial_ammo,
            capacity,
        } => json!({
            "kind": "enabled",
            "source": write_provider(source),
            "edition": edition,
            "binding": binding,
            "initialAmmo": initial_ammo,
            "capacity": capacity,
        }),
    }
}

fn write_equipment(equipment: &contracts::EquipmentSelection) -> Value {
    json!({
        "grapple": write_grapple(&equipment.grapple),
        "handGrenades": write_grenades(&equipment.hand_grenades),
    })
}

fn write_execution(module: &contracts::ExecutionSelection) -> Value {
    match module {
        contracts::ExecutionSelection::Typescript {
            owner,
            implementation,
            role,
        } => json!({
            "kind": "typescript",
            "owner": write_provider(owner),
            "implementation": implementation,
            "role": role,
        }),
        contracts::ExecutionSelection::Quakec {
            owner,
            role,
            artifact,
        } => json!({
            "kind": "quakec",
            "owner": write_provider(owner),
            "role": role,
            "artifact": artifact,
        }),
        contracts::ExecutionSelection::Qvm {
            owner,
            artifact,
            role,
        } => json!({
            "kind": "qvm",
            "owner": write_provider(owner),
            "artifact": artifact,
            "role": role,
        }),
        contracts::ExecutionSelection::Native {
            owner,
            artifact,
            role,
            profile,
        } => json!({
            "kind": "native",
            "owner": write_provider(owner),
            "artifact": artifact,
            "role": role,
            "profile": profile,
        }),
    }
}

fn write_clock(clock: &ClockProfile) -> Value {
    match clock {
        ClockProfile::Q1Netquake {
            minimum_frame_seconds,
            maximum_frame_seconds,
            fixed_frame_seconds,
        } => json!({
            "kind": "q1-netquake",
            "minimumFrameSeconds": minimum_frame_seconds,
            "maximumFrameSeconds": maximum_frame_seconds,
            "fixedFrameSeconds": fixed_frame_seconds.map_or(Value::Null, Value::from),
        }),
        ClockProfile::Q1Quakeworld {
            maximum_command_milliseconds,
        } => json!({
            "kind": "q1-quakeworld",
            "maximumCommandMilliseconds": maximum_command_milliseconds,
        }),
        ClockProfile::Q2Classic { frame_milliseconds } => json!({
            "kind": "q2-classic",
            "frameMilliseconds": frame_milliseconds,
        }),
        ClockProfile::Q2Rerelease { frame_milliseconds } => json!({
            "kind": "q2-rerelease",
            "preparation": "before-frame",
            "frameMilliseconds": frame_milliseconds,
        }),
        ClockProfile::Q3 {
            server_frame_milliseconds,
            fixed_movement_milliseconds,
            maximum_command_milliseconds,
        } => json!({
            "kind": "q3",
            "serverFrameMilliseconds": server_frame_milliseconds,
            "fixedMovementMilliseconds": fixed_movement_milliseconds.map_or(Value::Null, Value::from),
            "maximumCommandMilliseconds": maximum_command_milliseconds,
        }),
    }
}

fn write_numeric(numeric: &NumericProfile) -> Value {
    let arithmetic = match &numeric.arithmetic {
        ArithmeticProfile::Binary32 => json!({ "kind": "binary32", "round": "each-operation" }),
        ArithmeticProfile::DonorBinary64 { source } => {
            json!({ "kind": "donor-binary64", "source": source })
        }
        ArithmeticProfile::X87 { precision_bits } => json!({
            "kind": "x87",
            "precisionBits": precision_bits,
            "rounding": "nearest-even",
        }),
        ArithmeticProfile::Sse {
            flush_to_zero,
            denormals_are_zero,
        } => json!({
            "kind": "sse",
            "flushToZero": flush_to_zero,
            "denormalsAreZero": denormals_are_zero,
            "rounding": "nearest-even",
        }),
    };
    json!({
        "id": numeric.id,
        "scalarStorage": "binary32",
        "integerOverflow": "wrap32",
        "arithmetic": arithmetic,
        "floatToInt": match numeric.float_to_int {
            FloatToIntProfile::QvmIndefinite => "qvm-indefinite",
            FloatToIntProfile::X86Indefinite => "x86-indefinite",
            FloatToIntProfile::CheckedCTruncation => "checked-c-truncation",
        },
    })
}

fn write_ordering(ordering: &FrameOrdering) -> Value {
    match ordering {
        FrameOrdering::Native { clock } => json!({
            "kind": "native",
            "traversal": "source-slot-order",
            "clock": write_clock(clock),
        }),
        FrameOrdering::Mixed { providers } => json!({
            "kind": "mixed",
            "entityOrder": "source-slot-order",
            "ties": "provider-entity-invocation",
            "providers": providers,
        }),
    }
}

fn write_weapon_callback(callback: &WeaponBehaviorCallback) -> Value {
    match callback {
        WeaponBehaviorCallback::Quakec {
            module,
            function_index,
        } => json!({
            "kind": "quakec",
            "module": write_module(module),
            "functionIndex": function_index,
        }),
        WeaponBehaviorCallback::Qvm {
            module,
            instruction_index,
        } => json!({
            "kind": "qvm",
            "module": write_module(module),
            "instructionIndex": instruction_index,
        }),
        WeaponBehaviorCallback::NativeArtifact {
            module,
            image_offset,
            abi_kind,
            abi_call,
            abi_image,
            abi_pointer_bytes,
        } => json!({
            "kind": "native-artifact",
            "module": write_module(module),
            "imageOffset": image_offset,
            "abi": {
                "kind": abi_kind,
                "image": abi_image,
                "pointerBytes": abi_pointer_bytes,
                "call": abi_call,
            },
        }),
    }
}

fn write_weapon_behavior(behavior: &contracts::ResolvedWeaponBehaviorSelection) -> Value {
    let definition = &behavior.definition;
    let definition_value = json!({
        "id": definition.id,
        "module": write_module(&definition.module),
        "role": definition.role,
        "aspect": definition.aspect,
        "fire": write_weapon_callback(&definition.fire),
        "activate": definition.activate.as_ref().map_or(Value::Null, write_weapon_callback),
    });
    let mut value = serde_json::Map::new();
    value.insert("source".to_string(), write_provider(&behavior.source));
    value.insert(
        "artifact".to_string(),
        write_stripped_resource(&behavior.artifact),
    );
    match &behavior.component {
        None => {}
        Some(contracts::ResolvedWeaponBehaviorComponent::Qvm {
            abi_profile,
            layout,
        }) => {
            value.insert(
                "component".to_string(),
                json!({
                    "kind": "qvm",
                    "abiProfile": abi_profile,
                    "layout": {
                        "entityStride": layout.entity_stride,
                        "levelTime": layout.level_time,
                        "allocate": layout.allocate,
                        "free": layout.free,
                        "fields": {
                            "inuse": layout.fields_inuse,
                            "nextthink": layout.fields_nextthink,
                            "think": layout.fields_think,
                            "health": layout.fields_health,
                        },
                        "fireAbi": layout.fire_abi,
                    },
                }),
            );
        }
        Some(contracts::ResolvedWeaponBehaviorComponent::RereleaseNative { declaration }) => {
            value.insert(
                "component".to_string(),
                json!({
                    "kind": "rerelease-native",
                    "declaration": capture_native_weapon_declaration(declaration),
                }),
            );
        }
    }
    value.insert("definition".to_string(), definition_value);
    Value::Object(value)
}

/// `writeRecipe` for the `contracts` subset: the TS recipe wire over
/// every field the subset carries (see the section note above for the
/// omitted, non-carried fields and the canonical arithmetic rounding).
pub fn write_executable_recipe(recipe: &contracts::ExecutableRecipe) -> Value {
    json!({
        "schemaVersion": recipe.schema_version,
        "id": recipe.id,
        "preset": recipe.preset,
        "map": {
            "geometryContent": recipe.recipe_map.geometry_content,
            "geometry": write_stripped_resource(&recipe.recipe_map.geometry),
            "entities": write_provider(&recipe.recipe_map.entities),
        },
        "campaign": write_campaign(&recipe.campaign),
        "movement": write_provider(&recipe.movement),
        "character": write_character(&recipe.character),
        "weapons": recipe.weapons.iter().map(write_provider).collect::<Vec<Value>>(),
        "equipment": write_equipment(&recipe.equipment),
        "enemies": write_enemies(&recipe.enemies),
        "presentation": write_presentation(&recipe.presentation),
        "engineBehavior": write_provider(&recipe.engine_behavior),
        "combat": write_provider(&recipe.combat),
        "inventory": write_provider(&recipe.inventory),
        "match": write_provider(&recipe.match_),
        "transition": write_provider(&recipe.transition),
        "execution": recipe.execution.iter().map(write_execution).collect::<Vec<Value>>(),
        "mounts": write_mount_plan(&recipe.mounts),
        "resources": recipe.resources.iter().map(write_resource).collect::<Vec<Value>>(),
        "timing": recipe.timing.iter().map(|timing| json!({
            "provider": timing.provider,
            "clock": write_clock(&timing.clock),
            "numeric": write_numeric(&timing.numeric),
        })).collect::<Vec<Value>>(),
        "ordering": write_ordering(&recipe.ordering),
        "weaponBehaviors": recipe
            .weapon_behaviors
            .iter()
            .map(write_weapon_behavior)
            .collect::<Vec<Value>>(),
    })
}
