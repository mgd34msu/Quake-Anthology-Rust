// SPDX-License-Identifier: GPL-2.0-or-later
//! Weapon behavior catalog.
//! Port of the `WeaponBehaviorCatalog` store of
//! `src/content/catalog/weapon-behaviors.ts`: duplicate-checked
//! definitions indexed by id and role. The QuakeC resolution
//! (`resolveQcWeaponBehavior`) and trajectory inspection run over a
//! minimal program view ([`QcTrajectoryProgramView`]) populated by the
//! host from the guest `QcProgram` (this crate does not depend on
//! `quake-guest`); the native/QVM loaders keep their guest-image legs
//! behind trait host seams, following the sibling `discover_*` sync
//! mount-scan pattern in this file.

use quake_contracts::mods::ModuleIdentity;
use quake_contracts::weapon_behaviors::ProjectileRole as ContractProjectileRole;
use quake_contracts::weapon_behaviors::QvmWeaponBehaviorLayout;
use quake_contracts::weapon_behaviors::WeaponBehaviorCallback;
use quake_contracts::weapon_behaviors::WeaponBehaviorCompatibility;
use quake_contracts::weapon_behaviors::WeaponBehaviorDefinition as ContractWeaponBehaviorDefinition;

/// Projectile role a behavior fills.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ProjectileRole {
    Trajectory,
    Follow,
    Bounce,
}

/// One behavior entrypoint binding.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BehaviorEntrypoint {
    pub name: String,
}

/// Weapon behavior definition.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WeaponBehaviorDefinition {
    pub id: String,
    pub title: String,
    pub role: ProjectileRole,
    pub fire: BehaviorEntrypoint,
}

/// Duplicate-checked catalog. Insertion order is preserved (TS `Map`):
/// `for_role` reports entries in the order they were added.
#[derive(Default)]
pub struct WeaponBehaviorCatalog {
    entries: Vec<WeaponBehaviorDefinition>,
}

impl WeaponBehaviorCatalog {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add(&mut self, definition: WeaponBehaviorDefinition) -> Result<(), String> {
        if self.entries.iter().any(|entry| entry.id == definition.id) {
            return Err(format!("Duplicate weapon behavior {}", definition.id));
        }
        self.entries.push(definition);
        Ok(())
    }

    pub fn for_role(&self, role: ProjectileRole) -> Vec<WeaponBehaviorDefinition> {
        self.entries
            .iter()
            .filter(|entry| entry.role == role)
            .cloned()
            .collect()
    }

    pub fn require(&self, id: &str) -> Result<WeaponBehaviorDefinition, String> {
        self.entries
            .iter()
            .find(|entry| entry.id == id)
            .cloned()
            .ok_or_else(|| format!("Unknown weapon behavior {id}"))
    }
}

/// Weapon behavior declaration document.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WeaponBehaviorDocument {
    pub artifact_path: Option<String>,
    pub behaviors: Vec<serde_json::Value>,
}

/// Read a weapon behavior declaration document.
pub fn read_weapon_behavior_document(bytes: &[u8]) -> Result<WeaponBehaviorDocument, String> {
    let value: serde_json::Value = serde_json::from_slice(bytes)
        .map_err(|_| "Invalid weapon behavior declaration".to_string())?;
    let record = value
        .as_object()
        .ok_or_else(|| "Invalid weapon behavior declaration".to_string())?;
    if record.get("version").and_then(|version| version.as_i64()) != Some(1) {
        return Err("Invalid weapon behavior declaration".to_string());
    }
    let behaviors = record
        .get("behaviors")
        .and_then(|value| value.as_array())
        .ok_or_else(|| "Invalid weapon behavior declaration".to_string())?
        .clone();
    let artifact_path = match record.get("artifactPath") {
        None => None,
        Some(value) => Some(crate::paths::normalize_resource_path(
            value
                .as_str()
                .ok_or_else(|| "Invalid weapon behavior artifact path".to_string())?,
        )?),
    };
    Ok(WeaponBehaviorDocument {
        artifact_path,
        behaviors,
    })
}

/// Read a behavior entry id.
pub fn weapon_behavior_entry_id(entry: &serde_json::Value) -> Result<String, String> {
    entry
        .get("id")
        .and_then(|id| id.as_str())
        .map(str::to_string)
        .ok_or_else(|| "Invalid weapon behavior entry".to_string())
}

/// `readNativeWeaponBehaviorDocument` in `src/content/catalog/native-weapon-behaviors.ts`.
pub fn read_native_weapon_behavior_document(
    bytes: &[u8],
) -> Result<Vec<serde_json::Value>, String> {
    let value: serde_json::Value = serde_json::from_slice(bytes)
        .map_err(|_| "Invalid native weapon behavior document".to_string())?;
    let record = value
        .as_object()
        .ok_or_else(|| "Invalid native weapon behavior document".to_string())?;
    if record.get("version").and_then(serde_json::Value::as_i64) != Some(1) {
        return Err("Invalid native weapon behavior document".to_string());
    }
    record
        .get("profiles")
        .and_then(serde_json::Value::as_array)
        .cloned()
        .ok_or_else(|| "Invalid native weapon behavior document".to_string())
}

/// `readQvmWeaponBehaviorDocument` in `src/content/catalog/qvm-weapon-behaviors.ts`.
pub fn read_qvm_weapon_behavior_document(bytes: &[u8]) -> Result<Vec<serde_json::Value>, String> {
    let value: serde_json::Value = serde_json::from_slice(bytes)
        .map_err(|_| "Invalid qvm weapon behavior document".to_string())?;
    let record = value
        .as_object()
        .ok_or_else(|| "Invalid qvm weapon behavior document".to_string())?;
    if record.get("version").and_then(serde_json::Value::as_i64) != Some(1) {
        return Err("Invalid qvm weapon behavior document".to_string());
    }
    record
        .get("profiles")
        .and_then(serde_json::Value::as_array)
        .cloned()
        .ok_or_else(|| "Invalid qvm weapon behavior document".to_string())
}

/// Mounted native weapon behavior (sync mount-scan entry).
#[derive(Clone, Debug, PartialEq)]
pub struct MountedNativeWeaponBehavior {
    pub artifact_path: String,
    pub digest: String,
    pub declaration: serde_json::Value,
}

/// Mounted QVM weapon behavior (sync mount-scan entry).
#[derive(Clone, Debug, PartialEq)]
pub struct MountedQvmWeaponBehavior {
    pub artifact_path: String,
    pub digest: String,
    pub abi_profile: String,
    pub declaration: serde_json::Value,
}

/// QuakeC weapon behavior discovery result.
#[derive(Clone, Debug, PartialEq)]
pub enum MountedWeaponBehaviorDiscovery {
    Declared {
        declarations: Vec<serde_json::Value>,
    },
    Undeclared {
        reason: String,
    },
}

/// Opener for sync mount scans: `None` is a miss, `Err` is a host fault.
pub trait MountBytesReader {
    fn open_bytes(&self, path: &str) -> Result<Option<Vec<u8>>, String>;
}

/// `discoverNativeWeaponBehaviors` in `src/content/catalog/native-weapon-behaviors.ts` as a sync mount scan.
pub fn discover_native_weapon_behaviors<R: MountBytesReader>(
    reader: &R,
    provider: &str,
) -> Result<Option<Vec<MountedNativeWeaponBehavior>>, String> {
    let document = reader.open_bytes("native-weapon-behaviors.json")?;
    if document.is_none() {
        let dll = reader.open_bytes("game_x64.dll")?;
        if dll.is_none() {
            return Ok(None);
        }
        let bytes = dll.unwrap();
        let digest = crate::mount_gate::digest_bytes(&bytes);
        let declaration = serde_json::json!({
            "version": 1,
            "kind": "q2-api2023-trajectory",
            "abi": "windows-x86-64",
            "artifactPath": "game_x64.dll",
            "artifactDigest": digest,
            "id": "q2:builtin",
            "title": "builtin rerelease behavior",
            "provider": provider,
        });
        return Ok(Some(vec![MountedNativeWeaponBehavior {
            artifact_path: "game_x64.dll".to_string(),
            digest,
            declaration,
        }]));
    }
    let profiles = read_native_weapon_behavior_document(&document.unwrap())?;
    let mut result = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for declaration in profiles {
        let artifact_path = declaration
            .get("artifactPath")
            .and_then(serde_json::Value::as_str)
            .ok_or_else(|| "Invalid native weapon behavior declaration".to_string())?;
        let normalized = crate::paths::normalize_resource_path(artifact_path)?;
        let opened = reader.open_bytes(&normalized)?;
        let Some(bytes) = opened else {
            return Err(format!(
                "Declared native behavior artifact is missing: {normalized}"
            ));
        };
        let digest = crate::mount_gate::digest_bytes(&bytes);
        let id = declaration
            .get("id")
            .and_then(serde_json::Value::as_str)
            .unwrap_or(&normalized)
            .to_string();
        if !seen.insert(id.clone()) {
            return Err(format!("Duplicate native weapon behavior {id}"));
        }
        result.push(MountedNativeWeaponBehavior {
            artifact_path: normalized,
            digest,
            declaration,
        });
    }
    Ok(Some(result))
}

/// `discoverQvmWeaponBehaviors` in `src/content/catalog/qvm-weapon-behaviors.ts` as a sync mount scan.
pub fn discover_qvm_weapon_behaviors<R: MountBytesReader>(
    reader: &R,
    _provider: &str,
) -> Result<Option<Vec<MountedQvmWeaponBehavior>>, String> {
    let opened = reader.open_bytes("qvm-weapon-behaviors.json")?;
    let Some(bytes) = opened else {
        return Ok(None);
    };
    let profiles = read_qvm_weapon_behavior_document(&bytes)?;
    let mut result = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for declaration in profiles {
        let artifact_path = declaration
            .get("artifactPath")
            .and_then(serde_json::Value::as_str)
            .ok_or_else(|| "Invalid qvm weapon behavior declaration".to_string())?;
        let normalized = crate::paths::normalize_resource_path(artifact_path)?;
        let abi_profile = declaration
            .get("abiProfile")
            .and_then(serde_json::Value::as_str)
            .ok_or_else(|| "Invalid qvm weapon behavior declaration".to_string())?;
        if abi_profile != "q3-modern" && abi_profile != "q3-1.16n-base" {
            return Err("Invalid qvm weapon behavior declaration".to_string());
        }
        let artifact_bytes = reader.open_bytes(&normalized)?;
        let Some(bytes) = artifact_bytes else {
            return Err(format!(
                "Declared QVM behavior artifact is missing: {normalized}"
            ));
        };
        let digest = crate::mount_gate::digest_bytes(&bytes);
        let id = declaration
            .get("id")
            .and_then(serde_json::Value::as_str)
            .map(|id| format!("qvm:{id}"))
            .or_else(|| {
                declaration
                    .get("artifactPath")
                    .and_then(serde_json::Value::as_str)
                    .map(str::to_string)
            })
            .unwrap_or(normalized.clone());
        if !seen.insert(id.clone()) {
            return Err(format!("Duplicate QVM weapon behavior {id}"));
        }
        result.push(MountedQvmWeaponBehavior {
            artifact_path: normalized,
            digest,
            abi_profile: abi_profile.to_string(),
            declaration,
        });
    }
    Ok(Some(result))
}

/// `behaviorId` in `src/content/catalog/weapon-behaviors.ts`:
/// `/^[^:\s]+:[^\s]+$/` (namespace, colon, name; no whitespace anywhere).
fn is_namespaced_behavior_id(id: &str) -> bool {
    let Some((namespace, name)) = id.split_once(':') else {
        return false;
    };
    !namespace.is_empty() && !name.is_empty() && !id.chars().any(char::is_whitespace)
}

/// `declarationDigest` in `src/content/catalog/weapon-behaviors.ts`:
/// canonical `sha256:` digest, or bare 64 lowercase hex (normalized).
fn normalize_declaration_digest(digest: &str) -> Option<String> {
    if let Some(hex) = digest.strip_prefix("sha256:") {
        if hex.len() == 64
            && hex
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        {
            return Some(digest.to_string());
        }
        return None;
    }
    if digest.len() == 64
        && digest
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return Some(format!("sha256:{digest}"));
    }
    None
}

/// Shared `discoverQcWeaponBehaviors` entry gate (`weapon-behaviors.ts:108-124`).
fn parse_qc_declaration_entry(
    entry: &serde_json::Value,
) -> Result<(String, SourceWeaponBehaviorMetadata), String> {
    let record = entry
        .as_object()
        .ok_or_else(|| "Invalid weapon behavior entry".to_string())?;
    let id = record
        .get("id")
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| "Invalid weapon behavior entry".to_string())?;
    if !is_namespaced_behavior_id(id) {
        return Err("Invalid weapon behavior entry".to_string());
    }
    let title = record
        .get("title")
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| "Invalid weapon behavior entry".to_string())?;
    let digest = record
        .get("artifactDigest")
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| "Invalid weapon behavior entry".to_string())?;
    let fire_function = record
        .get("fireFunction")
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| "Invalid weapon behavior entry".to_string())?;
    let activation_function = match record.get("activationFunction") {
        None => None,
        Some(value) => Some(
            value
                .as_str()
                .ok_or_else(|| "Invalid weapon behavior entry".to_string())?
                .to_string(),
        ),
    };
    let role = record
        .get("role")
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| "Invalid weapon behavior entry".to_string())?;
    let role = ContractProjectileRole::from_name(role)
        .ok_or_else(|| "Invalid weapon behavior entry".to_string())?;
    if record.get("aspect").and_then(serde_json::Value::as_str) != Some("trajectory") {
        return Err("Invalid weapon behavior entry".to_string());
    }
    let artifact_digest = normalize_declaration_digest(digest)
        .ok_or_else(|| "Invalid weapon behavior artifact digest".to_string())?;
    Ok((
        id.to_string(),
        SourceWeaponBehaviorMetadata {
            id: id.to_string(),
            title: title.to_string(),
            artifact_digest,
            role,
            aspect: "trajectory".to_string(),
            fire_function: fire_function.to_string(),
            activation_function,
        },
    ))
}

/// `discoverQcWeaponBehaviors` in `src/content/catalog/weapon-behaviors.ts` as a sync mount scan.
/// Without the QcProgram bytecode surface, `undeclared` reports the same reason; `declared`
/// validates entry shape and digest like `discoverQcWeaponBehaviors` then returns raw declarations.
/// For the resolved form (`WeaponBehaviorCompatibility` per entry, bytecode bindings
/// when undeclared) use [`discover_qc_weapon_behaviors_resolved`].
pub fn discover_qc_weapon_behaviors<R: MountBytesReader>(
    reader: &R,
) -> Result<MountedWeaponBehaviorDiscovery, String> {
    let resource = reader.open_bytes("weapon-behaviors.json")?;
    let Some(bytes) = resource else {
        return Ok(MountedWeaponBehaviorDiscovery::Undeclared {
            reason: "No authored weapon behavior declaration; bytecode callback stores do not establish projectile role, activation gate or selected aspect".to_string(),
        });
    };
    let document = read_weapon_behavior_document(&bytes)?;
    let mut seen = std::collections::HashSet::new();
    for entry in &document.behaviors {
        let (id, _) = parse_qc_declaration_entry(entry)?;
        if !seen.insert(id.clone()) {
            return Err(format!("Duplicate declared weapon behavior {id}"));
        }
    }
    Ok(MountedWeaponBehaviorDiscovery::Declared {
        declarations: document.behaviors,
    })
}

/// Full `MountedWeaponBehaviorDiscovery` (`weapon-behaviors.ts:86-138`) with
/// the QcProgram surface: declared entries resolve via
/// [`resolve_qc_weapon_behavior`]; undeclared carries the
/// [`inspect_qc_trajectory_bindings`] result beside the reason.
#[derive(Clone, Debug, PartialEq)]
pub enum ResolvedQcWeaponBehaviorDiscovery {
    Declared {
        declarations: Vec<WeaponBehaviorCompatibility>,
    },
    Undeclared {
        bindings: Vec<QcTrajectoryBindingInspection>,
        reason: String,
    },
}

/// `discoverQcWeaponBehaviors` in `src/content/catalog/weapon-behaviors.ts`.
pub fn discover_qc_weapon_behaviors_resolved<R: MountBytesReader>(
    reader: &R,
    module: &ModuleIdentity,
    program: &QcTrajectoryProgramView,
) -> Result<ResolvedQcWeaponBehaviorDiscovery, String> {
    let resource = reader.open_bytes("weapon-behaviors.json")?;
    let Some(bytes) = resource else {
        return Ok(ResolvedQcWeaponBehaviorDiscovery::Undeclared {
            bindings: inspect_qc_trajectory_bindings(program),
            reason: "No authored weapon behavior declaration; bytecode callback stores do not establish projectile role, activation gate or selected aspect".to_string(),
        });
    };
    let document = read_weapon_behavior_document(&bytes)?;
    let mut seen = std::collections::HashSet::new();
    let mut declarations = Vec::new();
    for entry in &document.behaviors {
        let (id, metadata) = parse_qc_declaration_entry(entry)?;
        if !seen.insert(id.clone()) {
            return Err(format!("Duplicate declared weapon behavior {id}"));
        }
        declarations.push(resolve_qc_weapon_behavior(module, program, &metadata));
    }
    Ok(ResolvedQcWeaponBehaviorDiscovery::Declared { declarations })
}

impl MountBytesReader for crate::mount_gate::BorrowedMountedReader<'_> {
    fn open_bytes(&self, path: &str) -> Result<Option<Vec<u8>>, String> {
        Ok(self.open(path)?.map(|opened| opened.bytes))
    }
}

// ---------------------------------------------------------------------------
// QuakeC source behavior resolution + trajectory inspection
// ---------------------------------------------------------------------------
//
// Ports of `SourceWeaponBehaviorMetadata`, `resolveQcWeaponBehavior`,
// `QcTrajectoryBindingInspection` and `inspectQcTrajectoryBindings` from
// `src/content/catalog/weapon-behaviors.ts` over [`QcTrajectoryProgramView`].

/// `SourceWeaponBehaviorMetadata` in `src/content/catalog/weapon-behaviors.ts`.
/// Metadata comes from the mounted source provider's declaration or observed
/// source weapon binding. The namespaced-id shape (`${string}:${string}`) is
/// validated by the declaration gate (`discover_qc_weapon_behaviors`), not
/// here.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceWeaponBehaviorMetadata {
    pub id: String,
    pub title: String,
    pub artifact_digest: String,
    pub role: ContractProjectileRole,
    pub aspect: String,
    pub fire_function: String,
    pub activation_function: Option<String>,
}

/// One field/global row of [`QcTrajectoryProgramView`], mirroring one
/// `QcDefinition` in `src/compat/qc/program.ts` (`value_type` spells
/// `QcValueType`, e.g. `"function"`; duplicate names keep the first, like
/// `QcProgram.globalsByName` / `fieldsByName`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QcTrajectoryDefinitionView {
    pub name: String,
    pub value_type: String,
    pub offset: u32,
}

/// One function row of [`QcTrajectoryProgramView`], mirroring one `QcFunction`
/// in `src/compat/qc/program.ts` (`first_statement` is the signed raw value:
/// negative for builtins).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QcTrajectoryFunctionView {
    pub index: usize,
    pub first_statement: i32,
    pub name: String,
    pub parameter_sizes: Vec<usize>,
}

/// One statement row of [`QcTrajectoryProgramView`], mirroring one
/// `QcStatement` in `src/compat/qc/program.ts` (`opcode` is the raw
/// `QcOpcode` value; operands are the raw word offsets).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QcTrajectoryStatementView {
    pub opcode: u16,
    pub a: u32,
    pub b: u32,
    pub c: u32,
}

/// `QcOpcode.Address` (30) in `src/compat/qc/program.ts`.
pub const QC_OPCODE_ADDRESS: u16 = 30;
/// `QcOpcode.StoreFn` (36) in `src/compat/qc/program.ts`.
pub const QC_OPCODE_STORE_FN: u16 = 36;
/// `QcOpcode.StorePFn` (42) in `src/compat/qc/program.ts`.
pub const QC_OPCODE_STORE_P_FN: u16 = 42;

/// Minimal QuakeC program surface for weapon-behavior resolution and
/// trajectory inspection: the subset of guest `QcProgram` these kernels
/// read (`digest`, field/global tables, functions in index order,
/// statements, initial globals). Host remainder: the guest host populates
/// this view from its loaded `QcProgram`; this crate cannot depend on
/// `quake-guest`, so nothing here fakes that extraction.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct QcTrajectoryProgramView {
    pub digest: String,
    pub fields: Vec<QcTrajectoryDefinitionView>,
    pub globals: Vec<QcTrajectoryDefinitionView>,
    pub functions: Vec<QcTrajectoryFunctionView>,
    pub statements: Vec<QcTrajectoryStatementView>,
    pub initial_globals: Vec<u8>,
}

/// `qcWeaponBehaviorCapabilityError` in `src/compat/qc/weapon-behavior-profile.ts`
/// over [`QcTrajectoryProgramView`].
fn qc_weapon_behavior_capability_error(program: &QcTrajectoryProgramView) -> Option<String> {
    const REQUIRED_FIELDS: [(&str, &str); 12] = [
        ("origin", "vector"),
        ("velocity", "vector"),
        ("angles", "vector"),
        ("mins", "vector"),
        ("maxs", "vector"),
        ("v_angle", "vector"),
        ("health", "float"),
        ("solid", "float"),
        ("nextthink", "float"),
        ("classname", "string"),
        ("netname", "string"),
        ("think", "function"),
    ];
    const REQUIRED_GLOBALS: [(&str, &str); 2] = [("self", "entity"), ("other", "entity")];
    const OPTIONAL_FIELDS: [(&str, &str); 3] = [
        ("model", "string"),
        ("modelindex", "float"),
        ("chain", "entity"),
    ];
    const OPTIONAL_GLOBALS: [(&str, &str); 12] = [
        ("time", "float"),
        ("trace_endpos", "vector"),
        ("trace_plane_normal", "vector"),
        ("trace_ent", "entity"),
        ("deathmatch", "float"),
        ("coop", "float"),
        ("trace_fraction", "float"),
        ("trace_allsolid", "float"),
        ("trace_startsolid", "float"),
        ("trace_inwater", "float"),
        ("trace_inopen", "float"),
        ("trace_plane_dist", "float"),
    ];
    for (name, kind) in REQUIRED_FIELDS {
        match program.fields.iter().find(|field| field.name == name) {
            Some(entry) if entry.value_type == kind => {}
            _ => {
                return Some(format!(
                    "QuakeC trajectory adapter requires entity field {name} of type {kind}"
                ));
            }
        }
    }
    for (name, kind) in REQUIRED_GLOBALS {
        match program.globals.iter().find(|global| global.name == name) {
            Some(entry) if entry.value_type == kind => {}
            _ => {
                return Some(format!(
                    "QuakeC trajectory adapter requires global {name} of type {kind}"
                ));
            }
        }
    }
    for (name, kind) in OPTIONAL_FIELDS {
        if let Some(entry) = program.fields.iter().find(|field| field.name == name) {
            if entry.value_type != kind {
                return Some(format!(
                    "QuakeC trajectory adapter requires declared entity field {name} to have type {kind}"
                ));
            }
        }
    }
    for (name, kind) in OPTIONAL_GLOBALS {
        if let Some(entry) = program.globals.iter().find(|global| global.name == name) {
            if entry.value_type != kind {
                return Some(format!(
                    "QuakeC trajectory adapter requires declared global {name} to have type {kind}"
                ));
            }
        }
    }
    None
}

/// `resolveQcWeaponBehavior` in `src/content/catalog/weapon-behaviors.ts`.
///
/// Artifact identity is checked before any source callback is exposed. The
/// shared contract definition carries no `title` (see the `quake-contracts`
/// convention; the title stays on [`SourceWeaponBehaviorMetadata`]).
pub fn resolve_qc_weapon_behavior(
    module: &ModuleIdentity,
    program: &QcTrajectoryProgramView,
    metadata: &SourceWeaponBehaviorMetadata,
) -> WeaponBehaviorCompatibility {
    if module.digest != program.digest || metadata.artifact_digest != program.digest {
        return WeaponBehaviorCompatibility::Unsupported {
            reason: "Behavior metadata belongs to a different source artifact".to_string(),
        };
    }
    if let Some(capability) = qc_weapon_behavior_capability_error(program) {
        return WeaponBehaviorCompatibility::Unsupported { reason: capability };
    }
    let callback = |name: &str| -> Option<WeaponBehaviorCallback> {
        let function = program
            .functions
            .iter()
            .find(|function| function.name == name)?;
        if function.index == 0
            || function.first_statement < 0
            || !function.parameter_sizes.is_empty()
        {
            return None;
        }
        Some(WeaponBehaviorCallback::Quakec {
            module: module.clone(),
            function_index: function.index as i64,
        })
    };
    let fire = match callback(&metadata.fire_function) {
        Some(fire) => fire,
        None => {
            return WeaponBehaviorCompatibility::Unsupported {
                reason: "Declared behavior entrypoint is absent from the source program"
                    .to_string(),
            };
        }
    };
    let activate = match &metadata.activation_function {
        None => None,
        Some(name) => match callback(name) {
            Some(activate) => Some(activate),
            None => {
                return WeaponBehaviorCompatibility::Unsupported {
                    reason: "Declared behavior entrypoint is absent from the source program"
                        .to_string(),
                };
            }
        },
    };
    WeaponBehaviorCompatibility::Supported {
        definition: ContractWeaponBehaviorDefinition {
            id: metadata.id.clone(),
            role: metadata.role.name().to_string(),
            aspect: metadata.aspect.clone(),
            module: module.clone(),
            activate,
            fire,
        },
    }
}

/// `QcTrajectoryBindingInspection` in `src/content/catalog/weapon-behaviors.ts`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QcTrajectoryBindingInspection {
    pub producer_function: usize,
    pub think_function: usize,
    pub statement: usize,
}

/// `inspectQcTrajectoryBindings` in `src/content/catalog/weapon-behaviors.ts`.
///
/// Reports explicit bytecode stores to the source ABI think field; it does
/// not infer a weapon role.
pub fn inspect_qc_trajectory_bindings(
    program: &QcTrajectoryProgramView,
) -> Vec<QcTrajectoryBindingInspection> {
    let Some(think) = program.fields.iter().find(|field| field.name == "think") else {
        return Vec::new();
    };
    let think_offset = think.offset;
    let word = |offset: u32| -> Option<i32> {
        let start = (offset as usize).checked_mul(4)?;
        let end = start.checked_add(4)?;
        let bytes = program.initial_globals.get(start..end)?;
        Some(i32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
    };
    let mut functions: Vec<&QcTrajectoryFunctionView> = program
        .functions
        .iter()
        .filter(|function| function.index != 0 && function.first_statement >= 0)
        .collect();
    functions.sort_by_key(|function| function.first_statement);
    let mut result = Vec::new();
    for (position, function) in functions.iter().enumerate() {
        let start = function.first_statement as usize;
        let end = functions
            .get(position + 1)
            .map_or(program.statements.len(), |next| {
                next.first_statement as usize
            });
        let mut cursor = start;
        while cursor + 1 < end {
            let address = program.statements.get(cursor);
            let store = program.statements.get(cursor + 1);
            let (address, store) = match (address, store) {
                (Some(address), Some(store)) => (address, store),
                _ => {
                    cursor += 1;
                    continue;
                }
            };
            if address.opcode != QC_OPCODE_ADDRESS
                || store.opcode != QC_OPCODE_STORE_P_FN
                || address.c != store.b
                || word(address.b) != Some(think_offset as i32)
            {
                cursor += 1;
                continue;
            }
            let Some(target) = word(store.a) else {
                cursor += 1;
                continue;
            };
            if target < 0 {
                cursor += 1;
                continue;
            }
            let Some(callback) = program.functions.get(target as usize) else {
                cursor += 1;
                continue;
            };
            if callback.index == 0 || callback.first_statement < 0 {
                cursor += 1;
                continue;
            }
            // Only the literal function global is an artifact identity;
            // mutable function variables require runtime observation.
            let literal = program.globals.iter().any(|global| {
                global.value_type == "function"
                    && global.offset == store.a
                    && global.name == callback.name
            });
            if !literal {
                cursor += 1;
                continue;
            }
            if program
                .statements
                .iter()
                .any(|statement| statement.opcode == QC_OPCODE_STORE_FN && statement.b == store.a)
            {
                cursor += 1;
                continue;
            }
            result.push(QcTrajectoryBindingInspection {
                producer_function: function.index,
                think_function: callback.index,
                statement: cursor + 1,
            });
            cursor += 1;
        }
    }
    result
}

// ---------------------------------------------------------------------------
// Native / QVM loaders with host seams
// ---------------------------------------------------------------------------
//
// Ports of `loadNativeWeaponBehavior` (`native-weapon-behaviors.ts`) and
// `loadQvmWeaponBehavior` (`qvm-weapon-behaviors.ts`) as sync mount scans
// over [`MountBytesReader`], following the sibling `discover_*` pair in
// this file. Declaration parsing, PE image validation, rerelease definition
// building, QVM artifact resolution and QVM profile admission live in
// `quake-persistence` / `quake-guest`, which this crate does not depend on;
// the traits below are the seams the guest host implements (host remainder,
// never faked here).

/// Host seam for the guest-dependent legs of `loadNativeWeaponBehavior`
/// (`readNativeWeaponDeclaration`, `parsePe` + `validateNativeWeaponImage`,
/// `rereleaseWeaponDefinition` in TS).
pub trait NativeWeaponBehaviorHost {
    fn validate_declaration(
        &self,
        declaration: &serde_json::Value,
        module: Option<&ModuleIdentity>,
    ) -> Result<(), String>;
    fn validate_image(&self, declaration: &serde_json::Value, bytes: &[u8]) -> Result<(), String>;
    fn resolve_definition(
        &self,
        module: &ModuleIdentity,
        declaration: &serde_json::Value,
    ) -> Result<Option<ContractWeaponBehaviorDefinition>, String>;
    /// `builtInRereleaseWeaponDeclaration` (TS rerelease `weapon-behavior-profile.ts:42`):
    /// the built-in declaration for the opened DLL module, `None` when the image
    /// has no built-in behavior declaration. Default: no built-in declaration.
    fn builtin_declaration(&self, _module: &ModuleIdentity) -> Option<serde_json::Value> {
        None
    }
}

/// Loaded native weapon behavior plan (`MountedNativeWeaponBehavior` in
/// `native-weapon-behaviors.ts`).
#[derive(Clone, Debug, PartialEq)]
pub struct LoadedNativeWeaponBehavior {
    pub artifact_path: String,
    pub digest: String,
    pub module: ModuleIdentity,
    pub definition: ContractWeaponBehaviorDefinition,
    pub declaration: serde_json::Value,
}

/// `loadNativeWeaponBehavior` in `src/content/catalog/native-weapon-behaviors.ts`
/// as a sync mount scan.
pub fn load_native_weapon_behavior<R: MountBytesReader, H: NativeWeaponBehaviorHost>(
    reader: &R,
    provider: &str,
    host: &H,
    declaration: &serde_json::Value,
) -> Result<LoadedNativeWeaponBehavior, String> {
    host.validate_declaration(declaration, None)?;
    let artifact_path = declaration
        .get("artifactPath")
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| "Invalid native weapon behavior declaration".to_string())?;
    let normalized = crate::paths::normalize_resource_path(artifact_path)?;
    let Some(bytes) = reader.open_bytes(&normalized)? else {
        return Err(format!(
            "Declared native behavior artifact is missing: {normalized}"
        ));
    };
    let digest = crate::mount_gate::digest_bytes(&bytes);
    let module = ModuleIdentity {
        id: provider.to_string(),
        artifact_path: normalized.clone(),
        digest: digest.clone(),
        revision: digest.clone(),
    };
    host.validate_declaration(declaration, Some(&module))?;
    host.validate_image(declaration, &bytes)?;
    let definition = host.resolve_definition(&module, declaration)?;
    let Some(definition) = definition else {
        return Err("Declared native behavior has no executable definition".to_string());
    };
    Ok(LoadedNativeWeaponBehavior {
        artifact_path: normalized,
        digest,
        module,
        definition,
        declaration: declaration.clone(),
    })
}

/// QVM weapon profile plan (`QvmWeaponProfile` in
/// `src/compat/qvm/weapon-behavior-profile.ts`; the title travels beside the
/// contract definition, which carries no `title`).
#[derive(Clone, Debug, PartialEq)]
pub struct QvmWeaponProfilePlan {
    pub definition: ContractWeaponBehaviorDefinition,
    pub title: String,
    pub layout: QvmWeaponBehaviorLayout,
}

/// Host seam for the guest-dependent legs of `loadQvmWeaponBehavior`
/// (`resolveQvmArtifact` + `readQvmWeaponProfile` in TS).
pub trait QvmWeaponBehaviorHost {
    /// `resolveQvmArtifact` with role `qagame` plus the bytecode gate: the
    /// host resolves the exact artifact and errors when it is not actual
    /// bytecode (TS: "QVM weapon behavior requires actual bytecode").
    fn require_bytecode_artifact(
        &self,
        abi_profile: &str,
        bytes: &[u8],
        module: &ModuleIdentity,
    ) -> Result<(), String>;
    fn read_profile(
        &self,
        declaration: &serde_json::Value,
        abi_profile: &str,
        module: &ModuleIdentity,
    ) -> Result<QvmWeaponProfilePlan, String>;
}

/// Loaded QVM weapon behavior plan (`MountedQvmWeaponBehavior` in
/// `qvm-weapon-behaviors.ts`).
#[derive(Clone, Debug, PartialEq)]
pub struct LoadedQvmWeaponBehavior {
    pub artifact_path: String,
    pub digest: String,
    pub abi_profile: String,
    pub module: ModuleIdentity,
    pub profile: QvmWeaponProfilePlan,
    pub declaration: serde_json::Value,
}

/// `loadQvmWeaponBehavior` in `src/content/catalog/qvm-weapon-behaviors.ts`
/// as a sync mount scan.
pub fn load_qvm_weapon_behavior<R: MountBytesReader, H: QvmWeaponBehaviorHost>(
    reader: &R,
    provider: &str,
    host: &H,
    declaration: &serde_json::Value,
) -> Result<LoadedQvmWeaponBehavior, String> {
    let artifact_path = declaration
        .get("artifactPath")
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| "Invalid qvm weapon behavior declaration".to_string())?;
    let normalized = crate::paths::normalize_resource_path(artifact_path)?;
    let abi_profile = declaration
        .get("abiProfile")
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| "Invalid qvm weapon behavior declaration".to_string())?;
    if abi_profile != "q3-modern" && abi_profile != "q3-1.16n-base" {
        return Err("Invalid qvm weapon behavior declaration".to_string());
    }
    let abi_profile = abi_profile.to_string();
    let Some(bytes) = reader.open_bytes(&normalized)? else {
        return Err(format!(
            "Declared QVM behavior artifact is missing: {normalized}"
        ));
    };
    let digest = crate::mount_gate::digest_bytes(&bytes);
    let module = ModuleIdentity {
        id: provider.to_string(),
        artifact_path: normalized.clone(),
        digest: digest.clone(),
        revision: digest.clone(),
    };
    host.require_bytecode_artifact(&abi_profile, &bytes, &module)?;
    let profile = host.read_profile(declaration, &abi_profile, &module)?;
    Ok(LoadedQvmWeaponBehavior {
        artifact_path: normalized,
        digest,
        abi_profile,
        module,
        profile,
        declaration: declaration.clone(),
    })
}

/// `discoverNativeWeaponBehaviors` in `src/content/catalog/native-weapon-behaviors.ts`
/// with the guest legs wired through [`NativeWeaponBehaviorHost`]: each profile
/// loads via [`load_native_weapon_behavior`] and duplicates are rejected on the
/// resolved definition id. Without a `native-weapon-behaviors.json` document,
/// the `game_x64.dll` built-in leg applies (`builtInRereleaseWeaponDeclaration`
/// + one load, or `None` when the host provides no built-in declaration).
pub fn discover_native_weapon_behaviors_with_host<
    R: MountBytesReader,
    H: NativeWeaponBehaviorHost,
>(
    reader: &R,
    provider: &str,
    host: &H,
) -> Result<Option<Vec<LoadedNativeWeaponBehavior>>, String> {
    if let Some(document) = reader.open_bytes("native-weapon-behaviors.json")? {
        let profiles = read_native_weapon_behavior_document(&document)?;
        let mut result = Vec::new();
        let mut seen = std::collections::HashSet::new();
        for declaration in &profiles {
            let entry = load_native_weapon_behavior(reader, provider, host, declaration)?;
            let id = entry.definition.id.clone();
            if !seen.insert(id.clone()) {
                return Err(format!("Duplicate native weapon behavior {id}"));
            }
            result.push(entry);
        }
        return Ok(Some(result));
    }
    let Some(bytes) = reader.open_bytes("game_x64.dll")? else {
        return Ok(None);
    };
    let digest = crate::mount_gate::digest_bytes(&bytes);
    let module = ModuleIdentity {
        id: provider.to_string(),
        artifact_path: "game_x64.dll".to_string(),
        digest: digest.clone(),
        revision: digest,
    };
    let Some(declaration) = host.builtin_declaration(&module) else {
        return Ok(None);
    };
    Ok(Some(vec![load_native_weapon_behavior(
        reader,
        provider,
        host,
        &declaration,
    )?]))
}

/// `discoverQvmWeaponBehaviors` in `src/content/catalog/qvm-weapon-behaviors.ts`
/// with the guest legs wired through [`QvmWeaponBehaviorHost`]: each profile
/// loads via [`load_qvm_weapon_behavior`] and duplicates are rejected on the
/// resolved `profile.definition.id`.
pub fn discover_qvm_weapon_behaviors_with_host<R: MountBytesReader, H: QvmWeaponBehaviorHost>(
    reader: &R,
    provider: &str,
    host: &H,
) -> Result<Option<Vec<LoadedQvmWeaponBehavior>>, String> {
    let Some(bytes) = reader.open_bytes("qvm-weapon-behaviors.json")? else {
        return Ok(None);
    };
    let profiles = read_qvm_weapon_behavior_document(&bytes)?;
    let mut result = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for declaration in &profiles {
        let entry = load_qvm_weapon_behavior(reader, provider, host, declaration)?;
        let id = entry.profile.definition.id.clone();
        if !seen.insert(id.clone()) {
            return Err(format!("Duplicate QVM weapon behavior {id}"));
        }
        result.push(entry);
    }
    Ok(Some(result))
}
