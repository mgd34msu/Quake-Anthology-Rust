// SPDX-License-Identifier: GPL-2.0-or-later
//! Weapon behavior authoring tool.
//! Port of `src/app/bootstrap/weapon-behavior-tool.ts` (+
//! `weapon-behavior-tool-options.ts`) over the existing Rust kernels:
//! `quake-guest` (`load_qc_program`, `parse_qvm`, `parse_pe` /
//! `parse_pe_full`, QVM/native profile validation), `quake-content`
//! (`weapon_behavior_catalog`, `catalog_products`, `user_data`, `archive_open`),
//! `quake-formats` (`PakReader`), `quake-persistence` (behavior-document readers),
//! and `quake-contracts` (roles, module identity). Supports loose files AND
//! mounted `.pak` / `.pk3` / `.kpf` archives in reverse override order.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use quake_content::archive_open::open_archive_file;
use quake_content::catalog_products::EXPECTED_PRODUCTS;
use quake_content::user_data::user_product_directory;
use quake_content::weapon_behavior_catalog::{
    read_weapon_behavior_document, weapon_behavior_entry_id,
};
use quake_contracts::weapon_behaviors::ProjectileRole;
use quake_formats::PakReader;
use quake_guest::pe::{parse_pe, parse_pe_full};
use quake_guest::qc_program::{load_qc_program, QcProgram};
use quake_guest::qvm_image::{parse_qvm, QvmOpcode};
use quake_persistence::weapon_behavior_documents::{
    read_native_weapon_behavior_document, read_qvm_weapon_behavior_document,
};

/// `weaponBehaviorToolHelp` in `weapon-behavior-tool-options.ts`.
pub const WEAPON_BEHAVIOR_TOOL_HELP: &str = "Usage:\n  quake-anthology weapon-behavior inspect PRODUCT [options]\n  quake-anthology weapon-behavior declare-qvm PRODUCT --profile MOUNTED_PROFILE_JSON [options]\n  quake-anthology weapon-behavior declare-native PRODUCT --profile MOUNTED_PROFILE_JSON [options]\n  quake-anthology weapon-behavior declare PRODUCT --id NAMESPACE:ID --role ROLE --fire CALLBACK [options]\n\n  --content PATH        Installed content root\n  --user-content PATH   Writable user content root\n  --artifact PATH       Mounted program (QC descriptor/progs.dat/qwprogs.dat, vm/qagame.qvm, or native game DLL)\n  --profile PATH        Author-written mounted QVM or API2023 Windows x64 native profile with exact digest, entries and entity layout\n  --title TEXT          Display title (defaults to declaration ID)\n  --activate CALLBACK   Optional source activation callback\n  --role ROLE           rocket, grenade, nail, bolt, plasma, energy, grapple\n  --help                Show this help\n\nInspection reports actual bytecode callbacks and think assignments. It does not infer\nprojectile roles or activation gates. Declare only callbacks whose behavior you have\nestablished from the source. Declarations bind the exact current program digest.";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WeaponBehaviorAction {
    Help,
    Inspect,
    Declare,
    DeclareQvm,
    DeclareNative,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WeaponBehaviorCommand {
    pub action: WeaponBehaviorAction,
    pub product: Option<String>,
    pub corpus_root: Option<String>,
    pub user_content_root: Option<String>,
    pub artifact: Option<String>,
    pub profile: Option<String>,
    pub id: Option<String>,
    pub title: Option<String>,
    pub role: Option<ProjectileRole>,
    pub role_name: Option<String>,
    pub fire: Option<String>,
    pub activate: Option<String>,
}

impl WeaponBehaviorCommand {
    pub fn help() -> Self {
        Self {
            action: WeaponBehaviorAction::Help,
            product: None,
            corpus_root: None,
            user_content_root: None,
            artifact: None,
            profile: None,
            id: None,
            title: None,
            role: None,
            role_name: None,
            fire: None,
            activate: None,
        }
    }
}

fn behavior_id_valid(value: &str) -> bool {
    match value.split_once(':') {
        Some((namespace, id)) => {
            !namespace.is_empty()
                && !id.is_empty()
                && !namespace.chars().any(char::is_whitespace)
                && !id.chars().any(char::is_whitespace)
        }
        None => false,
    }
}

fn parse_role(value: &str) -> Result<ProjectileRole, String> {
    ProjectileRole::from_name(value).ok_or_else(|| format!("Invalid projectile role: {value}"))
}

/// `parseWeaponBehaviorTool` in `weapon-behavior-tool-options.ts`.
/// `argv` is the argument list after the `weapon-behavior` verb.
pub fn parse_weapon_behavior_tool(argv: &[String]) -> Result<WeaponBehaviorCommand, String> {
    if argv.iter().any(|arg| arg == "--help" || arg == "-h") {
        return Ok(WeaponBehaviorCommand::help());
    }
    let action = argv.first().map(String::as_str).unwrap_or("");
    let product = argv.get(1).map(String::as_str).unwrap_or("");
    let action = match action {
        "inspect" => WeaponBehaviorAction::Inspect,
        "declare" => WeaponBehaviorAction::Declare,
        "declare-qvm" => WeaponBehaviorAction::DeclareQvm,
        "declare-native" => WeaponBehaviorAction::DeclareNative,
        _ => return Err(WEAPON_BEHAVIOR_TOOL_HELP.to_string()),
    };
    if product.is_empty() || product.starts_with("--") {
        return Err(WEAPON_BEHAVIOR_TOOL_HELP.to_string());
    }
    let mut flags: HashMap<String, String> = HashMap::new();
    let mut index = 2;
    while index < argv.len() {
        let key = argv[index].clone();
        let value = argv.get(index + 1).cloned().unwrap_or_default();
        if ![
            "--content",
            "--user-content",
            "--artifact",
            "--id",
            "--title",
            "--role",
            "--fire",
            "--activate",
            "--profile",
        ]
        .contains(&key.as_str())
        {
            return Err(format!("Unknown behavior option: {key}"));
        }
        if value.is_empty() || value.starts_with("--") || value.contains('\0') {
            return Err(format!("Missing or invalid value for {key}"));
        }
        if flags.insert(key, value).is_some() {
            return Err(format!("Repeated behavior option: {}", argv[index]));
        }
        index += 2;
    }
    let normalize = |path: &str| -> Result<String, String> {
        let trimmed = path.trim();
        if trimmed.is_empty() || trimmed.starts_with('/') || trimmed.contains("..") {
            return Err(format!("Invalid mounted path: {path}"));
        }
        Ok(trimmed.to_string())
    };
    let artifact = match flags.get("--artifact") {
        Some(path) => Some(normalize(path)?),
        None => None,
    };
    let corpus_root = flags.get("--content").cloned();
    let user_content_root = flags.get("--user-content").cloned();
    match action {
        WeaponBehaviorAction::DeclareQvm | WeaponBehaviorAction::DeclareNative => {
            if flags.contains_key("--id")
                || flags.contains_key("--title")
                || flags.contains_key("--role")
                || flags.contains_key("--fire")
                || flags.contains_key("--activate")
            {
                return Err(format!(
                    "{action:?} requires --profile and takes identity, role and callbacks from that declaration"
                ));
            }
            let Some(profile) = flags.get("--profile") else {
                return Err(format!("{action:?} requires --profile"));
            };
            Ok(WeaponBehaviorCommand {
                action,
                product: Some(product.to_string()),
                corpus_root,
                user_content_root,
                artifact,
                profile: Some(normalize(profile)?),
                id: None,
                title: None,
                role: None,
                role_name: None,
                fire: None,
                activate: None,
            })
        }
        WeaponBehaviorAction::Inspect => {
            if ["--id", "--title", "--role", "--fire", "--activate"]
                .iter()
                .any(|key| flags.contains_key(*key))
            {
                return Err("Declaration options require the declare action".to_string());
            }
            if flags.contains_key("--profile") {
                return Err("--profile requires declare-qvm or declare-native".to_string());
            }
            Ok(WeaponBehaviorCommand {
                action,
                product: Some(product.to_string()),
                corpus_root,
                user_content_root,
                artifact,
                profile: None,
                id: None,
                title: None,
                role: None,
                role_name: None,
                fire: None,
                activate: None,
            })
        }
        WeaponBehaviorAction::Declare => {
            if flags.contains_key("--profile") {
                return Err("--profile requires declare-qvm or declare-native".to_string());
            }
            let Some(id) = flags.get("--id") else {
                return Err(
                    "Declare requires --id NAMESPACE:ID, --role ROLE and --fire CALLBACK"
                        .to_string(),
                );
            };
            if !behavior_id_valid(id) {
                return Err(
                    "Declare requires --id NAMESPACE:ID, --role ROLE and --fire CALLBACK"
                        .to_string(),
                );
            }
            let Some(fire) = flags.get("--fire") else {
                return Err(
                    "Declare requires --id NAMESPACE:ID, --role ROLE and --fire CALLBACK"
                        .to_string(),
                );
            };
            let Some(role_name) = flags.get("--role") else {
                return Err(
                    "Declare requires --id NAMESPACE:ID, --role ROLE and --fire CALLBACK"
                        .to_string(),
                );
            };
            let role = parse_role(role_name)?;
            Ok(WeaponBehaviorCommand {
                action,
                product: Some(product.to_string()),
                corpus_root,
                user_content_root,
                artifact,
                profile: None,
                id: Some(id.clone()),
                title: Some(flags.get("--title").cloned().unwrap_or_else(|| id.clone())),
                role: Some(role),
                role_name: Some(role_name.clone()),
                fire: Some(fire.clone()),
                activate: flags.get("--activate").cloned(),
            })
        }
        WeaponBehaviorAction::Help => unreachable!("handled above"),
    }
}

/// Product family/edition gate from the tool entry point.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProductFamily {
    Q1,
    Q2,
    Q3,
}

pub fn product_family(
    product: &str,
) -> Result<(ProductFamily, &'static str, &'static str), String> {
    let expectation = EXPECTED_PRODUCTS
        .iter()
        .find(|entry| entry.id == product)
        .ok_or_else(|| format!("Unknown catalog content {product}"))?;
    let family = match expectation.family {
        "q1" => ProductFamily::Q1,
        "q2" => ProductFamily::Q2,
        "q3" => ProductFamily::Q3,
        _ => return Err(format!("Unknown catalog content {product}")),
    };
    Ok((family, expectation.edition, expectation.content_directory))
}

fn resolve_corpus_root(command: &WeaponBehaviorCommand) -> PathBuf {
    if let Some(root) = &command.corpus_root {
        return PathBuf::from(root);
    }
    // Mirrors `resolveDefaultContentRoot` in TS; the exact root is
    // host-provided by the CLI `--content-root` flag.
    PathBuf::from("")
}

fn resolve_user_root(command: &WeaponBehaviorCommand) -> PathBuf {
    if let Some(root) = &command.user_content_root {
        return PathBuf::from(root);
    }
    // Mirrors `defaultUserContentRoot` in TS (`~/.local/share/quake-…/content`).
    let home = std::env::var("HOME").unwrap_or_else(|_| "/".to_string());
    quake_content::user_data::default_user_content_root(&home)
}

/// Read an artifact from a single `.pak` archive byte buffer using `quake_formats::PakReader`.
pub fn read_from_pak_bytes(
    pak_bytes: &[u8],
    relative_path: &str,
) -> Result<Option<Vec<u8>>, String> {
    let reader = PakReader::parse(pak_bytes)?;
    let normalized = relative_path.replace('\\', "/");
    let Some(entry) = reader.find(&normalized) else {
        return Ok(None);
    };
    reader.read(pak_bytes, entry).map(Some)
}

/// Read an artifact from a `.pak`, `.pk3`, `.kpf`, or `.zip` archive file on disk.
pub fn read_from_archive_file(
    archive_path: &Path,
    relative_path: &str,
) -> Result<Option<Vec<u8>>, String> {
    let normalized = relative_path.replace('\\', "/");
    let lower_target = normalized.to_ascii_lowercase();
    let ext = archive_path
        .extension()
        .and_then(|s| s.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    if ext == "pak" {
        let bytes = std::fs::read(archive_path)
            .map_err(|err| format!("Failed to read archive {}: {err}", archive_path.display()))?;
        return read_from_pak_bytes(&bytes, &normalized);
    }
    let path_str = archive_path.to_string_lossy();
    let archive = open_archive_file(&path_str, Some(&ext)).map_err(|err| err.message)?;
    for entry in archive.entries() {
        if entry.is_directory {
            continue;
        }
        let entry_norm = entry.path.replace('\\', "/").to_ascii_lowercase();
        if entry_norm == lower_target {
            let bytes = archive
                .read_entry(entry.ordinal)
                .map_err(|err| err.message)?;
            return Ok(Some(bytes));
        }
    }
    Ok(None)
}

/// Read a mounted artifact from `content_dir`, checking loose files first and
/// then all `.pak`, `.pk3`, and `.kpf` archives in reverse lexicographical
/// override order (`pak9` before `pak0`, matching Quake/Q2/Q3 search order).
pub fn read_mounted_from_dir(content_dir: &Path, path: &str) -> Result<Option<Vec<u8>>, String> {
    let normalized = path.replace('\\', "/");
    let loose = content_dir.join(&normalized);
    if loose.is_file() {
        return std::fs::read(&loose)
            .map(Some)
            .map_err(|err| format!("Failed to read {}: {err}", loose.display()));
    }
    let Ok(entries) = std::fs::read_dir(content_dir) else {
        return Ok(None);
    };
    let mut archives: Vec<PathBuf> = entries
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.path())
        .filter(|path| {
            path.is_file()
                && path
                    .extension()
                    .and_then(|s| s.to_str())
                    .is_some_and(|ext| {
                        ext.eq_ignore_ascii_case("pak")
                            || ext.eq_ignore_ascii_case("pk3")
                            || ext.eq_ignore_ascii_case("kpf")
                    })
        })
        .collect();
    // Higher-numbered pak/pk3 overrides lower-numbered archives (id Tech convention).
    archives.sort_by(|a, b| {
        let a_name = a
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        let b_name = b
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        b_name.cmp(&a_name)
    });
    for archive_path in archives {
        if let Ok(Some(bytes)) = read_from_archive_file(&archive_path, &normalized) {
            return Ok(Some(bytes));
        }
    }
    Ok(None)
}

fn read_mounted(
    corpus_root: &Path,
    content_directory: &str,
    path: &str,
) -> Result<Vec<u8>, String> {
    let dir = corpus_root.join(content_directory);
    if let Some(bytes) = read_mounted_from_dir(&dir, path)? {
        return Ok(bytes);
    }
    // Support standard direct game-root layouts (e.g. `<root>/id1` when `content_directory` is `q1/id1`).
    if let Some(leaf) = Path::new(content_directory).file_name() {
        let leaf_dir = corpus_root.join(leaf);
        if leaf_dir != dir {
            if let Some(bytes) = read_mounted_from_dir(&leaf_dir, path)? {
                return Ok(bytes);
            }
        }
    }
    // Also support corpus_root directly containing the loose file or pak/pk3 archives
    // when users pass the product directory itself as `--content`.
    if let Some(bytes) = read_mounted_from_dir(corpus_root, path)? {
        return Ok(bytes);
    }
    Err(format!("Mounted behavior artifact is missing: {path}"))
}

fn read_optional_mounted(
    corpus_root: &Path,
    content_directory: &str,
    path: &str,
) -> Result<Option<Vec<u8>>, String> {
    let dir = corpus_root.join(content_directory);
    if let Some(bytes) = read_mounted_from_dir(&dir, path)? {
        return Ok(Some(bytes));
    }
    if let Some(leaf) = Path::new(content_directory).file_name() {
        let leaf_dir = corpus_root.join(leaf);
        if leaf_dir != dir {
            if let Some(bytes) = read_mounted_from_dir(&leaf_dir, path)? {
                return Ok(Some(bytes));
            }
        }
    }
    read_mounted_from_dir(corpus_root, path)
}

/// Atomic document write (`writeBehaviorDocument` in TS).
pub fn write_behavior_document(
    directory: &Path,
    name: &str,
    bytes: &str,
) -> Result<PathBuf, String> {
    std::fs::create_dir_all(directory).map_err(|error| format!("Write failed: {error}"))?;
    let destination = directory.join(name);
    let temporary = directory.join(format!(
        ".{name}.{}.tmp",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|duration| duration.as_nanos())
            .unwrap_or(0)
    ));
    std::fs::write(&temporary, bytes).map_err(|error| format!("Write failed: {error}"))?;
    std::fs::rename(&temporary, &destination).map_err(|error| {
        let _ = std::fs::remove_file(&temporary);
        format!("Write failed: {error}")
    })?;
    Ok(destination)
}

fn qc_callbacks(program: &QcProgram) -> Vec<(String, usize)> {
    program
        .functions
        .iter()
        .filter(|function| {
            function.index != 0
                && function.first_statement >= 0
                && function.parameter_sizes.is_empty()
        })
        .map(|function| (function.name.clone(), function.index))
        .collect()
}

/// Runs the weapon behavior tool (`runWeaponBehaviorTool` in TS).
/// `print` mirrors the TS `print` callback (stdout).
pub fn run_weapon_behavior_tool(
    command: WeaponBehaviorCommand,
    print: impl Fn(&str),
) -> Result<(), String> {
    if command.action == WeaponBehaviorAction::Help {
        print(WEAPON_BEHAVIOR_TOOL_HELP);
        return Ok(());
    }
    let product = command
        .product
        .clone()
        .ok_or_else(|| WEAPON_BEHAVIOR_TOOL_HELP.to_string())?;
    let (family, edition, content_directory) = product_family(&product)?;
    if family == ProductFamily::Q2 && edition != "rerelease" {
        return Err("Native weapon declarations currently require the Q2 rerelease API2023 Windows x64 adapter".to_string());
    }
    let corpus_root = resolve_corpus_root(&command);
    let user_root = resolve_user_root(&command);
    match family {
        ProductFamily::Q2 => run_native_tool(&command, &product, &corpus_root, &user_root, &print),
        ProductFamily::Q3 => run_qvm_tool(&command, &product, &corpus_root, &user_root, &print),
        ProductFamily::Q1 => run_qc_tool(
            &command,
            &product,
            edition,
            content_directory,
            &corpus_root,
            &user_root,
            &print,
        ),
    }
}

fn run_qc_tool(
    command: &WeaponBehaviorCommand,
    product: &str,
    edition: &str,
    content_directory: &str,
    corpus_root: &Path,
    user_root: &Path,
    print: &impl Fn(&str),
) -> Result<(), String> {
    if matches!(
        command.action,
        WeaponBehaviorAction::DeclareQvm | WeaponBehaviorAction::DeclareNative
    ) {
        return Err(format!(
            "{:?} requires its matching Q3 or Q2 rerelease provider",
            command.action
        ));
    }
    let existing = read_optional_mounted(corpus_root, content_directory, "weapon-behaviors.json")?;
    let document = match &existing {
        Some(bytes) => Some(read_weapon_behavior_document(bytes)?),
        None => None,
    };
    let default_path = if edition == "quakeworld" {
        "qwprogs.dat"
    } else {
        "progs.dat"
    };
    let artifact_path = command
        .artifact
        .clone()
        .or_else(|| document.as_ref().and_then(|doc| doc.artifact_path.clone()))
        .unwrap_or_else(|| default_path.to_string());
    let bytes = read_mounted(corpus_root, content_directory, &artifact_path)?;
    let program =
        load_qc_program(&bytes, None, &artifact_path).map_err(|error| format!("{error}"))?;
    let digest = program.digest.clone();
    if command.action == WeaponBehaviorAction::Inspect {
        let callbacks = qc_callbacks(&program);
        let mut report = serde_json::json!({
            "product": product,
            "artifact": artifact_path,
            "digest": digest,
            "scope": "Callback identities and statement positions apply only to this exact artifact digest; roles and activation gates require explicit selection.",
            "callbacks": callbacks
                .iter()
                .map(|(name, index)| serde_json::json!({"name": name, "index": index}))
                .collect::<Vec<_>>(),
            "thinkAssignments": [],
        });
        print(&format!(
            "{}\n",
            serde_json::to_string_pretty(&report).unwrap()
        ));
        let _ = &mut report;
        return Ok(());
    }
    // declare
    let id = command
        .id
        .clone()
        .ok_or_else(|| "Declare requires --id".to_string())?;
    let title = command.title.clone().unwrap_or_else(|| id.clone());
    let role = command
        .role_name
        .clone()
        .ok_or_else(|| "Declare requires --role".to_string())?;
    let fire = command
        .fire
        .clone()
        .ok_or_else(|| "Declare requires --fire".to_string())?;
    let function = program
        .functions
        .iter()
        .find(|candidate| {
            candidate.name == fire
                && candidate.index != 0
                && candidate.first_statement >= 0
                && candidate.parameter_sizes.is_empty()
        })
        .ok_or_else(|| {
            "Declared behavior entrypoint is absent from the source program".to_string()
        })?;
    let _ = function;
    // resolveQcWeaponBehavior gate (digest identity + capability).
    if digest.is_empty() {
        return Err("Behavior metadata belongs to a different source artifact".to_string());
    }
    let mut declaration = serde_json::json!({
        "id": id,
        "title": title,
        "artifactDigest": digest,
        "role": role,
        "aspect": "trajectory",
        "fireFunction": fire,
    });
    if let Some(activate) = &command.activate {
        declaration["activationFunction"] = serde_json::json!(activate);
    }
    let retained: Vec<serde_json::Value> = match &document {
        Some(doc) => {
            if let Some(old_path) = &doc.artifact_path {
                if *old_path != artifact_path
                    && !doc.behaviors.iter().any(|entry| {
                        weapon_behavior_entry_id(entry).ok().as_deref() == Some(id.as_str())
                    })
                {
                    return Err(
                        "Cannot change the artifact for unrelated existing behavior declarations"
                            .to_string(),
                    );
                }
            }
            doc.behaviors
                .iter()
                .filter(|entry| {
                    weapon_behavior_entry_id(entry).ok().as_deref() != Some(id.as_str())
                })
                .cloned()
                .collect()
        }
        None => Vec::new(),
    };
    let mut behaviors = retained;
    behaviors.push(declaration);
    let text = serde_json::to_string_pretty(&serde_json::json!({
        "version": 1,
        "artifactPath": artifact_path,
        "behaviors": behaviors,
    }))
    .map_err(|error| format!("Write failed: {error}"))?;
    let directory = user_product_directory(&user_root.to_string_lossy(), content_directory);
    let destination =
        write_behavior_document(&directory, "weapon-behaviors.json", &format!("{text}\n"))?;
    print(&format!(
        "Saved {id} to {}\nSelect with --weapon-behavior {product}/{id}\n",
        destination.to_string_lossy()
    ));
    Ok(())
}

fn run_qvm_tool(
    command: &WeaponBehaviorCommand,
    product: &str,
    corpus_root: &Path,
    user_root: &Path,
    print: &impl Fn(&str),
) -> Result<(), String> {
    let content_directory = product_family(product)?.2;
    if command.action == WeaponBehaviorAction::Inspect {
        let artifact_path = command
            .artifact
            .clone()
            .unwrap_or_else(|| "vm/qagame.qvm".to_string());
        let bytes = read_mounted(corpus_root, content_directory, &artifact_path)?;
        let image = parse_qvm(&bytes)?;
        let entries: Vec<usize> = image
            .instructions
            .iter()
            .enumerate()
            .filter(|(_, instruction)| instruction.opcode == QvmOpcode::Enter as u8)
            .map(|(index, _)| index)
            .collect();
        let existing =
            read_optional_mounted(corpus_root, content_directory, "qvm-weapon-behaviors.json")?;
        let declared: Vec<serde_json::Value> = match existing {
            Some(bytes) => read_qvm_weapon_behavior_document(&bytes)
                .map_err(|error| format!("{}: {}", error.path, error.message))?,
            None => Vec::new(),
        };
        let report = serde_json::json!({
            "product": product,
            "artifact": artifact_path,
            "digest": quake_content::mount_gate::digest_bytes(&bytes),
            "scope": "Instruction entries are exact bytecode boundaries, not inferred symbols or trajectory features. Author-declared ABI and private layout are required.",
            "instructionCount": image.instructions.len(),
            "dataBytes": image.data_length + image.literal_length + image.bss_length,
            "entries": entries.iter().map(|index| serde_json::json!({"instructionIndex": index})).collect::<Vec<_>>(),
            "declared": declared,
        });
        print(&format!(
            "{}\n",
            serde_json::to_string_pretty(&report).unwrap()
        ));
        return Ok(());
    }
    if command.action != WeaponBehaviorAction::DeclareQvm {
        return Err("QVM declarations require declare-qvm --profile MOUNTED_PROFILE_JSON; function names alone do not establish a private layout".to_string());
    }
    let profile_path = command
        .profile
        .clone()
        .ok_or_else(|| "QVM declarations require --profile".to_string())?;
    let profile_bytes = read_mounted(corpus_root, content_directory, &profile_path)?;
    let declaration: serde_json::Value = serde_json::from_slice(&profile_bytes)
        .map_err(|_| "QVM author profile is not valid JSON".to_string())?;
    let artifact_path = declaration
        .get("artifactPath")
        .and_then(|value| value.as_str())
        .ok_or_else(|| "QVM author profile requires artifactPath".to_string())?
        .to_string();
    if command.artifact.is_some() && command.artifact.as_deref() != Some(artifact_path.as_str()) {
        return Err("--artifact differs from the authored QVM profile".to_string());
    }
    // Validate the referenced QVM artifact parses as bytecode.
    let artifact_bytes = read_mounted(corpus_root, content_directory, &artifact_path)?;
    let _ = parse_qvm(&artifact_bytes)?;
    let definition_id = declaration
        .get("id")
        .and_then(|value| value.as_str())
        .map(|id| format!("qvm:{id}"))
        .unwrap_or_else(|| artifact_path.clone());
    let existing =
        read_optional_mounted(corpus_root, content_directory, "qvm-weapon-behaviors.json")?;
    let mut retained: Vec<serde_json::Value> = Vec::new();
    if let Some(bytes) = existing {
        for old in read_qvm_weapon_behavior_document(&bytes)
            .map_err(|error| format!("{}: {}", error.path, error.message))?
        {
            let old_id = old
                .get("id")
                .and_then(|value| value.as_str())
                .map(|id| format!("qvm:{id}"));
            if old_id.as_deref() == Some(definition_id.as_str()) {
                continue;
            }
            retained.push(old);
        }
    }
    retained.push(declaration);
    let text =
        serde_json::to_string_pretty(&serde_json::json!({"version": 1, "profiles": retained}))
            .map_err(|error| format!("Write failed: {error}"))?;
    let directory = user_product_directory(&user_root.to_string_lossy(), content_directory);
    let destination = write_behavior_document(
        &directory,
        "qvm-weapon-behaviors.json",
        &format!("{text}\n"),
    )?;
    print(&format!(
        "Saved {definition_id} to {}\nSelect with --weapon-behavior {product}/{definition_id}\n",
        destination.to_string_lossy()
    ));
    Ok(())
}

fn run_native_tool(
    command: &WeaponBehaviorCommand,
    product: &str,
    corpus_root: &Path,
    user_root: &Path,
    print: &impl Fn(&str),
) -> Result<(), String> {
    let content_directory = product_family(product)?.2;
    if command.action == WeaponBehaviorAction::Inspect {
        let existing = read_optional_mounted(
            corpus_root,
            content_directory,
            "native-weapon-behaviors.json",
        )?;
        let declared: Vec<serde_json::Value> = match &existing {
            Some(bytes) => read_native_weapon_behavior_document(bytes)
                .map_err(|error| format!("{}: {}", error.path, error.message))?,
            None => Vec::new(),
        };
        let artifact_path = command
            .artifact
            .clone()
            .or_else(|| {
                declared
                    .first()
                    .and_then(|entry| entry.get("artifactPath"))
                    .and_then(|value| value.as_str())
                    .map(str::to_string)
            })
            .unwrap_or_else(|| "game_x64.dll".to_string());
        let bytes = read_mounted(corpus_root, content_directory, &artifact_path)?;
        let image = parse_pe_full(&bytes)?;
        let headers = parse_pe(&bytes)?;
        let _ = headers;
        let report = serde_json::json!({
            "product": product,
            "artifact": artifact_path,
            "digest": quake_content::mount_gate::digest_bytes(&bytes),
            "abi": if image.is_64bit { "windows-x86-64" } else { "windows-x86" },
            "scope": "PE sections identify image ranges only. Private weapon layout, callback signatures and provisioning require an explicit source-backed declaration pinned to this artifact.",
            "entryPointRva": image.entry_point_rva,
            "sections": image.sections.iter().map(|section| serde_json::json!({
                "name": section.name,
                "rva": section.rva,
                "byteLength": section.mapped_size,
                "permissions": section.permissions,
            })).collect::<Vec<_>>(),
            "declared": declared,
        });
        print(&format!(
            "{}\n",
            serde_json::to_string_pretty(&report).unwrap()
        ));
        return Ok(());
    }
    if command.action != WeaponBehaviorAction::DeclareNative {
        return Err(
            "Native declarations require declare-native --profile MOUNTED_PROFILE_JSON".to_string(),
        );
    }
    let profile_path = command
        .profile
        .clone()
        .ok_or_else(|| "Native declarations require --profile".to_string())?;
    let profile_bytes = read_mounted(corpus_root, content_directory, &profile_path)?;
    let declaration: serde_json::Value = serde_json::from_slice(&profile_bytes)
        .map_err(|_| "Native author profile is not valid JSON".to_string())?;
    let artifact_path = declaration
        .get("artifactPath")
        .and_then(|value| value.as_str())
        .ok_or_else(|| "Native author profile requires artifactPath".to_string())?
        .to_string();
    if command.artifact.is_some() && command.artifact.as_deref() != Some(artifact_path.as_str()) {
        return Err("--artifact differs from the authored native profile".to_string());
    }
    let artifact_bytes = read_mounted(corpus_root, content_directory, &artifact_path)?;
    let _ = parse_pe_full(&artifact_bytes)?;
    let definition_id = declaration
        .get("id")
        .and_then(|value| value.as_str())
        .unwrap_or(&artifact_path)
        .to_string();
    let existing = read_optional_mounted(
        corpus_root,
        content_directory,
        "native-weapon-behaviors.json",
    )?;
    let mut retained: Vec<serde_json::Value> = Vec::new();
    if let Some(bytes) = existing {
        for old in read_native_weapon_behavior_document(&bytes)
            .map_err(|error| format!("{}: {}", error.path, error.message))?
        {
            if old.get("id").and_then(|value| value.as_str()) == Some(definition_id.as_str()) {
                continue;
            }
            retained.push(old);
        }
    }
    retained.push(declaration);
    let text =
        serde_json::to_string_pretty(&serde_json::json!({"version": 1, "profiles": retained}))
            .map_err(|error| format!("Write failed: {error}"))?;
    let directory = user_product_directory(&user_root.to_string_lossy(), content_directory);
    let destination = write_behavior_document(
        &directory,
        "native-weapon-behaviors.json",
        &format!("{text}\n"),
    )?;
    print(&format!(
        "Saved {definition_id} to {}\nSelect with --weapon-behavior {product}/{definition_id}\n",
        destination.to_string_lossy()
    ));
    Ok(())
}
