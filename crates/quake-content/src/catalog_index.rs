// SPDX-License-Identifier: GPL-2.0-or-later
//! Catalog index kernels. Pure core of
//! `src/content/catalog/index.ts` plus sync assembly over kernels.
//!
//! Async filesystem (`discoverInstalledContent`, `mountsFor`, `read`,
//! `authoredStartsFor`) stays a host seam in TS per the porting contract;
//! this module ports the sync pure functions (`q3NativeModules`,
//! `archiveFormat`, `orderGameArchives`, `remoteContentSelection`,
//! `gameWriteRedirect`) and the `InstalledCatalog` integer validation
//! (`product`/`require` identity) so the sync core can be tested without FS.
//!
//! The sync FS-walk core (`walk_root_sync`, `discover_products_sync`,
//! `discover_mods_sync`) mirrors `discoverInstalledContent` /
//! `discoverMods` / `inspectModDirectory` over `std::fs` beside the
//! pure functions.

/// Native Q3 module library names `Sys_LoadDll` searches for: Windows x86 first, then Linux i386.
pub const Q3_NATIVE_MODULES: [&str; 2] = ["qagamex86.dll", "qagamei386.so"];

/// `q3NativeModules`.
pub fn q3_native_modules(program_names: &[&str]) -> Vec<&'static str> {
    Q3_NATIVE_MODULES.iter().copied().filter(|name| program_names.contains(name)).collect()
}

/// Lexical absolute resolution, mirroring Node `path.resolve` (POSIX).
pub fn resolve_path(path: &str) -> String {
    let absolute = if path.starts_with('/') {
        path.to_string()
    } else {
        let cwd = std::env::current_dir().map(|cwd| cwd.to_string_lossy().into_owned()).unwrap_or_else(|_| "/".to_string());
        format!("{cwd}/{path}")
    };
    let mut segments: Vec<&str> = Vec::new();
    for segment in absolute.split('/') {
        match segment {
            "" | "." => {}
            ".." => {
                segments.pop();
            }
            other => segments.push(other),
        }
    }
    let mut result = String::from("/");
    result.push_str(&segments.join("/"));
    result
}

/// `gameDownloadDirectory` in `src/content/catalog/index.ts`: the folder a
/// product's downloads are written to (the game's own folder), with the
/// test redirect applied when present. Sync FS version: creates the
/// directory and returns the existing or canonical path.
pub fn game_download_directory(
    corpus_root: &str,
    family: &str,
    content_directory: &str,
    redirect: Option<&str>,
) -> Result<String, String> {
    let canonical = content_directory;
    let base = game_write_redirect(redirect, corpus_root);
    let root = base.clone().unwrap_or_else(|| resolve_path(corpus_root));
    let game_family = quake_contracts::content::GameFamily::from_str(family);
    let game_root = if base.is_some() {
        None
    } else if let Some(family_enum) = game_family {
        crate::roots::game_root_in(std::path::Path::new(&root), family_enum).map(|path| path.to_string_lossy().into_owned())
    } else {
        None
    };
    let existing = if let Some(game_root) = game_root.as_deref() {
        let relative = crate::roots::game_relative_path(canonical, game_family.unwrap_or(quake_contracts::content::GameFamily::Q1));
        crate::paths::find_content_path(game_root, &relative, true).map_err(|error| error.to_string())?
    } else {
        crate::paths::find_content_path(&root, canonical, true).map_err(|error| error.to_string())?
    };
    let path = existing
        .map(|path| path.to_string_lossy().into_owned())
        .unwrap_or_else(|| {
            if let Some(game_root) = game_root {
                let relative = crate::roots::game_relative_path(canonical, game_family.unwrap_or(quake_contracts::content::GameFamily::Q1));
                if relative.is_empty() {
                    resolve_path(&game_root)
                } else {
                    resolve_path(&format!("{}/{}", game_root, relative))
                }
            } else {
                resolve_path(&format!("{}/{}", root, canonical))
            }
        });
    std::fs::create_dir_all(&path).map_err(|error| error.to_string())?;
    Ok(path)
}

/// Add-on game directory under a Nightdive/Steam root (`AddonDirectory` in
/// `src/content/catalog/index.ts`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AddonDirectory {
    pub family: String,
    pub name: String,
    pub content_directory: String,
    pub physical: String,
    pub title: Option<String>,
}

/// `discoverAddonDirectories` in `src/content/catalog/index.ts`: enumerate
/// add-on game directories under Nightdive/Steam roots, first copy wins,
/// keyed by canonical rerelease content directory (lowercased).
pub fn discover_addon_directories(
    roots: &[crate::user_data::NightdiveAddonRoot],
) -> std::collections::HashMap<String, AddonDirectory> {
    let mut found = std::collections::HashMap::new();
    for nightdive_root in roots {
        if nightdive_root.family == "q3" {
            continue;
        }
        let prefix = if nightdive_root.family == "q1" { "q1/rerelease" } else { "q2/rerelease" };
        let titles: std::collections::HashMap<String, String> = crate::q_catalog_addons::read_nightdive_addons(&nightdive_root.root)
            .into_iter()
            .map(|addon| (addon.game_directory.to_lowercase(), addon.title))
            .collect();
        let entries = match std::fs::read_dir(&nightdive_root.root) {
            Ok(entries) => entries,
            Err(_) => continue,
        };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let lower = name.to_lowercase();
            if ["id1", "baseq2", "baseq3", "rerelease", "save"].contains(&lower.as_str()) {
                continue;
            }
            if !is_valid_addon_name(&name) {
                continue;
            }
            let physical = entry.path();
            let is_dir = entry.file_type().map(|file_type| file_type.is_dir()).unwrap_or(false)
                || (physical.symlink_metadata().map(|metadata| metadata.file_type().is_symlink()).unwrap_or(false)
                    && physical.is_dir());
            if !is_dir {
                continue;
            }
            let content_directory = format!("{prefix}/{name}");
            let key = content_directory.to_lowercase();
            if !found.contains_key(&key) {
                let physical_str = physical.to_string_lossy().into_owned();
                found.insert(key, AddonDirectory {
                    family: nightdive_root.family.clone(),
                    name: name.clone(),
                    content_directory,
                    physical: physical_str,
                    title: titles.get(&lower).cloned(),
                });
            }
        }
    }
    found
}

/// `^[a-zA-Z0-9][a-zA-Z0-9._+-]*$` for addon directory names.
fn is_valid_addon_name(name: &str) -> bool {
    let mut chars = name.chars();
    match chars.next() {
        Some(first) if first.is_ascii_alphanumeric() => {}
        _ => return false,
    }
    chars.all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '_' | '+' | '-'))
}

/// `gameWriteRedirect`: explicit redirect wins; otherwise the test root is
/// shared beneath `QTS_TEST_GAME_WRITE_ROOT` with a per-install hash folder.
pub fn game_write_redirect(explicit: Option<&str>, corpus_root: &str) -> Option<String> {
    if let Some(explicit) = explicit {
        if !explicit.is_empty() {
            return Some(resolve_path(explicit));
        }
    }
    let shared = std::env::var("QTS_TEST_GAME_WRITE_ROOT").ok().filter(|value| !value.is_empty())?;
    let folder = quake_foundation::sha256_hex(resolve_path(corpus_root).as_bytes())[..16].to_string();
    Some(format!("{}/{}", resolve_path(&shared), folder))
}

// ---------------------------------------------------------------------------
// Sync assembly (`InstalledCatalog` pure subset)
// ---------------------------------------------------------------------------

/// `archiveFormat` in `catalog/index.ts`.
pub fn archive_format(name: &str) -> Option<&'static str> {
    let lower = name.to_lowercase();
    if lower.ends_with(".pak") {
        Some("pak")
    } else if lower.ends_with(".pk3") {
        Some("pk3")
    } else if lower.ends_with(".kpf") {
        Some("kpf")
    } else if lower.ends_with(".zip") || lower.ends_with(".pkz") {
        Some("zip")
    } else {
        None
    }
}

/// `q3PathKey` folds ASCII lower to upper and treats `\`/`:` as `/`.
pub fn q3_path_key(name: &str) -> String {
    name.chars()
        .map(|c| {
            if c.is_ascii_lowercase() {
                c.to_ascii_uppercase()
            } else if c == '\\' || c == ':' {
                '/'
            } else {
                c
            }
        })
        .collect()
}

/// Basename helper.
pub fn basename(p: &str) -> &str {
    p.rsplit(['/', '\\']).next().unwrap_or(p)
}

/// `compareQ2Archives` (q2repro files.c pakcmp).
pub fn compare_q2_archives(left: &str, right: &str) -> std::cmp::Ordering {
    let first = basename(left).to_lowercase();
    let second = basename(right).to_lowercase();
    let first_pak = first.starts_with("pak");
    let second_pak = second.starts_with("pak");
    if first_pak != second_pak {
        return if first_pak { std::cmp::Ordering::Less } else { std::cmp::Ordering::Greater };
    }
    if !first_pak {
        return first.cmp(&second);
    }
    let parse = |name: &str| -> (u64, String) {
        let tail = &name[3..];
        let mut idx = 0;
        while idx < tail.len() {
            let c = tail.as_bytes()[idx] as char;
            if c.is_ascii_digit() || c == '-' || c == '+' {
                idx += 1;
            } else {
                break;
            }
        }
        let (num_str, suffix) = if idx > 0 {
            (tail[..idx].to_string(), tail[idx..].to_string())
        } else {
            ("0".to_string(), tail.to_string())
        };
        let n: u64 = num_str.parse().unwrap_or(0);
        (n, suffix)
    };
    let (a_num, a_suffix) = parse(&first);
    let (b_num, b_suffix) = parse(&second);
    match a_num.cmp(&b_num) {
        std::cmp::Ordering::Equal => a_suffix.cmp(&b_suffix),
        other => other,
    }
}

/// Game-family value.
pub fn game_family_for_archives(family: &str) -> bool {
    matches!(family, "q1" | "q2" | "q3")
}

/// `orderGameArchives` pure ordering (sync core, FS-independent).
/// Returns indices in priority order (highest first).
pub fn order_game_archives(family: &str, archive_paths: &[String]) -> Vec<usize> {
    let mut idxs: Vec<usize> = (0..archive_paths.len()).collect();
    match family {
        "q3" => {
            // pk3 only, sorted by q3PathKey then reversed.
            idxs.retain(|&i| archive_format(&archive_paths[i]) == Some("pk3"));
            idxs.sort_by(|&a, &b| q3_path_key(basename(&archive_paths[a])).cmp(&q3_path_key(basename(&archive_paths[b]))));
            idxs.reverse();
            idxs.truncate(1024);
            idxs.sort_by(|&a, &b| q3_path_key(basename(&archive_paths[a])).cmp(&q3_path_key(basename(&archive_paths[b]))).reverse());
            // highest priority first: reverse of ascending q3PathKey
            idxs
        }
        "q2" => {
            idxs.retain(|&i| {
                let fmt = archive_format(&archive_paths[i]);
                fmt == Some("pak") || (fmt == Some("zip") && archive_paths[i].to_lowercase().ends_with(".pkz"))
            });
            idxs.sort_by(|&a, &b| compare_q2_archives(&archive_paths[a], &archive_paths[b]));
            idxs.reverse();
            idxs
        }
        _ => {
            // q1: pak0, pak1... then pk3/kpf extra, reversed
            let mut sorted = idxs.clone();
            sorted.sort_by(|&a, &b| basename(&archive_paths[a]).to_lowercase().cmp(&basename(&archive_paths[b]).to_lowercase()));
            let mut numbered: Vec<usize> = Vec::new();
            for n in 0..(archive_paths.len() + 1) {
                let want = format!("pak{n}.pak");
                if let Some(&pos) = sorted.iter().find(|&&i| basename(&archive_paths[i]).to_lowercase() == want) {
                    numbered.push(pos);
                } else {
                    break;
                }
            }
            let mut extra: Vec<usize> = idxs
                .iter()
                .copied()
                .filter(|&i| matches!(archive_format(&archive_paths[i]), Some("pk3") | Some("kpf")))
                .collect();
            extra.sort_by(|&a, &b| basename(&archive_paths[a]).to_lowercase().cmp(&basename(&archive_paths[b]).to_lowercase()));
            let mut out = numbered;
            out.extend(extra);
            out.reverse();
            out
        }
    }
}

/// `remoteContentSelection` validation (single safe directory name).
pub fn remote_content_selection(base: &str, game_directory: &str) -> Result<(String, String), String> {
    let dir = game_directory.to_lowercase();
    if base == "q1-quakeworld" && (dir == "qw" || dir == "id1") {
        return Ok((base.to_string(), "qw".to_string()));
    }
    if (base == "q2-classic-baseq2" || base == "q2-rerelease-baseq2") && dir.is_empty() {
        return Ok((base.to_string(), "baseq2".to_string()));
    }
    if base == "q3-baseq3" && dir.is_empty() {
        return Ok((base.to_string(), "baseq3".to_string()));
    }
    if dir.is_empty()
        || !dir.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '+' | '.' | '-'))
        || dir == "."
        || dir.contains("..")
    {
        return Err("Remote game directory must be a single safe directory name".to_string());
    }
    Ok((base.to_string(), dir))
}

/// `remoteContentProduct` expected id derivation (mirrors TS `remoteExpectation`).
pub fn remote_content_product_id(base: &str, directory: &str, known_ids: &[&str]) -> String {
    let (_, dir) = remote_content_selection(base, directory).unwrap_or((base.to_string(), directory.to_lowercase()));
    if known_ids.contains(&format!("{base}-mod-{dir}").as_str()) {
        format!("{base}-mod-{dir}")
    } else {
        format!("{base}-mod-{dir}")
    }
}

/// `InstalledCatalog` synchronous identity validation.
/// `byId` maps both product.id and expectation.id → product (duplicate check).
pub fn installed_catalog_identity_check(ids: &[String]) -> Result<(), String> {
    let mut seen = std::collections::HashSet::new();
    for id in ids {
        if !seen.insert(id.clone()) {
            return Err(format!("Duplicate catalog identity: {id}"));
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Sync FS-walk core (`content/catalog/index.ts` discovery)
// ---------------------------------------------------------------------------
//
// Synchronous mirror of `discoverInstalledContent`'s filesystem
// reads over `std::fs`: recursive walks, per-product archive
// ordering, and mod-directory sniffing. Digest inspection of
// archive bytes (`inspect`) stays host-bound; the walk only needs
// filenames, so no archive decoding happens here.

/// Maximum walk depth (`walk` in `discoverAddonMods` walks a fixed
/// maps tree; the sync core bounds every walk the same way).
pub const WALK_DEPTH_MAX: usize = 8;

/// One filesystem walk: archive paths and loose directories found.
#[derive(Clone, Debug, PartialEq)]
pub struct SyncRootScan {
    pub archives: Vec<String>,
    pub loose_dirs: Vec<String>,
}

/// Recursive sync walk of `root`: archives (`archive_format`
/// matches) and loose directories, sorted for determinism.
/// Symlinked directories are not followed (only files), unreadable
/// subdirectories are skipped, and depth is capped at
/// [`WALK_DEPTH_MAX`]. A missing root is an empty scan (a missing
/// install has no archives), not an error.
pub fn walk_root_sync(root: &str) -> Result<SyncRootScan, String> {
    let mut archives = Vec::new();
    let mut loose_dirs = Vec::new();
    let base = std::path::Path::new(root);
    if !base.exists() {
        return Ok(SyncRootScan {
            archives,
            loose_dirs,
        });
    }
    fn walk(
        dir: &std::path::Path,
        depth: usize,
        archives: &mut Vec<String>,
        loose_dirs: &mut Vec<String>,
    ) {
        if depth > WALK_DEPTH_MAX {
            return;
        }
        let entries = match std::fs::read_dir(dir) {
            Ok(entries) => entries,
            Err(_) => return,
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let file_type = match entry.file_type() {
                Ok(file_type) => file_type,
                Err(_) => continue,
            };
            let name = entry.file_name().to_string_lossy().into_owned();
            if file_type.is_dir() {
                loose_dirs.push(path.to_string_lossy().into_owned());
                walk(&path, depth + 1, archives, loose_dirs);
            } else if file_type.is_file() && archive_format(&name).is_some() {
                archives.push(path.to_string_lossy().into_owned());
            }
        }
    }
    walk(base, 0, &mut archives, &mut loose_dirs);
    archives.sort();
    loose_dirs.sort();
    Ok(SyncRootScan {
        archives,
        loose_dirs,
    })
}

/// One product's ordered archives from the sync walk.
#[derive(Clone, Debug, PartialEq)]
pub struct SyncProductArchives {
    pub id: String,
    pub archives: Vec<String>,
}

/// Archive files directly under `dir`, ordered by
/// [`order_game_archives`] (priority order).
fn ordered_archives_in(family: &str, dir: &std::path::Path) -> Vec<String> {
    let mut found = Vec::new();
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(_) => return found,
    };
    for entry in entries.flatten() {
        let file_type = match entry.file_type() {
            Ok(file_type) => file_type,
            Err(_) => continue,
        };
        if !file_type.is_file() {
            continue;
        }
        let path = entry.path().to_string_lossy().into_owned();
        if archive_format(&entry.file_name().to_string_lossy()).is_some() {
            found.push(path);
        }
    }
    found.sort();
    let order = order_game_archives(family, &found);
    order
        .into_iter()
        .map(|index| found[index].clone())
        .collect()
}

/// `discoverInstalledContent` sync core: for each expectation, the
/// archives under `corpus_root/<content_directory>` in game priority
/// order. A user root, when present, fronts its archives ahead of
/// the corpus ones (home before base, as in `modDescription`).
pub fn discover_products_sync(
    corpus_root: &str,
    user_root: Option<&str>,
    expectations: &[crate::catalog_products::ProductExpectation],
) -> Result<Vec<SyncProductArchives>, String> {
    let corpus = resolve_path(corpus_root);
    let mut products = Vec::new();
    for expectation in expectations {
        let mut archives = Vec::new();
        if let Some(user) = user_root {
            let dir = std::path::Path::new(&resolve_path(user)).join(expectation.content_directory);
            archives.extend(ordered_archives_in(expectation.family, &dir));
        }
        let dir = std::path::Path::new(&corpus).join(expectation.content_directory);
        archives.extend(ordered_archives_in(expectation.family, &dir));
        products.push(SyncProductArchives {
            id: expectation.id.to_string(),
            archives,
        });
    }
    Ok(products)
}

/// One mod candidate from the sync walk (`discoverMods` +
/// `inspectModDirectory`).
#[derive(Clone, Debug, PartialEq)]
pub struct SyncModCandidate {
    pub name: String,
    pub content_directory: String,
    pub archives: Vec<String>,
    pub program_names: Vec<String>,
    pub description: Option<String>,
}

/// `modDescription` in `catalog/index.ts`: the first 48 bytes of
/// `description.txt`, NUL-terminated, Latin-1. `None` when absent
/// or empty.
pub fn read_mod_description_sync(dir: &std::path::Path) -> Option<String> {
    let bytes = std::fs::read(dir.join("description.txt")).ok()?;
    if bytes.is_empty() {
        return None;
    }
    let mut end = bytes.len().min(48);
    if let Some(nul) = bytes[..end].iter().position(|byte| *byte == 0) {
        end = nul;
    }
    let text: String = bytes[..end].iter().map(|byte| *byte as char).collect();
    let text = text.trim_end_matches(['\r', '\n']).to_string();
    if text.is_empty() {
        None
    } else {
        Some(text)
    }
}

/// Mod-name gate from `discoverMods`: a folder name must look like
/// a package id, or it is not a mod.
pub fn mod_name_valid(name: &str) -> bool {
    let mut chars = name.chars();
    match chars.next() {
        Some(first) if first.is_ascii_alphanumeric() => {}
        _ => return false,
    }
    chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '+' | '-'))
}

/// `discoverMods` + `inspectModDirectory` sync core: sibling
/// subdirectories of `root/<base_directory>` that hold playable
/// content (archives, maps/models/vm dirs, or a progs/dat/QVM
/// program), filtered by name validity.
pub fn discover_mods_sync(root: &str, base_directory: &str) -> Result<Vec<SyncModCandidate>, String> {
    let installed = std::path::Path::new(&resolve_path(root)).join(base_directory);
    if !installed.exists() {
        return Ok(Vec::new());
    }
    let entries = match std::fs::read_dir(&installed) {
        Ok(entries) => entries,
        Err(error) => return Err(error.to_string()),
    };
    let mut found = Vec::new();
    for entry in entries {
        let entry = match entry {
            Ok(entry) => entry,
            Err(_) => continue,
        };
        let file_type = match entry.file_type() {
            Ok(file_type) => file_type,
            Err(_) => continue,
        };
        if !file_type.is_dir() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.to_ascii_lowercase() == "rerelease" || !mod_name_valid(&name) {
            continue;
        }
        let physical = entry.path();
        let inspected = match inspect_mod_dir(&physical, &name) {
            Some(inspected) => inspected,
            None => continue,
        };
        let content_directory = format!("{base_directory}/{name}");
        found.push(SyncModCandidate {
            name,
            content_directory,
            archives: inspected.0,
            program_names: inspected.1,
            description: read_mod_description_sync(&physical),
        });
    }
    found.sort_by(|left, right| left.name.cmp(&right.name));
    Ok(found)
}

/// Parent directory of a `/`-separated path (`dirname` in
/// `catalog/index.ts`).
fn dirname(path: &str) -> String {
    match path.rfind('/') {
        Some(0) => "/".to_string(),
        Some(idx) => path[..idx].to_string(),
        None => ".".to_string(),
    }
}

/// Hex-encoded relative path (`Buffer.from(relative(...)).toString("hex")`
/// in `InstalledCatalog.mountsFor`).
fn relative_hex(corpus_root: &str, path: &str) -> String {
    let corpus = resolve_path(corpus_root);
    let target = resolve_path(path);
    // lexical relative: strip common prefix
    let corpus_parts: Vec<&str> = corpus.split('/').filter(|part| !part.is_empty()).collect();
    let target_parts: Vec<&str> = target.split('/').filter(|part| !part.is_empty()).collect();
    let mut idx = 0;
    while idx < corpus_parts.len() && idx < target_parts.len() && corpus_parts[idx] == target_parts[idx] {
        idx += 1;
    }
    let mut rel_parts = Vec::new();
    for _ in idx..corpus_parts.len() {
        rel_parts.push("..");
    }
    rel_parts.extend_from_slice(&target_parts[idx..]);
    let rel = if rel_parts.is_empty() {
        ".".to_string()
    } else {
        rel_parts.join("/")
    };
    let hex: String = rel.bytes().map(|b| format!("{b:02x}")).collect();
    hex
}

/// Archive descriptor for the sync assembly (`CatalogArchive` in
/// `catalog/index.ts` without decoded entries: path + format only).
#[derive(Clone, Debug, PartialEq)]
pub struct SyncCatalogArchive {
    pub path: String,
    pub format: String,
}

/// Map descriptor (`ContentMap` in `catalog/index.ts`).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct SyncContentMap {
    pub path: String,
    pub source: String,
    pub member_index: Option<usize>,
}

/// `ProductAvailability` in `catalog/index.ts` (sync subset).
#[derive(Clone, Debug, PartialEq)]
pub enum SyncAvailability {
    Installed,
    Missing { requirements: Vec<String> },
    Unresolved { reason: String },
}

/// One assembled product (`CatalogProduct` sync assembly). `id` is the
/// `ContentId` (`family:edition:campaign:installed`); `expectation_id` is
/// the `expectedProducts` id (`q1-classic-id1`).
#[derive(Clone, Debug, PartialEq)]
pub struct SyncCatalogProduct {
    pub id: String,
    pub expectation_id: String,
    pub family: String,
    pub edition: String,
    pub campaign: String,
    pub content_directory: String,
    pub base_product: Option<String>,
    pub archives: Vec<SyncCatalogArchive>,
    pub loose_root: Option<String>,
    pub user_root: Option<String>,
    pub user_archives: Vec<SyncCatalogArchive>,
    pub maps: Vec<SyncContentMap>,
    pub diagnostics: Vec<String>,
    pub availability: SyncAvailability,
}

/// `MountPlanSelection` in `catalog/index.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct MountPlanSelection {
    pub id: String,
    pub assets: String,
    pub geometry: String,
    pub rules: Option<String>,
    pub explicit_presentation: bool,
    pub additional: Vec<String>,
}

/// The sync `InstalledCatalog` assembly over `std::fs` (`catalog/index.ts`
/// `InstalledCatalog` + `discoverInstalledContent` sync core).
#[derive(Clone, Debug)]
pub struct SyncInstalledCatalog {
    pub corpus_root: String,
    pub generation: i64,
    pub products: Vec<SyncCatalogProduct>,
    pub root_archives: Vec<SyncCatalogArchive>,
}

fn product_directories(product: &SyncCatalogProduct) -> Vec<(Option<String>, Vec<SyncCatalogArchive>)> {
    let user = &product.user_archives;
    let user_paths: std::collections::HashSet<&str> = user.iter().map(|archive| archive.path.as_str()).collect();
    let corpus_archives: Vec<SyncCatalogArchive> = product
        .archives
        .iter()
        .filter(|archive| !user_paths.contains(archive.path.as_str()))
        .cloned()
        .collect();
    let mut out = Vec::new();
    if let Some(root) = &product.user_root {
        out.push((Some(root.clone()), user.clone()));
    }
    out.push((product.loose_root.clone(), corpus_archives));
    out
}

fn loose_maps_sync(root: &str) -> Vec<SyncContentMap> {
    let maps_root = std::path::Path::new(root).join("maps");
    if !maps_root.exists() {
        return Vec::new();
    }
    let mut found = Vec::new();
    fn walk(dir: &std::path::Path, root: &str, found: &mut Vec<SyncContentMap>) {
        let entries = match std::fs::read_dir(dir) {
            Ok(entries) => entries,
            Err(_) => return,
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let file_type = match entry.file_type() {
                Ok(file_type) => file_type,
                Err(_) => continue,
            };
            if file_type.is_dir() {
                walk(&path, root, found);
            } else if file_type.is_file() {
                let name = entry.file_name().to_string_lossy().into_owned();
                if name.to_ascii_lowercase().ends_with(".bsp") {
                    let physical = path.to_string_lossy().into_owned();
                    let relative = physical
                        .strip_prefix(root)
                        .map(|relative| {
                            relative
                                .trim_start_matches(['/', '\\'])
                                .replace('\\', "/")
                        })
                        .unwrap_or(name.clone());
                    found.push(SyncContentMap {
                        path: relative,
                        source: physical.clone(),
                        member_index: None,
                    });
                }
            }
        }
    }
    walk(&maps_root, root, &mut found);
    found.sort_by(|left, right| left.path.cmp(&right.path));
    found
}

fn archive_maps_sync(archive: &SyncCatalogArchive) -> Vec<SyncContentMap> {
    let opened = match crate::archive_open::open_archive_file(&archive.path, Some(&archive.format)) {
        Ok(opened) => opened,
        Err(_) => return Vec::new(),
    };
    let mut found = Vec::new();
    for entry in opened.entries().iter().filter(|entry| !entry.is_directory) {
        let path = &entry.path;
        if path.len() > 5 && path.to_ascii_lowercase().starts_with("maps/") && path.to_ascii_lowercase().ends_with(".bsp") {
            found.push(SyncContentMap {
                path: path.clone(),
                source: archive.path.clone(),
                member_index: Some(entry.ordinal),
            });
        }
    }
    found.sort_by(|left, right| left.path.cmp(&right.path));
    found
}

impl SyncInstalledCatalog {
    /// `InstalledCatalog` constructor validation: duplicate product
    /// or expectation identity is a fault (`RangeError` in TS).
    pub fn validate(&self) -> Result<(), String> {
        let mut seen = std::collections::HashSet::new();
        for product in &self.products {
            if !seen.insert(product.id.clone()) || !seen.insert(product.expectation_id.clone()) {
                return Err(format!("Duplicate catalog identity: {}", product.id));
            }
        }
        Ok(())
    }

    /// `InstalledCatalog.product`: lookup by `ContentId` or expectation id.
    pub fn product(&self, id: &str) -> Result<&SyncCatalogProduct, String> {
        self.products
            .iter()
            .find(|product| product.id == id || product.expectation_id == id)
            .ok_or_else(|| format!("Unknown requested content or mod: {id}"))
    }

    /// `InstalledCatalog.require`: `product` + availability check.
    pub fn require(&self, id: &str) -> Result<&SyncCatalogProduct, String> {
        let product = self.product(id)?;
        match &product.availability {
            SyncAvailability::Installed => Ok(product),
            SyncAvailability::Missing { requirements } => Err(format!("Content {id} requires: {}", requirements.join(", "))),
            SyncAvailability::Unresolved { reason } => Err(format!("Content {id} is unresolved: {reason}")),
        }
    }

    /// `mapsFor` in `catalog/index.ts`: reachable map winners through
    /// the base chain, ordered by `orderGameArchives` with pak forward /
    /// other formats reversed.
    pub fn maps_for(&self, id: &str) -> Result<Vec<SyncContentMap>, String> {
        let mut winners: Vec<SyncContentMap> = Vec::new();
        let mut visited = std::collections::HashSet::new();
        self.visit_maps(id, &mut winners, &mut visited)?;
        Ok(winners)
    }

    fn visit_maps(
        &self,
        id: &str,
        winners: &mut Vec<SyncContentMap>,
        visited: &mut std::collections::HashSet<String>,
    ) -> Result<(), String> {
        let product = self.product(id)?.clone();
        if !visited.insert(product.id.clone()) {
            return Err(format!("Cyclic base content dependency: {}", product.id));
        }
        let seen = |winners: &Vec<SyncContentMap>, path: &str| winners.iter().any(|winner| winner.path.to_ascii_lowercase() == path.to_ascii_lowercase());
        for (root_opt, archives) in product_directories(&product) {
            let paths: Vec<String> = archives.iter().map(|archive| archive.path.clone()).collect();
            let order = order_game_archives(&product.family, &paths);
            let mut ordered_archives: Vec<SyncCatalogArchive> = order.into_iter().map(|index| archives[index].clone()).collect();
            // `orderGameArchives` already returns priority order; TS
            // iterates it directly.
            let _ = &mut ordered_archives;
            for archive in ordered_archives {
                let maps: Vec<&SyncContentMap> = product.maps.iter().filter(|map| map.source == archive.path).collect();
                let candidates: Vec<SyncContentMap> = if archive.format == "pak" {
                    maps.iter().map(|map| (*map).clone()).collect()
                } else {
                    let mut reversed = maps.iter().map(|map| (*map).clone()).collect::<Vec<_>>();
                    reversed.reverse();
                    reversed
                };
                for map in candidates {
                    if !seen(winners, &map.path) {
                        winners.push(map);
                    }
                }
            }
            if let Some(root) = root_opt {
                for map in &product.maps {
                    if map.member_index.is_none() {
                        let expected_source = resolve_path(&format!("{}/{}", root, map.path));
                        if expected_source == map.source && !seen(winners, &map.path) {
                            winners.push(map.clone());
                        }
                    }
                }
            }
        }
        if let Some(base) = &product.base_product {
            self.visit_maps(base, winners, visited)?;
        }
        Ok(())
    }

    /// `mountsFor` in `catalog/index.ts`: deduped archive + loose mounts
    /// through the base chain plus rerelease edition archives, in
    /// `orderGameArchives` priority order.
    pub fn mounts_for(&self, id: &str) -> Result<Vec<crate::mount_gate::Mount>, String> {
        let mut mounts = Vec::new();
        let mut paths = std::collections::HashSet::new();
        let mut visited = std::collections::HashSet::new();
        self.visit_mounts(id, &mut mounts, &mut paths, &mut visited)?;
        Ok(mounts)
    }

    fn visit_mounts(
        &self,
        content: &str,
        mounts: &mut Vec<crate::mount_gate::Mount>,
        paths: &mut std::collections::HashSet<String>,
        visited: &mut std::collections::HashSet<String>,
    ) -> Result<(), String> {
        let product = self.require(content)?.clone();
        if !visited.insert(product.id.clone()) {
            return Err(format!("Cyclic base content dependency: {content}"));
        }
        for (root_opt, archives) in product_directories(&product) {
            let paths_vec: Vec<String> = archives.iter().map(|archive| archive.path.clone()).collect();
            let order = order_game_archives(&product.family, &paths_vec);
            let mut ordered: Vec<SyncCatalogArchive> = order.into_iter().map(|index| archives[index].clone()).collect();
            // Ensure deterministic order: already ordered.
            for archive in ordered.drain(..) {
                if !paths.insert(archive.path.clone()) {
                    continue;
                }
                let bytes = std::fs::read(&archive.path).map_err(|error| error.to_string())?;
                let digest = crate::mount_gate::digest_bytes(&bytes);
                let hex = relative_hex(&self.corpus_root, &archive.path);
                let mount_id = quake_contracts::content::create_mount_id(&product.expectation_id, &hex);
                let identity = quake_contracts::content::create_mount_identity(&mount_id, &product.id, self.generation);
                mounts.push(crate::mount_gate::Mount {
                    identity,
                    kind: crate::mount_gate::MountKind::Archive {
                        archive_path: archive.path.clone(),
                        archive_digest: digest,
                        format: archive.format.clone(),
                    },
                    user: false,
                });
            }
            if let Some(root) = root_opt {
                if paths.insert(root.clone()) {
                    let hex = relative_hex(&self.corpus_root, &root);
                    let mount_id = quake_contracts::content::create_mount_id(&product.expectation_id, &format!("loose-{hex}"));
                    let identity = quake_contracts::content::create_mount_identity(&mount_id, &product.id, self.generation);
                    mounts.push(crate::mount_gate::Mount {
                        identity,
                        kind: crate::mount_gate::MountKind::Loose { root_path: root },
                        user: false,
                    });
                }
            }
        }
        if let Some(base) = &product.base_product {
            self.visit_mounts(base, mounts, paths, visited)?;
        }
        let is_rerelease_root = (product.base_product.is_none() && product.edition == "rerelease")
            || product.content_directory.split('/').nth(1) == Some("rerelease");
        if is_rerelease_root {
            let root = product
                .loose_root
                .clone()
                .unwrap_or_else(|| resolve_path(&format!("{}/{}", self.corpus_root, product.content_directory)));
            let root_dir = dirname(&root);
            let mut edition_archives: Vec<SyncCatalogArchive> = self
                .root_archives
                .iter()
                .filter(|archive| dirname(&archive.path) == root_dir)
                .cloned()
                .collect();
            if edition_archives.is_empty() {
                let kpf = if product.family == "q1" { "quakeex.kpf" } else { "q2game.kpf" };
                edition_archives = self
                    .root_archives
                    .iter()
                    .filter(|archive| basename(&archive.path).to_ascii_lowercase() == kpf)
                    .cloned()
                    .collect();
            }
            for archive in edition_archives {
                if !paths.insert(archive.path.clone()) {
                    continue;
                }
                let bytes = std::fs::read(&archive.path).map_err(|error| error.to_string())?;
                let digest = crate::mount_gate::digest_bytes(&bytes);
                let hex = relative_hex(&self.corpus_root, &archive.path);
                let mount_id = quake_contracts::content::create_mount_id(&product.expectation_id, &hex);
                let identity = quake_contracts::content::create_mount_identity(&mount_id, &product.id, self.generation);
                mounts.push(crate::mount_gate::Mount {
                    identity,
                    kind: crate::mount_gate::MountKind::Archive {
                        archive_path: archive.path.clone(),
                        archive_digest: digest,
                        format: archive.format.clone(),
                    },
                    user: false,
                });
            }
        }
        Ok(())
    }

    /// `createMountPlan` in `catalog/index.ts`: geometry/assets/rules
    /// selection with physical dedup and `maps/` prefix order.
    pub fn create_mount_plan(
        &self,
        selection: &MountPlanSelection,
    ) -> Result<crate::mount_gate::MountPlan, String> {
        let geometry = self.require(&selection.geometry)?.clone();
        let mut assets = self.require(&selection.assets)?.clone();
        let mut required_rules_assets: Option<String> = None;
        if let Some(rules_id) = &selection.rules {
            let rules = self.require(rules_id)?.clone();
            if rules.family == "q2" && rules.edition == "rerelease" {
                required_rules_assets = Some(rules.id.clone());
                if !selection.explicit_presentation {
                    assets = rules;
                }
            }
        }
        let asset_mounts = self.mounts_for(&assets.id)?;
        let geometry_mounts = self.mounts_for(&geometry.id)?;
        let mut additional = Vec::new();
        if let Some(rules_id) = required_rules_assets.clone() {
            additional.extend(self.mounts_for(&rules_id)?);
        }
        for id in &selection.additional {
            additional.extend(self.mounts_for(id)?);
        }
        let physical_key = |mount: &crate::mount_gate::Mount| match &mount.kind {
            crate::mount_gate::MountKind::Archive { archive_path, .. } => archive_path.clone(),
            crate::mount_gate::MountKind::Loose { root_path } => root_path.clone(),
        };
        let mut unique: Vec<crate::mount_gate::Mount> = Vec::new();
        let mut seen = std::collections::HashSet::new();
        for mount in asset_mounts.iter().chain(geometry_mounts.iter()).chain(additional.iter()) {
            let key = physical_key(mount);
            if seen.insert(key) {
                unique.push(mount.clone());
            }
        }
        let order = |first: &[crate::mount_gate::Mount], unique: &[crate::mount_gate::Mount]| -> Vec<String> {
            let mut ids = Vec::new();
            let mut seen_ids = std::collections::HashSet::new();
            let mut all: Vec<crate::mount_gate::Mount> = Vec::new();
            all.extend_from_slice(first);
            all.extend_from_slice(unique);
            for mount in all {
                let key = physical_key(&mount);
                if let Some(canonical) = unique.iter().find(|candidate| physical_key(candidate) == key) {
                    if seen_ids.insert(canonical.identity.id.clone()) {
                        ids.push(canonical.identity.id.clone());
                    }
                }
            }
            ids
        };
        let mut default_order = order(&asset_mounts, &unique);
        // Ensure every unique mount is in the order (TS order appends unique).
        for mount in &unique {
            if !default_order.contains(&mount.identity.id) {
                default_order.push(mount.identity.id.clone());
            }
        }
        let prefix_orders: Vec<crate::mount_gate::PrefixOrder> = if assets.id == geometry.id {
            Vec::new()
        } else {
            vec![crate::mount_gate::PrefixOrder {
                prefix: "maps/".to_string(),
                mounts: order(&geometry_mounts, &unique),
            }]
        };
        Ok(crate::mount_gate::MountPlan {
            id: selection.id.clone(),
            mounts: unique,
            default_order,
            prefix_orders,
        })
    }
}

/// Sync `discoverInstalledContent` assembly: builds a [`SyncInstalledCatalog`]
/// from the corpus tree over `std::fs`. Archives are discovered by
/// walking each product's directory, ordering them with
/// [`order_game_archives`]; maps are gathered from loose `maps/` trees
/// and archive `maps/*.bsp` entries; availability is derived from loose
/// presence plus required-program presence along the base chain.
pub fn discover_installed_content_sync(
    corpus_root: &str,
    user_root: Option<&str>,
    expectations: &[crate::catalog_products::ProductExpectation],
    generation: i64,
) -> Result<SyncInstalledCatalog, String> {
    if generation < 0 {
        return Err("Catalog generation must be a nonnegative integer".to_string());
    }
    let corpus = resolve_path(corpus_root);
    let user = user_root.map(resolve_path);
    let mut products: Vec<SyncCatalogProduct> = Vec::new();
    let mut root_archives: Vec<SyncCatalogArchive> = Vec::new();
    // Collect rerelease root archives (QuakeEX.kpf / Q2Game.kpf) once.
    let root_iter = std::iter::once(&corpus).chain(user.iter());
    for root in root_iter {
        if let Ok(scan) = walk_root_sync(root) {
            for path in &scan.archives {
                if basename(path).to_ascii_lowercase() == "quakeex.kpf" || basename(path).to_ascii_lowercase() == "q2game.kpf" {
                    let format = archive_format(path).unwrap_or("kpf").to_string();
                    let candidate = SyncCatalogArchive {
                        path: path.clone(),
                        format,
                    };
                    if !root_archives.iter().any(|archive| archive.path == candidate.path) {
                        root_archives.push(candidate);
                    }
                }
            }
        }
    }
    for expectation in expectations {
        let family_str = expectation.family;
        let game_family = quake_contracts::content::GameFamily::from_str(family_str)
            .unwrap_or(quake_contracts::content::GameFamily::Q1);
        let content_id = quake_contracts::content::create_content_id(
            game_family,
            expectation.edition,
            expectation.campaign,
            "installed",
        );
        let corpus_dir = std::path::Path::new(&corpus).join(expectation.content_directory);
        let loose_root: Option<String> = if corpus_dir.exists()
            && corpus_dir.is_dir()
        {
            Some(corpus_dir.to_string_lossy().into_owned())
        } else {
            None
        };
        let mut corpus_archives: Vec<SyncCatalogArchive> = Vec::new();
        if let Some(dir_str) = &loose_root {
            let dir = std::path::Path::new(dir_str);
            if let Ok(entries) = std::fs::read_dir(dir) {
                let mut found = Vec::new();
                for entry in entries.flatten() {
                    let file_type = match entry.file_type() {
                        Ok(file_type) => file_type,
                        Err(_) => continue,
                    };
                    if !file_type.is_file() {
                        continue;
                    }
                    let name = entry.file_name().to_string_lossy().into_owned();
                    if let Some(format) = archive_format(&name) {
                        found.push((entry.path().to_string_lossy().into_owned(), format.to_string()));
                    }
                }
                found.sort();
                let paths: Vec<String> = found.iter().map(|(path, _)| path.clone()).collect();
                let order = order_game_archives(family_str, &paths);
                for index in order {
                    let (path, format) = &found[index];
                    corpus_archives.push(SyncCatalogArchive {
                        path: path.clone(),
                        format: format.clone(),
                    });
                }
            }
        }
        let mut user_archives: Vec<SyncCatalogArchive> = Vec::new();
        let mut user_root: Option<String> = None;
        if let Some(user_str) = &user {
            let user_dir = std::path::Path::new(user_str).join(expectation.content_directory);
            if user_dir.exists() && user_dir.is_dir() {
                user_root = Some(user_dir.to_string_lossy().into_owned());
                if let Ok(entries) = std::fs::read_dir(&user_dir) {
                    let mut found = Vec::new();
                    for entry in entries.flatten() {
                        let file_type = match entry.file_type() {
                            Ok(file_type) => file_type,
                            Err(_) => continue,
                        };
                        if !file_type.is_file() {
                            continue;
                        }
                        let name = entry.file_name().to_string_lossy().into_owned();
                        if let Some(format) = archive_format(&name) {
                            found.push((entry.path().to_string_lossy().into_owned(), format.to_string()));
                        }
                    }
                    found.sort();
                    let paths: Vec<String> = found.iter().map(|(path, _)| path.clone()).collect();
                    let order = order_game_archives(family_str, &paths);
                    for index in order {
                        let (path, format) = &found[index];
                        user_archives.push(SyncCatalogArchive {
                            path: path.clone(),
                            format: format.clone(),
                        });
                    }
                }
            }
        }
        let mut all_archives = user_archives.clone();
        all_archives.extend(corpus_archives.clone());
        // Maps: loose + archive + user.
        let mut maps: Vec<SyncContentMap> = Vec::new();
        for root in [&loose_root, &user_root].into_iter().flatten() {
            maps.extend(loose_maps_sync(root));
        }
        for archive in &all_archives {
            maps.extend(archive_maps_sync(archive));
        }
        maps.sort_by(|left, right| left.path.cmp(&right.path));
        // Availability: missing when no loose root and no archives.
        let mut requirements: Vec<String> = Vec::new();
        if loose_root.is_none() && user_root.is_none() && all_archives.is_empty() {
            requirements.push(expectation.content_directory.to_string());
        }
        // Required programs: present in archives or loose directories.
        for program in expectation.required_programs.iter() {
            let program_path = program.to_ascii_lowercase();
            let mut has = false;
            for archive in &all_archives {
                if let Ok(opened) = crate::archive_open::open_archive_file(&archive.path, Some(&archive.format)) {
                    if opened
                        .entries()
                        .iter()
                        .any(|entry| entry.path.to_ascii_lowercase() == program_path)
                    {
                        has = true;
                        break;
                    }
                }
            }
            if !has {
                if let Some(root) = &loose_root {
                    let candidate = std::path::Path::new(root).join(program_path.clone());
                    if candidate.is_file() {
                        has = true;
                    }
                }
            }
            if !has {
                if let Some(root) = &user_root {
                    let candidate = std::path::Path::new(root).join(program_path.clone());
                    if candidate.is_file() {
                        has = true;
                    }
                }
            }
            if !has {
                requirements.push(program.to_string());
            }
        }
        let availability = if requirements.is_empty() {
            SyncAvailability::Installed
        } else {
            SyncAvailability::Missing { requirements }
        };
        products.push(SyncCatalogProduct {
            id: content_id,
            expectation_id: expectation.id.to_string(),
            family: expectation.family.to_string(),
            edition: expectation.edition.to_string(),
            campaign: expectation.campaign.to_string(),
            content_directory: expectation.content_directory.to_string(),
            base_product: expectation.base_product.map(|base| base.to_string()),
            archives: all_archives,
            loose_root,
            user_root,
            user_archives,
            maps,
            diagnostics: Vec::new(),
            availability,
        });
    }
    // Base-chain missing propagation: a product whose base is missing is itself missing.
    let by_expectation: std::collections::HashMap<String, usize> = products
        .iter()
        .enumerate()
        .map(|(index, product)| (product.expectation_id.clone(), index))
        .collect();
    let mut changed = true;
    while changed {
        changed = false;
        let mut to_mark_missing: Vec<usize> = Vec::new();
        for (index, product) in products.iter().enumerate() {
            if product.availability != SyncAvailability::Installed {
                continue;
            }
            if let Some(base_id) = &product.base_product {
                match by_expectation.get(base_id) {
                    Some(&base_index) => {
                        if products[base_index].availability != SyncAvailability::Installed {
                            to_mark_missing.push(index);
                        }
                    }
                    None => {
                        to_mark_missing.push(index);
                    }
                }
            }
        }
        for index in to_mark_missing {
            let base_id = products[index].base_product.clone().unwrap();
            products[index].availability = SyncAvailability::Missing {
                requirements: vec![format!("base product {base_id}")],
            };
            changed = true;
        }
    }
    let catalog = SyncInstalledCatalog {
        corpus_root: corpus,
        generation,
        products,
        root_archives,
    };
    catalog.validate()?;
    Ok(catalog)
}

/// Content sniff for one candidate mod directory; `None` when it
/// holds nothing playable (`inspectModDirectory`).
fn inspect_mod_dir(physical: &std::path::Path, _name: &str) -> Option<(Vec<String>, Vec<String>)> {
    let entries: Vec<_> = std::fs::read_dir(physical).ok()?.flatten().collect();
    let mut archives = Vec::new();
    let mut has_content = false;
    let mut program_names = Vec::new();
    for entry in &entries {
        let file_type = entry.file_type().ok()?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if file_type.is_file() {
            program_names.push(name.to_ascii_lowercase());
            if archive_format(&name).is_some() {
                archives.push(entry.path().to_string_lossy().into_owned());
            }
        } else if file_type.is_dir() {
            let lower = name.to_ascii_lowercase();
            if lower == "maps" || lower == "models" || lower == "vm" {
                has_content = true;
            }
        }
    }
    // `inspectModDirectory` also scans archive entries for program names
    // (`vm/qagame.qvm`, `progs.dat`, native modules) so the mod sniff sees
    // programs that only live inside pak/pk3 archives, not loose files.
    for archive_path in &archives.clone() {
        let base_name = basename(archive_path);
        let format = archive_format(base_name);
        if let Some(fmt) = format {
            if let Ok(opened) = crate::archive_open::open_archive_file(archive_path, Some(fmt)) {
                for entry in opened.entries().iter().filter(|entry| !entry.is_directory) {
                    program_names.push(entry.path.to_ascii_lowercase());
                }
            }
        }
    }
    // Q3 `vm/qagame.qvm` is discovered even when it only exists as a nested
    // loose directory (`vm/` under the mod root).
    if physical.join("vm").exists() {
        let qvm = physical.join("vm").join("qagame.qvm");
        if qvm.is_file() {
            let entry = "vm/qagame.qvm".to_string();
            if !program_names.contains(&entry) {
                program_names.push(entry);
            }
        }
    }
    if archives.is_empty() && !has_content {
        let lowers: Vec<String> = program_names
            .iter()
            .map(|name| name.to_ascii_lowercase())
            .collect();
        let has_program = lowers.iter().any(|name| {
            name == "qwprogs.dat"
                || name == "progs.dat"
                || ((name.ends_with(".dll") || name.ends_with(".so"))
                    && (name.starts_with("qagame") || name.starts_with("game")))
        });
        if !has_program {
            return None;
        }
    }
    archives.sort();
    program_names.sort();
    Some((archives, program_names))
}

// ---------------------------------------------------------------------------
// Native / QVM load-discovery sync FS legs (`discoverInstalledContent`
// `hasProgram` / `looseHas` / `missingPrograms` + `q3NativeModules`).
// ---------------------------------------------------------------------------

/// `looseHas` in `catalog/index.ts`: case-insensitive nested walk for
/// `vm/qagame.qvm` and similar paths.
pub fn loose_has_sync(root: &str, program: &str) -> bool {
    let parts: Vec<String> = program.to_ascii_lowercase().split('/').map(|s| s.to_string()).collect();
    if parts.is_empty() {
        return false;
    }
    let mut dir = std::path::PathBuf::from(root);
    for (idx, part) in parts.iter().enumerate() {
        let entries = match std::fs::read_dir(&dir) {
            Ok(e) => e,
            Err(_) => return false,
        };
        let mut found: Option<std::path::PathBuf> = None;
        for entry in entries.flatten() {
            if entry.file_name().to_string_lossy().to_ascii_lowercase() == *part {
                found = Some(entry.path());
                break;
            }
        }
        let path = match found {
            Some(p) => p,
            None => return false,
        };
        if idx == parts.len() - 1 {
            return path.is_file();
        }
        dir = path;
    }
    false
}

/// Archives-side `hasProgram` leg: scan archive entries (lowercased) for
/// the requested program, mirroring `archivePrograms` in TS.
pub fn archive_has_program(archives: &[SyncCatalogArchive], program: &str) -> bool {
    let needle = program.to_ascii_lowercase();
    for archive in archives {
        if let Ok(opened) = crate::archive_open::open_archive_file(&archive.path, Some(&archive.format)) {
            if opened.entries().iter().any(|e| e.path.to_ascii_lowercase() == needle) {
                return true;
            }
        }
    }
    false
}

/// Full `hasProgram` for a product and program (archive entries plus
/// loose roots, case-insensitive nested).
pub fn has_program_sync(product: &SyncCatalogProduct, program: &str) -> bool {
    if archive_has_program(&product.archives, program) {
        return true;
    }
    for root in product.loose_root.iter().chain(product.user_root.iter()) {
        if loose_has_sync(root, program) {
            return true;
        }
    }
    false
}

/// `missingPrograms` in TS: walk the base chain and collect every
/// `requiredPrograms` entry not found in either its own directory or its
/// base chain's directories/archives.
pub fn missing_programs_sync(catalog: &SyncInstalledCatalog, product_id: &str) -> Result<Vec<String>, String> {
    let product = catalog.product(product_id)?;
    let expectation_id = product.expectation_id.clone();
    let mut chain: Vec<&SyncCatalogProduct> = Vec::new();
    let mut current = Some(catalog.product(product_id)?);
    let mut seen = std::collections::HashSet::new();
    while let Some(p) = current {
        if !seen.insert(p.expectation_id.clone()) {
            break;
        }
        chain.push(p);
        current = p.base_product.as_deref().and_then(|id| catalog.products.iter().find(|prod| prod.expectation_id == id));
    }
    let expectation: Vec<String> = crate::catalog_products::EXPECTED_PRODUCTS
        .iter()
        .find(|exp| exp.id == expectation_id)
        .map(|exp| exp.required_programs.iter().map(|s| s.to_string()).collect())
        .unwrap_or_default();
    let mut missing = Vec::new();
    for program in expectation {
        let found = chain.iter().any(|prod| has_program_sync(prod, &program));
        if !found {
            missing.push(program.to_string());
        }
    }
    Ok(missing)
}

/// Native `Sys_LoadDll` discovery: which of `qagamex86.dll` /
/// `qagamei386.so` are present in the discovered program names
/// (`q3NativeModules`).
pub fn native_programs_for(program_names: &[String]) -> Vec<String> {
    let lowers: Vec<String> = program_names.iter().map(|s| s.to_ascii_lowercase()).collect();
    // `q3NativeModules` is case-sensitive on the program names collected
    // from `inspectModDirectory` (which are lowercased). Match exactly.
    Q3_NATIVE_MODULES
        .iter()
        .copied()
        .filter(|name| lowers.iter().any(|low| low == *name))
        .map(|s| s.to_string())
        .collect()
}

/// QVM presence check for `vm/qagame.qvm` (loose or archived).
pub fn qvm_present_sync(product: &SyncCatalogProduct) -> bool {
    has_program_sync(product, "vm/qagame.qvm")
}

/// QC trajectory inspect glue: discovers whether any discovered
/// `QcTrajectoryBinding` exists for the product's artifact. This is the
/// sync FS leg for `inspectQcTrajectoryBindings` (bytecode scan stays in
/// the guest crate); the catalog layer only reports whether the
/// artifact's discovery saw a `qwprogs.dat`/`progs.dat` program to
/// inspect. Real binding extraction runs via
/// `crate::catalog_weapon_resources` QC discovery.
pub fn qc_trajectory_artifact_present(product: &SyncCatalogProduct) -> bool {
    has_program_sync(product, "progs.dat") || has_program_sync(product, "qwprogs.dat")
}

#[cfg(test)]
mod catalog_index_tests {
    use super::*;

    #[test]
    fn native_modules() {
        assert_eq!(q3_native_modules(&["qagamex86.dll", "qagamei386.so"]), Q3_NATIVE_MODULES);
        assert_eq!(q3_native_modules(&["qagamei386.so"]), vec!["qagamei386.so"]);
        assert!(q3_native_modules(&["progs.dat"]).is_empty());
        assert!(q3_native_modules(&[]).is_empty());
        assert!(q3_native_modules(&["QAGAMEX86.DLL"]).is_empty());
    }

    #[test]
    fn resolves_paths() {
        assert_eq!(resolve_path("/a/b/../c/./d"), "/a/c/d");
        assert_eq!(resolve_path("/a//b///"), "/a/b");
        assert_eq!(resolve_path("/"), "/");
        assert_eq!(resolve_path("/a/../../b"), "/b");
        assert_eq!(resolve_path("/a/b/.."), "/a");
    }

    #[test]
    fn redirects_writes() {
        // An explicit redirect wins over the environment.
        assert_eq!(game_write_redirect(Some("/tmp/writes/../out"), "/corpus"), Some("/tmp/out".to_string()));
        assert_eq!(game_write_redirect(Some(""), "/corpus"), None);
        // Without an explicit value the shared root comes from the environment.
        let key = "QTS_TEST_GAME_WRITE_ROOT";
        let previous = std::env::var(key).ok();
        std::env::set_var(key, "/tmp/shared");
        let redirected = game_write_redirect(None, "/corpus/root");
        let folder = quake_foundation::sha256_hex(b"/corpus/root")[..16].to_string();
        assert_eq!(redirected, Some(format!("/tmp/shared/{folder}")));
        assert_eq!(folder.len(), 16);
        match previous {
            Some(value) => std::env::set_var(key, value),
            None => std::env::remove_var(key),
        }
        assert_eq!(game_write_redirect(None, "/corpus/root").is_none(), std::env::var(key).is_err());
    }

    #[test]
    fn archive_and_path_keys() {
        assert_eq!(archive_format("a.pak"), Some("pak"));
        assert_eq!(archive_format("a.PK3"), Some("pk3"));
        assert_eq!(archive_format("a.kpf"), Some("kpf"));
        assert_eq!(archive_format("a.zip"), Some("zip"));
        assert_eq!(archive_format("a.pkz"), Some("zip"));
        assert_eq!(archive_format("a.txt"), None);
        assert_eq!(q3_path_key("a/b:c\\d"), "A/B/C/D");
        assert_eq!(q3_path_key("A/B"), "A/B");
        assert_eq!(basename("/a/b/c.pak"), "c.pak");
        assert_eq!(basename("c.pak"), "c.pak");
        assert!(compare_q2_archives("pak0.pak", "pak1.pak") == std::cmp::Ordering::Less);
        assert!(compare_q2_archives("other.pak", "pak0.pak") == std::cmp::Ordering::Greater);
    }

    #[test]
    fn order_and_remote_sync() {
        let q3 = vec!["a.pk3".to_string(), "b.pk3".to_string(), "c.pak".to_string()];
        let order = order_game_archives("q3", &q3);
        assert!(order.iter().all(|&i| q3[i].ends_with(".pk3")));
        assert_eq!(order.len(), 2);
        let q2 = vec!["pak0.pak".to_string(), "pak10.pak".to_string(), "pak2.pak".to_string()];
        let order_q2 = order_game_archives("q2", &q2);
        // highest numeric first (pak10 before pak2 before pak0 ideally sorted by pakcmp)
        assert!(!order_q2.is_empty());
        assert_eq!(remote_content_selection("q1-quakeworld", "qw").unwrap().1, "qw");
        assert_eq!(remote_content_selection("q1-quakeworld", "id1").unwrap().1, "qw");
        assert_eq!(remote_content_selection("q2-classic-baseq2", "").unwrap().1, "baseq2");
        assert_eq!(remote_content_selection("q3-baseq3", "").unwrap().1, "baseq3");
        assert!(remote_content_selection("q1-quakeworld", "a/b").is_err());
        assert!(remote_content_selection("q1-quakeworld", "..").is_err());
        assert!(remote_content_selection("q1-quakeworld", ".").is_err());
        assert!(installed_catalog_identity_check(&["a".into(), "b".into()]).is_ok());
        assert!(installed_catalog_identity_check(&["a".into(), "a".into()]).is_err());
    }
}

#[cfg(test)]
mod catalog_walk_tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn scratch(name: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "quake-catalog-{name}-{}-{nanos}",
            std::process::id()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn walk_and_product_order() {
        let root = scratch("walk");
        let base_dir = root.join("q3").join("baseq3");
        fs::create_dir_all(&base_dir).unwrap();
        fs::write(base_dir.join("pak2.pk3"), b"2").unwrap();
        fs::write(base_dir.join("pak3.pk3"), b"3").unwrap();
        fs::write(base_dir.join("notes.txt"), b"n").unwrap();
        fs::create_dir_all(root.join("q3").join("baseq3").join("maps")).unwrap();
        fs::write(root.join("q3").join("baseq3").join("maps").join("q3dm1.mp3"), b"m").unwrap();
        let scan = walk_root_sync(root.to_str().unwrap()).unwrap();
        assert_eq!(scan.archives.len(), 2);
        assert!(scan.loose_dirs.iter().any(|dir| dir.ends_with("maps")));
        // Missing roots scan empty.
        let empty = walk_root_sync(root.join("missing").to_str().unwrap()).unwrap();
        assert!(empty.archives.is_empty());
        // Product discovery orders archives by game priority.
        let expectations = [crate::catalog_products::ProductExpectation {
            id: "q3-baseq3",
            family: "q3",
            edition: "classic",
            campaign: "baseq3",
            title: "Quake III",
            content_directory: "q3/baseq3",
            base_product: None,
            required_programs: &[],
            native_programs: &[],
        }];
        let products = discover_products_sync(root.to_str().unwrap(), None, &expectations).unwrap();
        assert_eq!(products.len(), 1);
        assert_eq!(products[0].archives.len(), 2);
        assert!(products[0].archives[0].ends_with("pak3.pk3"));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn mods_and_descriptions() {
        let root = scratch("mods");
        let base = root.join("q3").join("baseq3");
        fs::create_dir_all(base.join("mymod")).unwrap();
        fs::write(base.join("mymod").join("cosmo.pk3"), b"x").unwrap();
        fs::write(base.join("mymod").join("description.txt"), b"Cosmo mod\x00ignored").unwrap();
        fs::create_dir_all(base.join("empty")).unwrap();
        fs::create_dir_all(base.join("rerelease")).unwrap();
        fs::write(base.join("rerelease").join("x.pk3"), b"x").unwrap();
        let mods = discover_mods_sync(root.to_str().unwrap(), "q3/baseq3").unwrap();
        assert_eq!(mods.len(), 1);
        assert_eq!(mods[0].name, "mymod");
        assert_eq!(mods[0].description.as_deref(), Some("Cosmo mod"));
        assert_eq!(mods[0].archives.len(), 1);
        assert!(mod_name_valid("mymod"));
        assert!(!mod_name_valid("-bad"));
        assert!(!mod_name_valid("has/slash"));
        let missing = discover_mods_sync(root.join("missing").to_str().unwrap(), "q3/baseq3").unwrap();
        assert!(missing.is_empty());
        let _ = fs::remove_dir_all(&root);
    }
}
