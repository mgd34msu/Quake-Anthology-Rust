// SPDX-License-Identifier: GPL-2.0-or-later
//! Content identities and recipe selections.
//! Port of `src/contracts/content.ts`.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GameFamily {
    Q1,
    Q2,
    Q3,
}

impl GameFamily {
    pub fn as_str(&self) -> &'static str {
        match self {
            GameFamily::Q1 => "q1",
            GameFamily::Q2 => "q2",
            GameFamily::Q3 => "q3",
        }
    }
    pub fn from_str(s: &str) -> Option<GameFamily> {
        match s { "q1" => Some(GameFamily::Q1), "q2" => Some(GameFamily::Q2), "q3" => Some(GameFamily::Q3), _ => None }
    }
}

fn valid_identity_part(value: &str) -> bool {
    !value.is_empty()
        && value.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'+' | b'-'))
        && value.bytes().next().is_some_and(|b| b.is_ascii_alphanumeric())
}

fn identity_part(value: &str) -> &str {
    assert!(valid_identity_part(value), "Invalid content identity component: {}", value);
    value
}

pub fn create_content_id(family: GameFamily, edition: &str, package: &str, revision: &str) -> String {
    format!("{}:{}:{}:{}", family.as_str(), identity_part(edition), identity_part(package), identity_part(revision))
}

pub fn is_content_id(value: &str) -> bool {
    let parts: Vec<&str> = value.split(':').collect();
    parts.len() == 4 && matches!(parts[0], "q1" | "q2" | "q3") && parts[1..].iter().all(|p| valid_identity_part(p))
}

/// Parses a `ContentId` into its `ContentIdentity` components
/// (`createContentId` / `isContentId` inverse).
pub fn parse_content_id(value: &str) -> Option<ContentIdentity> {
    if !is_content_id(value) {
        return None;
    }
    let mut parts = value.split(':');
    let family = GameFamily::from_str(parts.next()?) ?;
    let edition = parts.next()?.to_string();
    let package = parts.next()?.to_string();
    let revision = parts.next()?.to_string();
    Some(ContentIdentity {
        family,
        edition,
        package,
        revision,
    })
}

pub fn create_recipe_id(namespace: &str, revision: &str) -> String { format!("recipe:{}:{}", identity_part(namespace), identity_part(revision)) }
pub fn create_resource_id_str(namespace: &str, name: &str) -> String { format!("resource:{namespace}") } // helper placeholder

pub fn create_mount_id(namespace: &str, name: &str) -> String { format!("mount:{}:{}", identity_part(namespace), identity_part(name)) }
pub fn create_mount_plan_id(namespace: &str, revision: &str) -> String { format!("mount-plan:{}:{}", identity_part(namespace), identity_part(revision)) }

/// `createMountIdentity` in `contracts/content.ts`.
pub fn create_mount_identity(id: &str, content: &str, generation: i64) -> MountIdentity {
    assert!(generation >= 0, "Mount generation must be a nonnegative safe integer");
    MountIdentity { id: id.to_string(), content: content.to_string(), generation }
}

pub fn create_content_digest(hex: &str) -> String {
    assert!(hex.len() == 64 && hex.bytes().all(|b| b.is_ascii_hexdigit()), "Expected a SHA-256 digest with 64 hexadecimal digits");
    format!("sha256:{}", hex.to_lowercase())
}

pub fn is_content_digest(value: &str) -> bool {
    value.len() == 71 && value.starts_with("sha256:") && value[7..].bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn resource_path(value: &str) -> &str {
    assert!(!value.is_empty() && !value.contains('\0') && !value.starts_with('/') && !value.contains('\\') && !value.split('/').any(|part| part == "" || part == "." || part == ".."), "Expected a relative resource path: {}", value);
    value
}

/// `encodeURIComponent` for identity segments.
pub fn percent_encode(value: &str) -> String {
    let mut out = String::new();
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'!' | b'~' | b'*' | b'\'' | b'(' | b')' => out.push(byte as char),
            _ => out.push_str(&format!("%{:02X}", byte)),
        }
    }
    out
}

/// A mount identity: content id, mount id, generation.
#[derive(Clone, Debug, PartialEq)]
pub struct MountIdentity { pub content: String, pub id: String, pub generation: i64 }

/// A resolved resource resolution.
#[derive(Clone, Debug, PartialEq)]
pub enum ResourceResolution {
    DefaultOrder { plan: String, rank: i64 },
    PrefixOrder { plan: String, rank: i64, prefix: String },
    Link { plan: String, source_prefix: String, target_path: String },
}

/// Resource provenance: an archive member or a loose file.
#[derive(Clone, Debug, PartialEq)]
pub enum ResourceProvenance {
    Archive { mount: MountIdentity, archive_path: String, archive_digest: String, member_index: i64, member_path: String },
    Loose { mount: MountIdentity, root_path: String, member_path: String },
}

fn member_path(provenance: &ResourceProvenance) -> &str {
    match provenance { ResourceProvenance::Archive { member_path, .. } => member_path, ResourceProvenance::Loose { member_path, .. } => member_path }
}
fn mount_identity(provenance: &ResourceProvenance) -> &MountIdentity {
    match provenance { ResourceProvenance::Archive { mount, .. } => mount, ResourceProvenance::Loose { mount, .. } => mount }
}

/// The resolution half of a resource identity.
pub fn resolution_key(resolution: &ResourceResolution) -> String {
    match resolution {
        ResourceResolution::DefaultOrder { plan, rank } => format!("{plan}:default:{rank}"),
        ResourceResolution::PrefixOrder { plan, rank, prefix } => format!("{plan}:prefix:{}:{rank}", percent_encode(prefix)),
        ResourceResolution::Link { plan, source_prefix, target_path } => format!("{plan}:link:{}:{}", percent_encode(source_prefix), percent_encode(target_path)),
    }
}

/// Identity includes the chosen archive/root, member, bytes and precedence decision.
pub fn create_resource_id(requested_path: &str, provenance: &ResourceProvenance, digest: &str, byte_length: i64, resolution: &ResourceResolution) -> String {
    resource_path(requested_path);
    resource_path(member_path(provenance));
    assert!(byte_length >= 0, "Resource byte length must be a nonnegative safe integer");
    match resolution {
        ResourceResolution::DefaultOrder { rank, .. } | ResourceResolution::PrefixOrder { rank, .. } => assert!(*rank >= 0, "Resource precedence rank must be a nonnegative safe integer"),
        ResourceResolution::Link { .. } => {}
    }
    if let ResourceProvenance::Archive { member_index, .. } = provenance { assert!(*member_index >= 0, "Archive member index must be a nonnegative safe integer"); }
    let identity = mount_identity(provenance);
    let source = match provenance {
        ResourceProvenance::Archive { archive_path, archive_digest, member_index, .. } => format!("{}:{}:{}", percent_encode(archive_path), archive_digest, member_index),
        ResourceProvenance::Loose { root_path, .. } => percent_encode(root_path),
    };
    format!("resource:{}:{}:{}:{}:{}:{}:{}", identity.content, identity.id, identity.generation, source, percent_encode(member_path(provenance)), digest, resolution_key(resolution))
}

// --- Completion: selection and recipe contracts ---

/// `ProviderReference` and `ResourceRequest` in `src/contracts/content.ts`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProviderReference { pub provider: String, pub content: String }

#[derive(Clone, Debug, PartialEq)]
pub struct ResourceRequest { pub content: String, pub path: String }

/// `LaunchSelection` in `src/contracts/content.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum LaunchSelection<T> { Preset, Selected { value: T } }

/// `MapSelection`, `CampaignSelection`, etc. in `src/contracts/content.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct MapSelection { pub geometry: ResourceRequest, pub entities: ProviderReference }

#[derive(Clone, Debug, PartialEq)]
pub enum CampaignSelection {
    None,
    Campaign { mission: ProviderReference, gamecode: ProviderReference },
}

#[derive(Clone, Debug, PartialEq)]
pub struct CharacterSelection { pub definition: ProviderReference, pub appearance: ProviderReference }

#[derive(Clone, Debug, PartialEq)]
pub struct MonsterDefinitionReference { pub source: ProviderReference, pub classname: String }

#[derive(Clone, Debug, PartialEq)]
pub enum MonsterSelectionTarget { MapDefined, Monster { reference: MonsterDefinitionReference } }

#[derive(Clone, Debug, PartialEq)]
pub enum EnemySelection {
    MapDefined,
    Replace { default: MonsterSelectionTarget, by_classname: std::collections::HashMap<String, MonsterSelectionTarget> },
    Players { character: ProviderReference },
}

/// `GrappleSelection` in `src/contracts/content.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum GrappleSelection {
    Disabled,
    Enabled { source: ProviderReference, binding: String, mechanic: String, edition: String },
}

/// `HandGrenadeSelection` in `src/contracts/content.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum HandGrenadeSelection {
    Disabled,
    Enabled { source: ProviderReference, edition: String, binding: String, initial_ammo: i32, capacity: i32 },
}

#[derive(Clone, Debug, PartialEq)]
pub struct EquipmentSelection { pub grapple: GrappleSelection, pub hand_grenades: HandGrenadeSelection }

#[derive(Clone, Debug, PartialEq)]
pub enum DopplerSelection { Source, Disabled }

#[derive(Clone, Debug, PartialEq)]
pub enum EnvironmentSelection { AudioContent, Disabled, Selected { resource: ResourceRequest } }

#[derive(Clone, Debug, PartialEq)]
pub struct PresentationSelection {
    pub doppler: DopplerSelection,
    pub environment: EnvironmentSelection,
    pub assets: String,
    pub hud: ProviderReference,
    pub effects: ProviderReference,
    pub audio: ProviderReference,
}

/// `ArchiveFormat` in `src/contracts/content.ts`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArchiveFormat { Pak, Pk3, Kpf, Zip }

/// `ArchiveMount` and `LooseMount` and `ContentMount` in `src/contracts/content.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct ArchiveMount { pub identity: MountIdentity, pub format: ArchiveFormat, pub archive_path: String, pub archive_digest: String }

#[derive(Clone, Debug, PartialEq)]
pub struct LooseMount { pub identity: MountIdentity, pub root_path: String }

#[derive(Clone, Debug, PartialEq)]
pub enum ContentMount { Archive(ArchiveMount), Loose(LooseMount) }

impl ContentMount {
    pub fn identity(&self) -> &MountIdentity {
        match self { ContentMount::Archive(m) => &m.identity, ContentMount::Loose(m) => &m.identity }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct PrefixMountOrder { pub prefix: String, pub mounts: Vec<String> }

#[derive(Clone, Debug, PartialEq)]
pub struct ResolvedMountPlan {
    pub id: String,
    pub mounts: Vec<ContentMount>,
    pub default_order: Vec<String>,
    pub prefix_orders: Vec<PrefixMountOrder>,
}

/// `ProviderTiming` in `src/contracts/content.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct ProviderTiming {
    pub provider: String,
    pub clock: crate::time::ClockProfile,
    pub numeric: crate::numeric::NumericProfile,
}

/// `ResolvedMap` in `src/contracts/content.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct ResolvedMap {
    pub geometry_content: String,
    pub geometry: ResolvedResourceReferenceStripped,
    pub entities: ProviderReference,
}

/// Minimal `ResolvedResourceReference` surface needed for recipe (provenance digest etc.).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResolvedResourceReferenceStripped {
    pub id: String,
    pub requested_path: String,
    pub digest: String,
    pub byte_length: i64,
}

/// `ResolvedResourceReference` in `contracts/content.ts`: the selected
/// byte identity with provenance, digest and precedence decision.
#[derive(Clone, Debug, PartialEq)]
pub struct ResolvedResourceReference {
    pub id: String,
    pub requested_path: String,
    pub provenance: ResourceProvenance,
    pub digest: String,
    pub byte_length: i64,
    pub resolution: ResourceResolution,
}

/// `ExecutableRecipe` subset in `src/contracts/content.ts` (pure data shape).
/// Carries `FrameOrdering` (no `PartialEq` in `contracts/time.ts`), so the
/// recipe keeps `Clone`/`Debug` only.
#[derive(Clone, Debug)]
pub struct ExecutableRecipe {
    pub schema_version: u32,
    pub id: String,
    pub preset: String,
    pub movement: ProviderReference,
    pub character: CharacterSelection,
    pub weapons: Vec<ProviderReference>,
    pub equipment: EquipmentSelection,
    pub enemies: EnemySelection,
    pub presentation: PresentationSelection,
    pub engine_behavior: ProviderReference,
    pub combat: ProviderReference,
    pub inventory: ProviderReference,
    pub match_: ProviderReference,
    pub transition: ProviderReference,
    pub execution: Vec<ExecutionSelection>,
    pub mounts: ResolvedMountPlan,
    pub resources: Vec<ResolvedResourceReference>,
    pub timing: Vec<ProviderTiming>,
    pub ordering: crate::time::FrameOrdering,
    pub weapon_behaviors: Vec<ResolvedWeaponBehaviorSelection>,
    pub recipe_map: ResolvedMap,
    pub campaign: CampaignSelection,
}

/// `ContentIdentity` in `contracts/content.ts`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ContentIdentity {
    pub family: GameFamily,
    pub edition: String,
    pub package: String,
    pub revision: String,
}

/// `createContentId` in `contracts/content.ts`: takes the identity record.
pub fn create_content_id_identity(identity: &ContentIdentity) -> String {
    create_content_id(
        identity.family,
        &identity.edition,
        &identity.package,
        &identity.revision,
    )
}

/// `ResolvedWeaponBehaviorSelection` in `contracts/content.ts`:
/// the component kind plus the source reference, artifact and definition.
#[derive(Clone, Debug, PartialEq)]
pub enum ResolvedWeaponBehaviorComponent {
    Qvm {
        abi_profile: String,
        layout: crate::weapon_behaviors::QvmWeaponBehaviorLayout,
    },
    RereleaseNative {
        declaration: crate::native_weapon::NativeWeaponBehaviorDeclaration,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct ResolvedWeaponBehaviorSelection {
    pub component: Option<ResolvedWeaponBehaviorComponent>,
    pub source: ProviderReference,
    pub artifact: ResolvedResourceReferenceStripped,
    pub definition: crate::weapon_behaviors::WeaponBehaviorDefinition,
}

/// `ExecutionModule<TArtifact>` / `ExecutionSelection` in `contracts/content.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum ExecutionSelection {
    Typescript {
        owner: ProviderReference,
        implementation: ProviderIdString,
        role: String,
    },
    Quakec {
        owner: ProviderReference,
        role: String,
        artifact: String,
    },
    Qvm {
        owner: ProviderReference,
        artifact: String,
        role: String,
    },
    Native {
        owner: ProviderReference,
        artifact: String,
        role: String,
        profile: String,
    },
}

pub type ProviderIdString = String;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_validate() {
        assert_eq!(create_content_id(GameFamily::Q1, "classic", "id1", "1"), "q1:classic:id1:1");
        assert!(is_content_id("q1:classic:id1:1"));
        assert!(!is_content_id("q4:classic:id1:1"));
        assert!(is_content_digest(&create_content_digest(&"ab".repeat(32))));
        resource_path("maps/e1m1.bsp");
        assert_eq!(GameFamily::from_str("q2"), Some(GameFamily::Q2));
        assert_eq!(GameFamily::from_str("bad"), None);
    }

    #[test]
    fn resource_ids() {
        assert_eq!(percent_encode("a b:c"), "a%20b%3Ac");
        let mount = MountIdentity { content: "q1:classic:id1:1".to_string(), id: "mount:q1:id1".to_string(), generation: 0 };
        let loose = ResourceProvenance::Loose { mount, root_path: "/games/id1".to_string(), member_path: "progs.dat".to_string() };
        let id = create_resource_id("progs.dat", &loose, &create_content_digest(&"ab".repeat(32)), 100, &ResourceResolution::DefaultOrder { plan: "mount-plan:q1:1".to_string(), rank: 0 });
        assert!(id.starts_with("resource:q1:classic:id1:1:"));
        assert_eq!(resolution_key(&ResourceResolution::Link { plan: "p".to_string(), source_prefix: "a/b".to_string(), target_path: "c/d".to_string() }), "p:link:a%2Fb:c%2Fd");
    }

    #[test]
    fn launch_selection_and_provider_refs() {
        let provider = ProviderReference { provider: "prov".to_string(), content: "q1:classic:id1:1".to_string() };
        let request = ResourceRequest { content: "q1:classic:id1:1".to_string(), path: "maps/e1m1.bsp".to_string() };
        let map = MapSelection { geometry: request.clone(), entities: provider.clone() };
        assert_eq!(map.geometry.path, "maps/e1m1.bsp");
        let sel: LaunchSelection<MapSelection> = LaunchSelection::Selected { value: map };
        assert!(matches!(sel, LaunchSelection::Selected { .. }));
        let preset: LaunchSelection<MapSelection> = LaunchSelection::Preset;
        assert!(matches!(preset, LaunchSelection::Preset));
    }

    #[test]
    fn grapple_and_hand_grenade() {
        let src = ProviderReference { provider: "p".to_string(), content: "q1:classic:id1:1".to_string() };
        let g = GrappleSelection::Enabled { source: src.clone(), binding: "slot".to_string(), mechanic: "q1-threewave".to_string(), edition: "classic".to_string() };
        assert!(matches!(g, GrappleSelection::Enabled { .. }));
        let hg = HandGrenadeSelection::Enabled { source: src, edition: "classic".to_string(), binding: "offhand".to_string(), initial_ammo: 5, capacity: 10 };
        assert!(matches!(hg, HandGrenadeSelection::Enabled { initial_ammo: 5, .. }));
    }

    #[test]
    fn archive_and_mount_shapes() {
        let mount = MountIdentity { content: "q1:classic:id1:1".to_string(), id: "mount:q1:id1".to_string(), generation: 1 };
        let archive = ArchiveMount { identity: mount.clone(), format: ArchiveFormat::Pak, archive_path: "id1/pak0.pak".to_string(), archive_digest: create_content_digest(&"ab".repeat(32)) };
        let content = ContentMount::Archive(archive);
        assert_eq!(content.identity().generation, 1);
        let loose = LooseMount { identity: mount, root_path: "/games".to_string() };
        assert_eq!(ContentMount::Loose(loose).identity().generation, 1);
    }

    #[test]
    fn content_identity_builds_id() {
        // `ContentIdentity`/`createContentId` in `contracts/content.ts`.
        let identity = ContentIdentity {
            family: GameFamily::Q3,
            edition: "classic".to_string(),
            package: "baseq3".to_string(),
            revision: "1".to_string(),
        };
        assert_eq!(create_content_id_identity(&identity), "q3:classic:baseq3:1");
    }

    #[test]
    fn weapon_behavior_selection_carries_source_and_definition() {
        // `ResolvedWeaponBehaviorSelection` in `contracts/content.ts`
        // carries the source reference, artifact and definition; the
        // component may be absent (pure TS behavior).
        let selection = ResolvedWeaponBehaviorSelection {
            component: None,
            source: ProviderReference {
                provider: "weapons".to_string(),
                content: "q3:classic:baseq3:1".to_string(),
            },
            artifact: ResolvedResourceReferenceStripped {
                id: "resource:x".to_string(),
                requested_path: "weapons.dat".to_string(),
                digest: create_content_digest(&"ab".repeat(32)),
                byte_length: 10,
            },
            definition: crate::weapon_behaviors::WeaponBehaviorDefinition {
                id: "shotgun".to_string(),
                role: "primary".to_string(),
                aspect: "fire".to_string(),
                module: crate::mods::ModuleIdentity {
                    id: "weapons".to_string(),
                    artifact_path: "weapons.qvm".to_string(),
                    digest: create_content_digest(&"ab".repeat(32)),
                    revision: "1".to_string(),
                },
                activate: None,
                fire: crate::weapon_behaviors::WeaponBehaviorCallback::Qvm {
                    module: crate::mods::ModuleIdentity {
                        id: "weapons".to_string(),
                        artifact_path: "weapons.qvm".to_string(),
                        digest: create_content_digest(&"ab".repeat(32)),
                        revision: "1".to_string(),
                    },
                    instruction_index: 0,
                },
            },
        };
        assert!(selection.component.is_none());
        assert_eq!(selection.definition.id, "shotgun");
    }

    #[test]
    fn enemy_selection_variants() {
        let ref_value = MonsterDefinitionReference { source: ProviderReference { provider: "p".to_string(), content: "q1:classic:id1:1".to_string() }, classname: "monster_grunt".to_string() };
        let target = MonsterSelectionTarget::Monster { reference: ref_value.clone() };
        let mut map = std::collections::HashMap::new();
        map.insert("monster_grunt".to_string(), target);
        let enemy = EnemySelection::Replace { default: MonsterSelectionTarget::MapDefined, by_classname: map };
        assert!(matches!(enemy, EnemySelection::Replace { .. }));
    }
}
