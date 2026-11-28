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
    Q3_NATIVE_MODULES
        .iter()
        .copied()
        .filter(|name| program_names.contains(name))
        .collect()
}

/// Lexical absolute resolution, mirroring Node `path.resolve` (POSIX).
pub fn resolve_path(path: &str) -> String {
    let absolute = if path.starts_with('/') {
        path.to_string()
    } else {
        let cwd = std::env::current_dir()
            .map(|cwd| cwd.to_string_lossy().into_owned())
            .unwrap_or_else(|_| "/".to_string());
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
        crate::roots::game_root_in(std::path::Path::new(&root), family_enum)
            .map(|path| path.to_string_lossy().into_owned())
    } else {
        None
    };
    let existing = if let Some(game_root) = game_root.as_deref() {
        let relative = crate::roots::game_relative_path(
            canonical,
            game_family.unwrap_or(quake_contracts::content::GameFamily::Q1),
        );
        crate::paths::find_content_path(game_root, &relative, true)
            .map_err(|error| error.to_string())?
    } else {
        crate::paths::find_content_path(&root, canonical, true)
            .map_err(|error| error.to_string())?
    };
    let path = existing
        .map(|path| path.to_string_lossy().into_owned())
        .unwrap_or_else(|| {
            if let Some(game_root) = game_root {
                let relative = crate::roots::game_relative_path(
                    canonical,
                    game_family.unwrap_or(quake_contracts::content::GameFamily::Q1),
                );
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
        let prefix = if nightdive_root.family == "q1" {
            "q1/rerelease"
        } else {
            "q2/rerelease"
        };
        let titles: std::collections::HashMap<String, String> =
            crate::q_catalog_addons::read_nightdive_addons(&nightdive_root.root)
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
            let is_dir = entry
                .file_type()
                .map(|file_type| file_type.is_dir())
                .unwrap_or(false)
                || (physical
                    .symlink_metadata()
                    .map(|metadata| metadata.file_type().is_symlink())
                    .unwrap_or(false)
                    && physical.is_dir());
            if !is_dir {
                continue;
            }
            let content_directory = format!("{prefix}/{name}");
            let key = content_directory.to_lowercase();
            found.entry(key).or_insert_with(|| {
                let physical_str = physical.to_string_lossy().into_owned();
                AddonDirectory {
                    family: nightdive_root.family.clone(),
                    name: name.clone(),
                    content_directory,
                    physical: physical_str,
                    title: titles.get(&lower).cloned(),
                }
            });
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
    let shared = std::env::var("QTS_TEST_GAME_WRITE_ROOT")
        .ok()
        .filter(|value| !value.is_empty())?;
    let folder =
        quake_foundation::sha256_hex(resolve_path(corpus_root).as_bytes())[..16].to_string();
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
        return if first_pak {
            std::cmp::Ordering::Less
        } else {
            std::cmp::Ordering::Greater
        };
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
            idxs.sort_by(|&a, &b| {
                q3_path_key(basename(&archive_paths[a]))
                    .cmp(&q3_path_key(basename(&archive_paths[b])))
            });
            idxs.reverse();
            idxs.truncate(1024);
            idxs.sort_by(|&a, &b| {
                q3_path_key(basename(&archive_paths[a]))
                    .cmp(&q3_path_key(basename(&archive_paths[b])))
                    .reverse()
            });
            // highest priority first: reverse of ascending q3PathKey
            idxs
        }
        "q2" => {
            idxs.retain(|&i| {
                let fmt = archive_format(&archive_paths[i]);
                fmt == Some("pak")
                    || (fmt == Some("zip") && archive_paths[i].to_lowercase().ends_with(".pkz"))
            });
            idxs.sort_by(|&a, &b| compare_q2_archives(&archive_paths[a], &archive_paths[b]));
            idxs.reverse();
            idxs
        }
        _ => {
            // q1: pak0, pak1... then pk3/kpf extra, reversed
            let mut sorted = idxs.clone();
            sorted.sort_by(|&a, &b| {
                basename(&archive_paths[a])
                    .to_lowercase()
                    .cmp(&basename(&archive_paths[b]).to_lowercase())
            });
            let mut numbered: Vec<usize> = Vec::new();
            for n in 0..(archive_paths.len() + 1) {
                let want = format!("pak{n}.pak");
                if let Some(&pos) = sorted
                    .iter()
                    .find(|&&i| basename(&archive_paths[i]).to_lowercase() == want)
                {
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
            extra.sort_by(|&a, &b| {
                basename(&archive_paths[a])
                    .to_lowercase()
                    .cmp(&basename(&archive_paths[b]).to_lowercase())
            });
            let mut out = numbered;
            out.extend(extra);
            out.reverse();
            out
        }
    }
}

/// `remoteContentSelection` validation (single safe directory name).
pub fn remote_content_selection(
    base: &str,
    game_directory: &str,
) -> Result<(String, String), String> {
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
        || !dir
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '+' | '.' | '-'))
        || dir == "."
        || dir.contains("..")
    {
        return Err("Remote game directory must be a single safe directory name".to_string());
    }
    Ok((base.to_string(), dir))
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
pub fn discover_mods_sync(
    root: &str,
    base_directory: &str,
) -> Result<Vec<SyncModCandidate>, String> {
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
        if name.eq_ignore_ascii_case("rerelease") || !mod_name_valid(&name) {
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

/// `InspectedModDirectory` in `catalog/index.ts`: the content sniff for
/// one candidate mod directory (archive file names plus lowercased
/// program names, including archive members).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InspectedModDirectory {
    /// Filesystem file names of archives in the mod directory.
    pub archive_names: Vec<String>,
    /// Lowercased program names (loose files plus `vm/qagame.qvm` for Q3
    /// plus archive entry paths).
    pub program_names: Vec<String>,
}

impl InspectedModDirectory {
    /// Sniff view over a [`SyncModCandidate`] from [`discover_mods_sync`]:
    /// archive names are the basenames of the discovered archive paths.
    pub fn from_candidate(candidate: &SyncModCandidate) -> Self {
        Self {
            archive_names: candidate
                .archives
                .iter()
                .map(|path| basename(path).to_string())
                .collect(),
            program_names: candidate.program_names.clone(),
        }
    }
}

/// Owned dynamic product expectation (`ProductExpectation` for a discovered
/// mod, mirroring `modExpectations` in `catalog/index.ts`). The static
/// [`crate::catalog_products::ProductExpectation`] borrows `&'static str`
/// slices and cannot name runtime-discovered mods, so dynamic mods carry
/// owned strings with the same fields — including
/// [`DynamicModExpectation::required_content_archives`],
/// [`DynamicModExpectation::map_witness`] (always `None` for mods) and
/// [`DynamicModExpectation::unresolved_reason`] (the only non-null dynamic
/// case, the Q2 unsupported-module message).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DynamicModExpectation {
    /// `{family}-{edition}-{name}`.
    pub id: String,
    pub family: String,
    pub edition: String,
    /// The mod directory name.
    pub campaign: String,
    pub title: String,
    pub content_directory: String,
    pub base_product: Option<String>,
    /// `{content_directory}/{archive_name}` per inspected archive.
    pub required_content_archives: Vec<String>,
    pub required_programs: Vec<String>,
    pub native_programs: Vec<String>,
    pub map_witness: Option<String>,
    pub unresolved_reason: Option<String>,
}

/// `q2OtherGame` in `modExpectations`: `/^game[^/]*\.(?:dll|so)$/` over
/// the lowercased `programNames`. A `dll`/`so` whose name starts with
/// `game` at the mod root (no `/`) counts, even when it is not the
/// Windows library the engine loads.
pub fn is_q2_other_game_module(program: &str) -> bool {
    let lower = program.to_ascii_lowercase();
    if !lower.starts_with("game") {
        return false;
    }
    if lower.contains('/') {
        return false;
    }
    lower.ends_with(".dll") || lower.ends_with(".so")
}

/// The only non-null dynamic `unresolvedReason` (`modExpectations` in
/// `catalog/index.ts`): a Quake II add-on whose installed game module is
/// not the Windows library its edition loads. `program_names` are the
/// lowercased sniff names from `inspect_mod_dir`-style inspection; the
/// library lookup is case-insensitive, matching the lowercased inputs.
pub fn q2_mod_unresolved_reason(
    family: &str,
    edition: &str,
    program_names: &[String],
) -> Option<String> {
    if family != "q2" {
        return None;
    }
    let lowers: Vec<String> = program_names
        .iter()
        .map(|name| name.to_ascii_lowercase())
        .collect();
    let library = if edition == "rerelease" {
        "game_x64.dll"
    } else {
        "gamex86.dll"
    };
    let has_windows = lowers.iter().any(|name| name.as_str() == library);
    let has_other = lowers.iter().any(|name| is_q2_other_game_module(name));
    if has_other && !has_windows {
        let needed = if edition == "rerelease" {
            "a Windows x64 game_x64.dll"
        } else {
            "a Windows i386 gamex86.dll"
        };
        return Some(format!(
            "This Quake II add-on needs {needed}; its installed game module is unsupported."
        ));
    }
    None
}

/// `modExpectations` in `catalog/index.ts`: synthesize one expectation per
/// candidate edition variant for a discovered mod directory. `directory`
/// is the parent content directory (`dirname` of the mod's
/// `content_directory` in the corpus/addon case), `name` the mod package
/// name, `content_directory` the full `directory/name` path, `title` the
/// managed/addon title or `None`, `base` the base-game expectation,
/// `products` the full expectation table (for the QuakeWorld variant and
/// the id filter), `known` the products already on that content directory,
/// and `inspected` the [`InspectedModDirectory`] sniff.
pub fn mod_expectations(
    directory: &str,
    name: &str,
    content_directory: &str,
    title: Option<String>,
    base: &crate::catalog_products::ProductExpectation,
    products: &[crate::catalog_products::ProductExpectation],
    known: &[crate::catalog_products::ProductExpectation],
    inspected: &InspectedModDirectory,
) -> Vec<DynamicModExpectation> {
    let mut variants: Vec<&crate::catalog_products::ProductExpectation> = vec![base];
    if base.family == "q1" {
        let qw_program = inspected
            .program_names
            .iter()
            .any(|program| program.as_str() == "qwprogs.dat");
        if qw_program {
            if let Some(quakeworld) = products.iter().find(|product| {
                product.edition == "quakeworld" && dirname(product.content_directory) == directory
            }) {
                variants.push(quakeworld);
            }
        }
    }
    let q2_library = if base.edition == "rerelease" {
        "game_x64.dll"
    } else {
        "gamex86.dll"
    };
    let q2_windows_game = base.family == "q2"
        && inspected
            .program_names
            .iter()
            .any(|program| program.as_str() == q2_library);
    let q3_native: Vec<String> = if base.family == "q3" {
        let refs: Vec<&str> = inspected.program_names.iter().map(String::as_str).collect();
        q3_native_modules(&refs)
            .into_iter()
            .map(|name| name.to_string())
            .collect()
    } else {
        Vec::new()
    };
    let unresolved_reason =
        q2_mod_unresolved_reason(base.family, base.edition, &inspected.program_names);
    let mut found = Vec::new();
    for variant in variants {
        if known
            .iter()
            .any(|product| product.edition == variant.edition)
        {
            continue;
        }
        let id = format!("{}-{}-{}", variant.family, variant.edition, name);
        if products.iter().any(|product| product.id == id.as_str()) {
            continue;
        }
        let required_programs: Vec<String> = if variant.edition == "quakeworld" {
            vec!["qwprogs.dat".to_string()]
        } else if q2_windows_game {
            vec![q2_library.to_string()]
        } else if variant.family == "q1"
            && inspected
                .program_names
                .iter()
                .any(|program| program.as_str() == "progs.dat")
        {
            vec!["progs.dat".to_string()]
        } else if variant.family == "q3"
            && inspected
                .program_names
                .iter()
                .any(|program| program.as_str() == "vm/qagame.qvm")
        {
            vec!["vm/qagame.qvm".to_string()]
        } else {
            Vec::new()
        };
        let native_programs: Vec<String> = if variant.family == "q3" && !q3_native.is_empty() {
            q3_native.clone()
        } else {
            Vec::new()
        };
        let resolved_title = title.clone().unwrap_or_else(|| {
            if variant.edition == "quakeworld" {
                format!("{name} (QuakeWorld)")
            } else {
                name.to_string()
            }
        });
        found.push(DynamicModExpectation {
            id,
            family: variant.family.to_string(),
            edition: variant.edition.to_string(),
            campaign: name.to_string(),
            title: resolved_title,
            content_directory: content_directory.to_string(),
            base_product: Some(variant.id.to_string()),
            required_content_archives: inspected
                .archive_names
                .iter()
                .map(|archive| format!("{content_directory}/{archive}"))
                .collect(),
            required_programs,
            native_programs,
            map_witness: None,
            unresolved_reason: unresolved_reason.clone(),
        });
    }
    found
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
    while idx < corpus_parts.len()
        && idx < target_parts.len()
        && corpus_parts[idx] == target_parts[idx]
    {
        idx += 1;
    }
    let mut rel_parts = vec![".."; corpus_parts.len() - idx];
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
    pub addon_root: Option<String>,
    pub addon_archives: Vec<SyncCatalogArchive>,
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

fn product_directories(
    product: &SyncCatalogProduct,
) -> Vec<(Option<String>, Vec<SyncCatalogArchive>)> {
    let user = &product.user_archives;
    let addon = &product.addon_archives;
    let user_paths: std::collections::HashSet<&str> =
        user.iter().map(|archive| archive.path.as_str()).collect();
    let addon_paths: std::collections::HashSet<&str> =
        addon.iter().map(|archive| archive.path.as_str()).collect();
    let corpus_archives: Vec<SyncCatalogArchive> = product
        .archives
        .iter()
        .filter(|archive| {
            !user_paths.contains(archive.path.as_str())
                && !addon_paths.contains(archive.path.as_str())
        })
        .cloned()
        .collect();
    let mut out = Vec::new();
    if let Some(root) = &product.user_root {
        out.push((Some(root.clone()), user.clone()));
    }
    out.push((product.loose_root.clone(), corpus_archives));
    if let Some(root) = &product.addon_root {
        out.push((Some(root.clone()), addon.clone()));
    }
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
                        .map(|relative| relative.trim_start_matches(['/', '\\']).replace('\\', "/"))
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
            SyncAvailability::Missing { requirements } => Err(format!(
                "Content {id} requires: {}",
                requirements.join(", ")
            )),
            SyncAvailability::Unresolved { reason } => {
                Err(format!("Content {id} is unresolved: {reason}"))
            }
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
        let seen = |winners: &Vec<SyncContentMap>, path: &str| {
            winners
                .iter()
                .any(|winner| winner.path.eq_ignore_ascii_case(path))
        };
        for (root_opt, archives) in product_directories(&product) {
            let paths: Vec<String> = archives
                .iter()
                .map(|archive| archive.path.clone())
                .collect();
            let order = order_game_archives(&product.family, &paths);
            let mut ordered_archives: Vec<SyncCatalogArchive> = order
                .into_iter()
                .map(|index| archives[index].clone())
                .collect();
            // `orderGameArchives` already returns priority order; TS
            // iterates it directly.
            let _ = &mut ordered_archives;
            for archive in ordered_archives {
                let maps: Vec<&SyncContentMap> = product
                    .maps
                    .iter()
                    .filter(|map| map.source == archive.path)
                    .collect();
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
            let paths_vec: Vec<String> = archives
                .iter()
                .map(|archive| archive.path.clone())
                .collect();
            let order = order_game_archives(&product.family, &paths_vec);
            let mut ordered: Vec<SyncCatalogArchive> = order
                .into_iter()
                .map(|index| archives[index].clone())
                .collect();
            // Ensure deterministic order: already ordered.
            for archive in ordered.drain(..) {
                if !paths.insert(archive.path.clone()) {
                    continue;
                }
                let digest = crate::mount_gate::digest_file(&archive.path)?;
                let hex = relative_hex(&self.corpus_root, &archive.path);
                let mount_id =
                    quake_contracts::content::create_mount_id(&product.expectation_id, &hex);
                let identity = quake_contracts::content::create_mount_identity(
                    &mount_id,
                    &product.id,
                    self.generation,
                );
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
                    let mount_id = quake_contracts::content::create_mount_id(
                        &product.expectation_id,
                        &format!("loose-{hex}"),
                    );
                    let identity = quake_contracts::content::create_mount_identity(
                        &mount_id,
                        &product.id,
                        self.generation,
                    );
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
            let root = product.loose_root.clone().unwrap_or_else(|| {
                resolve_path(&format!(
                    "{}/{}",
                    self.corpus_root, product.content_directory
                ))
            });
            let root_dir = dirname(&root);
            let mut edition_archives: Vec<SyncCatalogArchive> = self
                .root_archives
                .iter()
                .filter(|archive| dirname(&archive.path) == root_dir)
                .cloned()
                .collect();
            if edition_archives.is_empty() {
                let kpf = if product.family == "q1" {
                    "quakeex.kpf"
                } else {
                    "q2game.kpf"
                };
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
                let digest = crate::mount_gate::digest_file(&archive.path)?;
                let hex = relative_hex(&self.corpus_root, &archive.path);
                let mount_id =
                    quake_contracts::content::create_mount_id(&product.expectation_id, &hex);
                let identity = quake_contracts::content::create_mount_identity(
                    &mount_id,
                    &product.id,
                    self.generation,
                );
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
        for mount in asset_mounts
            .iter()
            .chain(geometry_mounts.iter())
            .chain(additional.iter())
        {
            let key = physical_key(mount);
            if seen.insert(key) {
                unique.push(mount.clone());
            }
        }
        let order = |first: &[crate::mount_gate::Mount],
                     unique: &[crate::mount_gate::Mount]|
         -> Vec<String> {
            let mut ids = Vec::new();
            let mut seen_ids = std::collections::HashSet::new();
            let mut all: Vec<crate::mount_gate::Mount> = Vec::new();
            all.extend_from_slice(first);
            all.extend_from_slice(unique);
            for mount in all {
                let key = physical_key(&mount);
                if let Some(canonical) = unique
                    .iter()
                    .find(|candidate| physical_key(candidate) == key)
                {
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

/// Sync `anchoredPath` + `stat().isFile()` for one content root
/// (`discoverInstalledContent` in `catalog/index.ts`): resolve the
/// canonical path against the family's game root when the root holds
/// one, falling back to the canonical corpus path. Case-insensitive,
/// reusing [`crate::paths::find_content_path`] and
/// [`crate::roots::game_root_in`]. Lookup errors (ambiguous or
/// escaping paths) count as absent so the caller can report the
/// archive as a missing requirement.
pub fn anchored_file_present(root: &str, family_str: &str, canonical_path: &str) -> bool {
    let fallback = |root: &str, canonical_path: &str| -> bool {
        match crate::paths::find_content_path(root, canonical_path, true) {
            Ok(Some(path)) => path.is_file(),
            _ => false,
        }
    };
    let Some(family) = quake_contracts::content::GameFamily::from_str(family_str) else {
        return fallback(root, canonical_path);
    };
    if let Some(game_root) = crate::roots::game_root_in(std::path::Path::new(root), family) {
        let game_root_str = game_root.to_string_lossy().into_owned();
        let relative = crate::roots::game_relative_path(canonical_path, family);
        if relative.is_empty() {
            // `anchoredPath` returns the game root itself here; the
            // caller stats it as a file and reports it missing.
            return false;
        }
        if let Ok(Some(path)) = crate::paths::find_content_path(&game_root_str, &relative, true) {
            if path.is_file() {
                return true;
            }
        }
    }
    fallback(root, canonical_path)
}

/// Inputs for [`validate_availability_sync`], mirroring the state
/// `discoverInstalledContent` holds per expectation (the
/// `required_content_archives` / `map_witness` / `unresolved_reason`
/// legs). Strings are owned so both the static
/// [`crate::catalog_products::ProductExpectation`] table and dynamic
/// [`DynamicModExpectation`] rows feed the same check.
#[derive(Clone, Debug, Default)]
pub struct AvailabilityValidation {
    /// `ProductExpectation.unresolvedReason` (`None` for every static
    /// row; the Q2 mod message for the dynamic case).
    pub unresolved_reason: Option<String>,
    /// `ProductExpectation.requiredContentArchives`.
    pub required_content_archives: Vec<String>,
    /// Whether the expectation is a remote overlay (skips the
    /// archive and witness legs in TS).
    pub is_remote_overlay: bool,
    /// Corpus root for the required-archive leg.
    pub corpus_root: String,
    /// User root, consulted only for user mods.
    pub user_root: Option<String>,
    /// Whether the expectation is a user-discovered mod.
    pub is_user_mod: bool,
    /// Whether an addon fallback copy exists for the expectation.
    pub has_addon: bool,
    /// Physical addon directory when `has_addon` is true, so required
    /// archives under the addon's content directory resolve cleanly.
    pub addon_root: Option<String>,
    /// Expectation family (`q1`/`q2`/`q3`), for the archive-family
    /// fallback in TS.
    pub expectation_family: String,
    /// `ProductExpectation.contentDirectory`.
    pub content_directory: String,
    /// Whether the corpus loose root exists (`looseRoot !== null`).
    pub loose_root_present: bool,
    /// `ProductExpectation.mapWitness`.
    pub map_witness: Option<String>,
    /// Corpus map winners (`corpusMaps` in TS).
    pub corpus_maps: Vec<SyncContentMap>,
    /// All map winners including user/addon layers (`allMaps` in TS).
    pub all_maps: Vec<SyncContentMap>,
    /// Already-resolved requirements (diagnostics plus missing
    /// required programs in the sync assembly).
    pub base_requirements: Vec<String>,
}

/// `discoverInstalledContent` availability legs for
/// `required_content_archives` / `map_witness` / `unresolved_reason`
/// (`catalog/index.ts:877-899`), sync over [`anchored_file_present`].
/// Order matches TS: base requirements, then each missing required
/// archive, then the content directory, then the map witness. A
/// non-null unresolved reason wins over any requirement list. The
/// witness is compared case-insensitively against corpus maps,
/// unless the product is a user mod or addon-backed, when all maps
/// count. An absent addon fallback path counts as missing; sync
/// assemblies without addon directories leave [`AvailabilityValidation::has_addon`]
/// false and never consult the addon leg.
pub fn validate_availability_sync(input: &AvailabilityValidation) -> SyncAvailability {
    let mut requirements = input.base_requirements.clone();
    if !input.is_remote_overlay {
        for archive in &input.required_content_archives {
            let first = archive.split('/').next().unwrap_or("");
            let archive_family = crate::roots::game_family_for_directory(first)
                .map(|family| match family {
                    quake_contracts::content::GameFamily::Q1 => "q1".to_string(),
                    quake_contracts::content::GameFamily::Q2 => "q2".to_string(),
                    quake_contracts::content::GameFamily::Q3 => "q3".to_string(),
                })
                .unwrap_or_else(|| input.expectation_family.clone());
            let mut present = anchored_file_present(&input.corpus_root, &archive_family, archive);
            if !present && input.is_user_mod {
                if let Some(user_root) = &input.user_root {
                    present = anchored_file_present(user_root, &archive_family, archive);
                }
            }
            if !present && input.has_addon {
                if let Some(addon_root) = &input.addon_root {
                    let prefix = format!("{}/", input.content_directory.to_ascii_lowercase());
                    let archive_lower = archive.to_ascii_lowercase();
                    if let Some(rel) = archive_lower.strip_prefix(&prefix) {
                        let orig_rel = &archive[prefix.len()..];
                        let _ = rel;
                        if let Ok(Some(path)) =
                            crate::paths::find_content_path(addon_root, orig_rel, true)
                        {
                            present = path.is_file();
                        }
                    }
                }
            }
            if !present {
                requirements.push(archive.clone());
            }
        }
    }
    if !input.loose_root_present && !input.is_user_mod && !input.has_addon {
        requirements.push(input.content_directory.clone());
    }
    if !input.is_remote_overlay {
        if let Some(witness) = &input.map_witness {
            let maps = if input.is_user_mod || input.has_addon {
                &input.all_maps
            } else {
                &input.corpus_maps
            };
            let found = maps
                .iter()
                .any(|map| map.path.eq_ignore_ascii_case(witness));
            if !found {
                requirements.push(witness.clone());
            }
        }
    }
    if let Some(reason) = &input.unresolved_reason {
        return SyncAvailability::Unresolved {
            reason: reason.clone(),
        };
    }
    if requirements.is_empty() {
        SyncAvailability::Installed
    } else {
        SyncAvailability::Missing { requirements }
    }
}

fn discover_sibling_directories_sync(
    roots: &[&str],
) -> std::collections::HashMap<String, AddonDirectory> {
    let mut found = std::collections::HashMap::new();
    for root in roots {
        let root_path = std::path::Path::new(root);
        for (family, family_str, canonical) in [
            (quake_contracts::content::GameFamily::Q1, "q1", "q1"),
            (quake_contracts::content::GameFamily::Q2, "q2", "q2"),
        ] {
            let Some(game_root) = crate::roots::game_root_in(root_path, family) else {
                continue;
            };
            let game_root_str = game_root.to_string_lossy().into_owned();
            let rerelease_root = crate::paths::find_content_path(&game_root_str, "rerelease", true)
                .ok()
                .flatten()
                .filter(|p| p.is_dir());
            let mut trees = vec![(game_root, format!("{canonical}/rerelease"))];
            if let Some(rr) = rerelease_root {
                trees.push((rr, canonical.to_string()));
            }
            for (physical_tree, other_prefix) in trees {
                let Ok(entries) = std::fs::read_dir(&physical_tree) else {
                    continue;
                };
                for entry in entries.flatten() {
                    let name = entry.file_name().to_string_lossy().into_owned();
                    let lower = name.to_ascii_lowercase();
                    if ["id1", "baseq2", "baseq3", "rerelease", "save"].contains(&lower.as_str()) {
                        continue;
                    }
                    if !is_valid_addon_name(&name) {
                        continue;
                    }
                    let physical = entry.path();
                    let is_dir = entry.file_type().map(|ft| ft.is_dir()).unwrap_or(false)
                        || (physical
                            .symlink_metadata()
                            .map(|m| m.file_type().is_symlink())
                            .unwrap_or(false)
                            && physical.is_dir());
                    if !is_dir {
                        continue;
                    }
                    let content_directory = format!("{other_prefix}/{name}");
                    let key = content_directory.to_ascii_lowercase();
                    found.entry(key).or_insert_with(|| AddonDirectory {
                        family: family_str.to_string(),
                        name,
                        content_directory,
                        physical: physical.to_string_lossy().into_owned(),
                        title: None,
                    });
                }
            }
        }
    }
    found
}

fn collect_nightdive_addon_roots_sync(
    corpus_root: &str,
    user_root: Option<&str>,
) -> Vec<crate::user_data::NightdiveAddonRoot> {
    let mut roots: Vec<crate::user_data::NightdiveAddonRoot> = Vec::new();
    let mut push = |family: &str, path: std::path::PathBuf| {
        if path.is_dir() {
            let root = resolve_path(&path.to_string_lossy());
            if !roots.iter().any(|existing| existing.root == root) {
                roots.push(crate::user_data::NightdiveAddonRoot {
                    family: family.to_string(),
                    root,
                });
            }
        }
    };
    let mut scan_anchor = |anchor: &str| {
        let anchor_path = std::path::Path::new(anchor);
        push(
            "q1",
            anchor_path.join("Saved Games/Nightdive Studios/Quake"),
        );
        push(
            "q2",
            anchor_path.join("Saved Games/Nightdive Studios/Quake II"),
        );
        for ancestor in anchor_path.ancestors() {
            if ancestor
                .file_name()
                .map(|n| n.to_string_lossy().eq_ignore_ascii_case("steamapps"))
                .unwrap_or(false)
            {
                push(
                    "q1",
                    ancestor.join(
                        "compatdata/2310/pfx/drive_c/users/steamuser/Saved Games/Nightdive Studios/Quake",
                    ),
                );
                push(
                    "q2",
                    ancestor.join(
                        "compatdata/2320/pfx/drive_c/users/steamuser/Saved Games/Nightdive Studios/Quake II",
                    ),
                );
            }
        }
    };
    if let Some(user) = user_root {
        scan_anchor(user);
    }
    scan_anchor(corpus_root);
    if let Some(home) = crate::user_data::home_directory() {
        for r in crate::roots::nightdive_addon_directories(std::path::Path::new(&home)) {
            let fam = match r.family {
                quake_contracts::content::GameFamily::Q1 => "q1",
                quake_contracts::content::GameFamily::Q2 => "q2",
                quake_contracts::content::GameFamily::Q3 => "q3",
            };
            push(fam, r.root);
        }
        for r in crate::user_data::default_addon_content_roots(&home) {
            push(&r.family, std::path::PathBuf::from(r.root));
        }
    }
    roots
}

fn scan_directory_archives_sync(dir_str: &str, family_str: &str) -> Vec<SyncCatalogArchive> {
    let dir = std::path::Path::new(dir_str);
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut found = Vec::new();
    for entry in entries.flatten() {
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if !file_type.is_file() && !(file_type.is_symlink() && entry.path().is_file()) {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        if let Some(format) = archive_format(&name) {
            found.push((
                entry.path().to_string_lossy().into_owned(),
                format.to_string(),
            ));
        }
    }
    found.sort();
    let paths: Vec<String> = found.iter().map(|(path, _)| path.clone()).collect();
    let order = order_game_archives(family_str, &paths);
    order
        .into_iter()
        .map(|index| {
            let (path, format) = &found[index];
            SyncCatalogArchive {
                path: path.clone(),
                format: format.clone(),
            }
        })
        .collect()
}

/// Sync `discoverInstalledContent` assembly: builds a [`SyncInstalledCatalog`]
/// from the corpus tree over `std::fs`. Archives are discovered by
/// walking each product's directory, ordering them with
/// [`order_game_archives`]; maps are gathered from loose `maps/` trees
/// and archive `maps/*.bsp` entries; availability is derived from loose
/// presence plus [`validate_availability_sync`] over the expectation's
/// `required_content_archives` / `map_witness` / `unresolved_reason`
/// and required-program presence along the base chain.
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
    let sibling_roots: Vec<&str> = match &user {
        Some(u) => vec![u.as_str(), corpus.as_str()],
        None => vec![corpus.as_str()],
    };
    let mut addon_directories = discover_sibling_directories_sync(&sibling_roots);
    // Only consult system-wide Nightdive/Steam addon directories when the corpus
    // itself contains at least one installed game anchor (e.g. a real Quake/Steam
    // install), or when the addon roots live under `corpus`/`user`, so synthetic
    // empty `/tmp` fixtures stay isolated while real installs resolve `q64/pak0.pak`!
    let corpus_has_anchor = crate::roots::has_game_anchor(std::path::Path::new(&corpus))
        || user
            .as_deref()
            .map(|u| crate::roots::has_game_anchor(std::path::Path::new(u)))
            .unwrap_or(false);
    let nightdive_roots = if corpus_has_anchor {
        collect_nightdive_addon_roots_sync(&corpus, user.as_deref())
    } else {
        let mut local_only = Vec::new();
        for anchor in sibling_roots.iter() {
            let p = std::path::Path::new(anchor);
            for (fam, rel) in [
                ("q1", "Saved Games/Nightdive Studios/Quake"),
                ("q2", "Saved Games/Nightdive Studios/Quake II"),
            ] {
                let candidate = p.join(rel);
                if candidate.is_dir() {
                    local_only.push(crate::user_data::NightdiveAddonRoot {
                        family: fam.to_string(),
                        root: resolve_path(&candidate.to_string_lossy()),
                    });
                }
            }
        }
        local_only
    };
    let steam_directories = discover_addon_directories(&nightdive_roots);
    for (key, steam) in steam_directories {
        match addon_directories.get_mut(&key) {
            Some(local) => {
                if local.title.is_none() && steam.title.is_some() {
                    local.title = steam.title;
                }
            }
            None => {
                addon_directories.insert(key, steam);
            }
        }
    }

    let mut products: Vec<SyncCatalogProduct> = Vec::new();
    let mut product_archive_programs: Vec<std::collections::HashSet<String>> = Vec::new();
    let mut product_required_programs: Vec<Vec<String>> = Vec::new();
    let mut root_archives: Vec<SyncCatalogArchive> = Vec::new();
    // Collect rerelease root archives (QuakeEX.kpf / Q2Game.kpf) via a fast
    // depth-bounded scan (root/* and root/*/*) instead of walking every loose
    // file in the entire corpus tree.
    let root_iter = std::iter::once(&corpus).chain(user.iter());
    for root in root_iter {
        let mut dirs = vec![(std::path::PathBuf::from(root), 0usize)];
        while let Some((dir, depth)) = dirs.pop() {
            let Ok(entries) = std::fs::read_dir(&dir) else {
                continue;
            };
            for entry in entries.flatten() {
                let Ok(ft) = entry.file_type() else {
                    continue;
                };
                if ft.is_dir() || (ft.is_symlink() && entry.path().is_dir()) {
                    if depth < 3 {
                        dirs.push((entry.path(), depth + 1));
                    }
                } else if ft.is_file() || (ft.is_symlink() && entry.path().is_file()) {
                    let name = entry.file_name();
                    let name_str = name.to_string_lossy();
                    if name_str.eq_ignore_ascii_case("quakeex.kpf")
                        || name_str.eq_ignore_ascii_case("q2game.kpf")
                    {
                        let path = entry.path().to_string_lossy().into_owned();
                        let format = archive_format(&path).unwrap_or("kpf").to_string();
                        if !root_archives.iter().any(|archive| archive.path == path) {
                            root_archives.push(SyncCatalogArchive { path, format });
                        }
                    }
                }
            }
        }
    }
    // Cache opened archive scans across products that share the same physical archive.
    let mut archive_scan_cache: std::collections::HashMap<
        String,
        (Vec<SyncContentMap>, std::collections::HashSet<String>),
    > = std::collections::HashMap::new();
    let mut scan_archive_cached =
        |archive: &SyncCatalogArchive| -> (Vec<SyncContentMap>, std::collections::HashSet<String>) {
            if let Some(cached) = archive_scan_cache.get(&archive.path) {
                return cached.clone();
            }
            let result = match crate::archive_open::open_archive_file(
                &archive.path,
                Some(&archive.format),
            ) {
                Ok(opened) => {
                    let mut found_maps = Vec::new();
                    let mut entry_lowers = std::collections::HashSet::new();
                    for entry in opened.entries().iter().filter(|entry| !entry.is_directory) {
                        let path = &entry.path;
                        let lower = path.to_ascii_lowercase();
                        if path.len() > 5 && lower.starts_with("maps/") && lower.ends_with(".bsp") {
                            found_maps.push(SyncContentMap {
                                path: path.clone(),
                                source: archive.path.clone(),
                                member_index: Some(entry.ordinal),
                            });
                        }
                        entry_lowers.insert(lower);
                    }
                    found_maps.sort_by(|left, right| left.path.cmp(&right.path));
                    (found_maps, entry_lowers)
                }
                Err(_) => (Vec::new(), std::collections::HashSet::new()),
            };
            archive_scan_cache.insert(archive.path.clone(), result.clone());
            result
        };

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
        let loose_root: Option<String> = if corpus_dir.exists() && corpus_dir.is_dir() {
            Some(corpus_dir.to_string_lossy().into_owned())
        } else {
            let mut resolved_dir = None;
            if let Some(game_root) =
                crate::roots::game_root_in(std::path::Path::new(&corpus), game_family)
            {
                let game_root_str = game_root.to_string_lossy().into_owned();
                let relative =
                    crate::roots::game_relative_path(expectation.content_directory, game_family);
                if relative.is_empty() {
                    if game_root.is_dir() {
                        resolved_dir = Some(game_root_str);
                    }
                } else if let Ok(Some(path)) =
                    crate::paths::find_content_path(&game_root_str, &relative, true)
                {
                    if path.is_dir() {
                        resolved_dir = Some(path.to_string_lossy().into_owned());
                    }
                }
            }
            if resolved_dir.is_none() {
                if let Ok(Some(path)) =
                    crate::paths::find_content_path(&corpus, expectation.content_directory, true)
                {
                    if path.is_dir() {
                        resolved_dir = Some(path.to_string_lossy().into_owned());
                    }
                }
            }
            resolved_dir
        };
        let corpus_archives = loose_root
            .as_deref()
            .map(|dir| scan_directory_archives_sync(dir, family_str))
            .unwrap_or_default();

        let mut user_archives: Vec<SyncCatalogArchive> = Vec::new();
        let mut prod_user_root: Option<String> = None;
        if let Some(user_str) = &user {
            if user_str != &corpus {
                let user_dir = std::path::Path::new(user_str).join(expectation.content_directory);
                let resolved_user_dir = if user_dir.exists() && user_dir.is_dir() {
                    Some(user_dir.to_string_lossy().into_owned())
                } else {
                    crate::paths::find_content_path(user_str, expectation.content_directory, true)
                        .ok()
                        .flatten()
                        .filter(|p| p.is_dir())
                        .map(|p| p.to_string_lossy().into_owned())
                };
                if let Some(u_root) = resolved_user_dir {
                    user_archives = scan_directory_archives_sync(&u_root, family_str);
                    prod_user_root = Some(u_root);
                }
            }
        }

        // Sibling-tree and Nightdive/Steam add-on copies act as fallbacks when no
        // corpus loose directory exists (`catalog/index.ts:841-855`).
        let addon = if loose_root.is_none() {
            addon_directories.get(&expectation.content_directory.to_ascii_lowercase())
        } else {
            None
        };
        let addon_root = addon.map(|a| a.physical.clone());
        let addon_archives = addon_root
            .as_deref()
            .map(|dir| scan_directory_archives_sync(dir, family_str))
            .unwrap_or_default();

        let mut all_archives = user_archives.clone();
        all_archives.extend(corpus_archives.clone());
        all_archives.extend(addon_archives.clone());

        let mut archive_programs_set = std::collections::HashSet::new();

        let loose_corpus_maps = loose_root
            .as_deref()
            .map(loose_maps_sync)
            .unwrap_or_default();
        let loose_user_maps = prod_user_root
            .as_deref()
            .map(loose_maps_sync)
            .unwrap_or_default();
        let loose_addon_maps = addon_root
            .as_deref()
            .map(loose_maps_sync)
            .unwrap_or_default();

        let mut corpus_archive_maps: Vec<SyncContentMap> = Vec::new();
        for archive in &corpus_archives {
            let (found_maps, lowers) = scan_archive_cached(archive);
            corpus_archive_maps.extend(found_maps);
            archive_programs_set.extend(lowers);
        }
        let mut user_archive_maps: Vec<SyncContentMap> = Vec::new();
        for archive in &user_archives {
            let (found_maps, lowers) = scan_archive_cached(archive);
            user_archive_maps.extend(found_maps);
            archive_programs_set.extend(lowers);
        }
        let mut addon_archive_maps: Vec<SyncContentMap> = Vec::new();
        for archive in &addon_archives {
            let (found_maps, lowers) = scan_archive_cached(archive);
            addon_archive_maps.extend(found_maps);
            archive_programs_set.extend(lowers);
        }

        let mut corpus_maps: Vec<SyncContentMap> =
            Vec::with_capacity(loose_corpus_maps.len() + corpus_archive_maps.len());
        corpus_maps.extend(loose_corpus_maps.iter().cloned());
        corpus_maps.extend(corpus_archive_maps.iter().cloned());

        let mut maps: Vec<SyncContentMap> = Vec::with_capacity(
            loose_corpus_maps.len()
                + loose_user_maps.len()
                + loose_addon_maps.len()
                + user_archive_maps.len()
                + corpus_archive_maps.len()
                + addon_archive_maps.len(),
        );
        maps.extend(loose_corpus_maps);
        maps.extend(loose_user_maps);
        maps.extend(loose_addon_maps);
        maps.extend(user_archive_maps);
        maps.extend(corpus_archive_maps);
        maps.extend(addon_archive_maps);
        maps.sort_by(|left, right| left.path.cmp(&right.path));

        // Availability (`catalog/index.ts:877-899`): required archives,
        // loose/addon presence, map witness, and unresolved reason.
        // Required programs are checked afterward along the `base_product` chain!
        let validation = AvailabilityValidation {
            unresolved_reason: expectation
                .unresolved_reason
                .map(|reason| reason.to_string()),
            required_content_archives: expectation
                .required_content_archives
                .iter()
                .map(|archive| archive.to_string())
                .collect(),
            is_remote_overlay: false,
            corpus_root: corpus.clone(),
            user_root: user.clone(),
            is_user_mod: false,
            has_addon: addon_root.is_some(),
            addon_root: addon_root.clone(),
            expectation_family: family_str.to_string(),
            content_directory: expectation.content_directory.to_string(),
            loose_root_present: loose_root.is_some(),
            map_witness: expectation.map_witness.map(|witness| witness.to_string()),
            corpus_maps,
            all_maps: maps.clone(),
            base_requirements: Vec::new(),
        };
        let availability = validate_availability_sync(&validation);
        product_archive_programs.push(archive_programs_set);
        product_required_programs.push(
            expectation
                .required_programs
                .iter()
                .map(|program| program.to_string())
                .collect(),
        );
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
            user_root: prod_user_root,
            user_archives,
            addon_root,
            addon_archives,
            maps,
            diagnostics: Vec::new(),
            availability,
        });
    }
    // Base-chain missing propagation + base-chain `required_programs` check
    // (`catalog/index.ts:959-994`):
    // 1. Propagate missing bases first so missing base content reports `"base product <id>"`.
    // 2. Check `required_programs` along each product's `base_product` chain.
    // 3. Propagate again in case a base product itself was missing its program.
    let by_expectation: std::collections::HashMap<String, usize> = products
        .iter()
        .enumerate()
        .map(|(index, product)| (product.expectation_id.clone(), index))
        .collect();
    let propagate_missing_bases = |products: &mut Vec<SyncCatalogProduct>| {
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
    };
    propagate_missing_bases(&mut products);

    let product_has_program = |prod_index: usize, program: &str| -> bool {
        let lower = program.to_ascii_lowercase();
        if product_archive_programs[prod_index].contains(&lower) {
            return true;
        }
        let prod = &products[prod_index];
        for root in prod
            .loose_root
            .iter()
            .chain(prod.user_root.iter())
            .chain(prod.addon_root.iter())
        {
            if loose_has_sync(root, program) {
                return true;
            }
        }
        false
    };

    let mut missing_program_updates: Vec<(usize, Vec<String>)> = Vec::new();
    for index in 0..products.len() {
        if products[index].availability != SyncAvailability::Installed {
            continue;
        }
        if product_required_programs[index].is_empty() {
            continue;
        }
        let mut chain: Vec<usize> = Vec::new();
        let mut seen = std::collections::HashSet::new();
        let mut current = Some(index);
        while let Some(curr_idx) = current {
            if !seen.insert(curr_idx) {
                break;
            }
            chain.push(curr_idx);
            current = products[curr_idx]
                .base_product
                .as_ref()
                .and_then(|base_id| by_expectation.get(base_id).copied());
        }
        let mut missing = Vec::new();
        for program in &product_required_programs[index] {
            if !chain
                .iter()
                .any(|&link_idx| product_has_program(link_idx, program))
            {
                missing.push(program.clone());
            }
        }
        if !missing.is_empty() {
            missing_program_updates.push((index, missing));
        }
    }
    for (index, missing) in missing_program_updates {
        products[index].availability = SyncAvailability::Missing {
            requirements: missing,
        };
    }
    propagate_missing_bases(&mut products);

    let catalog = SyncInstalledCatalog {
        corpus_root: corpus,
        generation,
        products,
        root_archives,
    };
    catalog.validate()?;
    Ok(catalog)
}

/// Discovered Nightdive or user/corpus add-on metadata returned by [`append_discovered_addons_sync`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SyncDiscoveredAddon {
    pub expectation_id: String,
    pub title: String,
    pub family: String,
    pub edition: String,
    pub slug: String,
}

fn is_canonical_catalog_directory(lower: &str) -> bool {
    matches!(
        lower,
        "id1"
            | "hipnotic"
            | "rogue"
            | "dopa"
            | "mg1"
            | "mg3"
            | "ctf"
            | "qw"
            | "q64"
            | "quake64"
            | "baseq2"
            | "xatrix"
            | "lmctf"
            | "mg2"
            | "n64"
            | "baseq3"
            | "missionpack"
            | "demota"
            | "rerelease"
            | "save"
            | "saves"
            | "console"
            | "settings"
            | "addons"
            | "logs"
            | "screenshots"
    )
}

fn extract_mapdb_episode_title(bytes: &[u8], slug_lower: &str) -> Option<String> {
    let val: serde_json::Value = serde_json::from_slice(bytes).ok()?;
    let episodes = val.get("episodes")?.as_array()?;
    for ep in episodes {
        let obj = ep.as_object()?;
        let dir_match = obj
            .get("dir")
            .or_else(|| obj.get("id"))
            .and_then(|v| v.as_str())
            .is_some_and(|d| d.eq_ignore_ascii_case(slug_lower));
        if dir_match || episodes.len() == 1 {
            if let Some(name) = obj.get("name").and_then(|v| v.as_str()) {
                let trimmed = name.trim();
                if !trimmed.is_empty() && !trimmed.starts_with('$') {
                    return Some(trimmed.to_string());
                }
            }
        }
    }
    None
}

/// Discover installed Nightdive (`addons.json` / Steam compatdata / Saved Games) and
/// user/corpus sibling add-on directories across Q1, Q2, and Q3, appending Classic and
/// Rerelease [`SyncCatalogProduct`] entries to `catalog.products` when the corresponding
/// base game is installed and the add-on ships at least one `.bsp` map.
pub fn append_discovered_addons_sync(
    catalog: &mut SyncInstalledCatalog,
    corpus_root: &str,
    user_root: Option<&str>,
) -> Vec<SyncDiscoveredAddon> {
    let corpus = if corpus_root.is_empty() {
        catalog.corpus_root.clone()
    } else {
        resolve_path(corpus_root)
    };
    if corpus.is_empty() {
        return Vec::new();
    }
    let user = user_root.filter(|u| !u.is_empty()).map(resolve_path);

    let is_base_installed = |base_id: &str| -> bool {
        catalog
            .products
            .iter()
            .any(|p| p.expectation_id == base_id && p.availability == SyncAvailability::Installed)
    };
    let q1_classic_ok = is_base_installed("q1-classic-id1");
    let q1_rerelease_ok = is_base_installed("q1-rerelease-id1");
    let q2_classic_ok = is_base_installed("q2-classic-baseq2");
    let q2_rerelease_ok = is_base_installed("q2-rerelease-baseq2");
    let q3_base_ok = is_base_installed("q3-baseq3");
    if !q1_classic_ok && !q1_rerelease_ok && !q2_classic_ok && !q2_rerelease_ok && !q3_base_ok {
        return Vec::new();
    }

    #[derive(Default)]
    struct AddonCandidateDirs {
        display_dir: String,
        user_dir: Option<String>,
        corpus_dir: Option<String>,
        nightdive_dir: Option<String>,
        title: Option<String>,
    }

    // Keyed by `(family, slug_lower)` in deterministic BTreeMap order.
    let mut candidates: std::collections::BTreeMap<(String, String), AddonCandidateDirs> =
        std::collections::BTreeMap::new();

    if let Some(u) = &user {
        if u != &corpus {
            for addon in discover_sibling_directories_sync(&[u.as_str()]).into_values() {
                let slug = addon.name.to_ascii_lowercase();
                if is_canonical_catalog_directory(&slug) || !is_valid_addon_name(&addon.name) {
                    continue;
                }
                let entry =
                    candidates
                        .entry((addon.family, slug))
                        .or_insert_with(|| AddonCandidateDirs {
                            display_dir: addon.name,
                            ..AddonCandidateDirs::default()
                        });
                if entry.user_dir.is_none() {
                    entry.user_dir = Some(addon.physical);
                }
            }
            if let Some(q3_user_root) = crate::roots::game_root_in(
                std::path::Path::new(u),
                quake_contracts::content::GameFamily::Q3,
            ) {
                if let Ok(entries) = std::fs::read_dir(&q3_user_root) {
                    for dir_entry in entries.flatten() {
                        let name = dir_entry.file_name().to_string_lossy().into_owned();
                        let slug = name.to_ascii_lowercase();
                        if is_canonical_catalog_directory(&slug) || !is_valid_addon_name(&name) {
                            continue;
                        }
                        let physical = dir_entry.path();
                        if !physical.is_dir() {
                            continue;
                        }
                        let entry =
                            candidates
                                .entry(("q3".to_string(), slug))
                                .or_insert_with(|| AddonCandidateDirs {
                                    display_dir: name,
                                    ..AddonCandidateDirs::default()
                                });
                        if entry.user_dir.is_none() {
                            entry.user_dir = Some(physical.to_string_lossy().into_owned());
                        }
                    }
                }
            }
        }
    }

    for addon in discover_sibling_directories_sync(&[corpus.as_str()]).into_values() {
        let slug = addon.name.to_ascii_lowercase();
        if is_canonical_catalog_directory(&slug) || !is_valid_addon_name(&addon.name) {
            continue;
        }
        let entry = candidates
            .entry((addon.family, slug))
            .or_insert_with(|| AddonCandidateDirs {
                display_dir: addon.name,
                ..AddonCandidateDirs::default()
            });
        if entry.corpus_dir.is_none() {
            entry.corpus_dir = Some(addon.physical);
        }
    }
    if let Some(q3_corpus_root) = crate::roots::game_root_in(
        std::path::Path::new(&corpus),
        quake_contracts::content::GameFamily::Q3,
    ) {
        if let Ok(entries) = std::fs::read_dir(&q3_corpus_root) {
            for dir_entry in entries.flatten() {
                let name = dir_entry.file_name().to_string_lossy().into_owned();
                let slug = name.to_ascii_lowercase();
                if is_canonical_catalog_directory(&slug) || !is_valid_addon_name(&name) {
                    continue;
                }
                let physical = dir_entry.path();
                if !physical.is_dir() {
                    continue;
                }
                let entry = candidates
                    .entry(("q3".to_string(), slug))
                    .or_insert_with(|| AddonCandidateDirs {
                        display_dir: name,
                        ..AddonCandidateDirs::default()
                    });
                if entry.corpus_dir.is_none() {
                    entry.corpus_dir = Some(physical.to_string_lossy().into_owned());
                }
            }
        }
    }

    let sibling_roots: Vec<&str> = match &user {
        Some(u) => vec![u.as_str(), corpus.as_str()],
        None => vec![corpus.as_str()],
    };
    let corpus_has_anchor = crate::roots::has_game_anchor(std::path::Path::new(&corpus))
        || user
            .as_deref()
            .map(|u| crate::roots::has_game_anchor(std::path::Path::new(u)))
            .unwrap_or(false);
    let nightdive_roots = if corpus_has_anchor {
        collect_nightdive_addon_roots_sync(&corpus, user.as_deref())
    } else {
        let mut local_only = Vec::new();
        for anchor in &sibling_roots {
            let p = std::path::Path::new(anchor);
            for (fam, rel) in [
                ("q1", "Saved Games/Nightdive Studios/Quake"),
                ("q2", "Saved Games/Nightdive Studios/Quake II"),
            ] {
                let candidate = p.join(rel);
                if candidate.is_dir() {
                    local_only.push(crate::user_data::NightdiveAddonRoot {
                        family: fam.to_string(),
                        root: resolve_path(&candidate.to_string_lossy()),
                    });
                }
            }
        }
        local_only
    };
    for steam in discover_addon_directories(&nightdive_roots).into_values() {
        let slug = steam.name.to_ascii_lowercase();
        if is_canonical_catalog_directory(&slug) || !is_valid_addon_name(&steam.name) {
            continue;
        }
        let entry = candidates
            .entry((steam.family, slug))
            .or_insert_with(|| AddonCandidateDirs {
                display_dir: steam.name,
                ..AddonCandidateDirs::default()
            });
        if entry.nightdive_dir.is_none() {
            entry.nightdive_dir = Some(steam.physical);
        }
        if entry.title.is_none() && steam.title.is_some() {
            entry.title = steam.title;
        }
    }

    // Also pull `addons.json` titles for corpus/user sibling add-ons even if the Nightdive
    // Saved Games folder only holds `addons.json` without a duplicate directory copy.
    let mut nightdive_titles: std::collections::HashMap<(String, String), String> =
        std::collections::HashMap::new();
    for nr in &nightdive_roots {
        for row in crate::q_catalog_addons::read_nightdive_addons(&nr.root) {
            nightdive_titles
                .entry((nr.family.clone(), row.game_directory.to_ascii_lowercase()))
                .or_insert(row.title);
        }
    }

    let scan_archive_maps_and_mapdb =
        |archive: &SyncCatalogArchive, slug_lower: &str| -> (Vec<SyncContentMap>, Option<String>) {
            let Ok(opened) =
                crate::archive_open::open_archive_file(&archive.path, Some(&archive.format))
            else {
                return (Vec::new(), None);
            };
            let mut found_maps = Vec::new();
            let mut mapdb_ordinal = None;
            for entry in opened.entries().iter().filter(|e| !e.is_directory) {
                let norm = entry.path.replace('\\', "/");
                let lower = norm.to_ascii_lowercase();
                if norm.len() > 5 && lower.starts_with("maps/") && lower.ends_with(".bsp") {
                    found_maps.push(SyncContentMap {
                        path: norm,
                        source: archive.path.clone(),
                        member_index: Some(entry.ordinal),
                    });
                } else if lower == "mapdb.json" {
                    mapdb_ordinal = Some(entry.ordinal);
                }
            }
            found_maps.sort_by(|a, b| a.path.cmp(&b.path));
            let mapdb_title = mapdb_ordinal
                .and_then(|ord| opened.read_entry(ord).ok())
                .and_then(|bytes| extract_mapdb_episode_title(&bytes, slug_lower));
            (found_maps, mapdb_title)
        };

    let mut discovered = Vec::new();
    for ((family, slug), cand) in candidates {
        let game_family = match family.as_str() {
            "q1" => quake_contracts::content::GameFamily::Q1,
            "q2" => quake_contracts::content::GameFamily::Q2,
            "q3" => quake_contracts::content::GameFamily::Q3,
            _ => continue,
        };

        let user_archives = cand
            .user_dir
            .as_deref()
            .map(|d| scan_directory_archives_sync(d, &family))
            .unwrap_or_default();
        let corpus_archives = cand
            .corpus_dir
            .as_deref()
            .map(|d| scan_directory_archives_sync(d, &family))
            .unwrap_or_default();
        let loose_user_maps = cand
            .user_dir
            .as_deref()
            .map(loose_maps_sync)
            .unwrap_or_default();
        let loose_corpus_maps = cand
            .corpus_dir
            .as_deref()
            .map(loose_maps_sync)
            .unwrap_or_default();

        // Use Nightdive directory when no corpus directory exists or corpus directory is empty.
        let use_nightdive = cand.corpus_dir.is_none()
            || (corpus_archives.is_empty() && loose_corpus_maps.is_empty());
        let addon_root = if use_nightdive {
            cand.nightdive_dir.clone()
        } else {
            None
        };
        let addon_archives = addon_root
            .as_deref()
            .map(|d| scan_directory_archives_sync(d, &family))
            .unwrap_or_default();
        let loose_addon_maps = addon_root
            .as_deref()
            .map(loose_maps_sync)
            .unwrap_or_default();

        // Populate `loose_root` with corpus directory (or fallback `addon_root` when corpus is absent)
        // so both `CatalogSceneAssetReader` and `SharedSimulation` resolve loose add-on assets & maps.
        let effective_loose_root = cand.corpus_dir.clone().or_else(|| addon_root.clone());

        let mut all_archives = user_archives.clone();
        all_archives.extend(corpus_archives.clone());
        all_archives.extend(addon_archives.clone());

        let mut maps = Vec::new();
        let mut mapdb_title: Option<String> = None;
        for root_dir in [
            cand.user_dir.as_deref(),
            cand.corpus_dir.as_deref(),
            addon_root.as_deref(),
        ]
        .into_iter()
        .flatten()
        {
            if mapdb_title.is_none() {
                if let Ok(bytes) = std::fs::read(std::path::Path::new(root_dir).join("mapdb.json"))
                {
                    mapdb_title = extract_mapdb_episode_title(&bytes, &slug);
                }
            }
        }
        maps.extend(loose_user_maps);
        maps.extend(loose_corpus_maps);
        maps.extend(loose_addon_maps);
        for archive in &all_archives {
            let (arch_maps, arch_title) = scan_archive_maps_and_mapdb(archive, &slug);
            if mapdb_title.is_none() && arch_title.is_some() {
                mapdb_title = arch_title;
            }
            maps.extend(arch_maps);
        }
        maps.sort_by(|a, b| a.path.cmp(&b.path));
        maps.dedup_by(|a, b| a.path.eq_ignore_ascii_case(&b.path) && a.source == b.source);

        if maps.is_empty() {
            continue;
        }

        let desc_title = [
            cand.user_dir.as_deref(),
            cand.corpus_dir.as_deref(),
            cand.nightdive_dir.as_deref(),
        ]
        .into_iter()
        .flatten()
        .find_map(|d| read_mod_description_sync(std::path::Path::new(d)));

        let title = cand
            .title
            .or_else(|| {
                nightdive_titles
                    .get(&(family.clone(), slug.clone()))
                    .cloned()
            })
            .or(desc_title)
            .or(mapdb_title)
            .unwrap_or_else(|| cand.display_dir.clone());

        let mut editions_to_emit: Vec<(&str, &str, String)> = Vec::new();
        match family.as_str() {
            "q1" => {
                if q1_classic_ok {
                    editions_to_emit.push((
                        "classic",
                        "q1-classic-id1",
                        format!("q1/{}", cand.display_dir),
                    ));
                }
                if q1_rerelease_ok {
                    editions_to_emit.push((
                        "rerelease",
                        "q1-rerelease-id1",
                        format!("q1/rerelease/{}", cand.display_dir),
                    ));
                }
            }
            "q2" => {
                if q2_classic_ok {
                    editions_to_emit.push((
                        "classic",
                        "q2-classic-baseq2",
                        format!("q2/{}", cand.display_dir),
                    ));
                }
                if q2_rerelease_ok {
                    editions_to_emit.push((
                        "rerelease",
                        "q2-rerelease-baseq2",
                        format!("q2/rerelease/{}", cand.display_dir),
                    ));
                }
            }
            "q3" if q3_base_ok => {
                editions_to_emit.push((
                    "classic",
                    "q3-baseq3",
                    format!("q3a/{}", cand.display_dir),
                ));
            }
            _ => {}
        }

        for (edition, base_prod, content_directory) in editions_to_emit {
            let expectation_id = format!("{family}-{edition}-addon-{slug}");
            let campaign = format!("addon-{slug}");
            let content_id = quake_contracts::content::create_content_id(
                game_family,
                edition,
                &campaign,
                "installed",
            );
            if !catalog
                .products
                .iter()
                .any(|p| p.expectation_id == expectation_id || p.id == content_id)
            {
                catalog.products.push(SyncCatalogProduct {
                    id: content_id,
                    expectation_id: expectation_id.clone(),
                    family: family.clone(),
                    edition: edition.to_string(),
                    campaign,
                    content_directory,
                    base_product: Some(base_prod.to_string()),
                    archives: all_archives.clone(),
                    loose_root: effective_loose_root.clone(),
                    user_root: cand.user_dir.clone(),
                    user_archives: user_archives.clone(),
                    addon_root: addon_root.clone(),
                    addon_archives: addon_archives.clone(),
                    maps: maps.clone(),
                    diagnostics: Vec::new(),
                    availability: SyncAvailability::Installed,
                });
            }
            discovered.push(SyncDiscoveredAddon {
                expectation_id,
                title: title.clone(),
                family: family.clone(),
                edition: edition.to_string(),
                slug: slug.clone(),
            });
        }
    }
    discovered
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
    let parts: Vec<String> = program
        .to_ascii_lowercase()
        .split('/')
        .map(|s| s.to_string())
        .collect();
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
        if let Ok(opened) =
            crate::archive_open::open_archive_file(&archive.path, Some(&archive.format))
        {
            if opened
                .entries()
                .iter()
                .any(|e| e.path.to_ascii_lowercase() == needle)
            {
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
    for root in product
        .loose_root
        .iter()
        .chain(product.user_root.iter())
        .chain(product.addon_root.iter())
    {
        if loose_has_sync(root, program) {
            return true;
        }
    }
    false
}

/// `missingPrograms` in TS: walk the base chain and collect every
/// `requiredPrograms` entry not found in either its own directory or its
/// base chain's directories/archives.
pub fn missing_programs_sync(
    catalog: &SyncInstalledCatalog,
    product_id: &str,
) -> Result<Vec<String>, String> {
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
        current = p.base_product.as_deref().and_then(|id| {
            catalog
                .products
                .iter()
                .find(|prod| prod.expectation_id == id)
        });
    }
    let expectation: Vec<String> = crate::catalog_products::EXPECTED_PRODUCTS
        .iter()
        .find(|exp| exp.id == expectation_id)
        .map(|exp| {
            exp.required_programs
                .iter()
                .map(|s| s.to_string())
                .collect()
        })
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
    let lowers: Vec<String> = program_names
        .iter()
        .map(|s| s.to_ascii_lowercase())
        .collect();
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

// ---------------------------------------------------------------------------
// TS-named catalog types (`content/catalog/index.ts`)
// ---------------------------------------------------------------------------
//
// `CatalogArchive`, `ContentMap`, `ProductAvailability`, `CatalogProduct`,
// `RemoteContentBase` / `RemoteContentSelection` and `remoteContentProduct`
// under their TS names. `ContentMap` and `ProductAvailability` are aliases
// of the Sync types above (identical fields); the other items add the full
// TS shapes. `archive_order::CatalogArchive` (path + format only, no
// entries) and `catalog_products::CatalogProduct` (flattened source-program
// view) are staged subsets without TS `entries` / `expectation`
// respectively, so they are not reused here; `ProductExpectation` is reused
// from `crate::catalog_products` (the `products.ts` owner).

/// `ContentMap` in `content/catalog/index.ts`: canonical path, physical
/// source, archive member index (`null` for loose files). Alias of
/// [`SyncContentMap`] (the same three fields).
pub type ContentMap = SyncContentMap;

/// `ProductAvailability` in `content/catalog/index.ts`. Alias of
/// [`SyncAvailability`] (the same three variants).
pub type ProductAvailability = SyncAvailability;

/// One `CatalogArchive` entry (`{ path, ordinal, byteLength }`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CatalogArchiveEntry {
    pub path: String,
    pub ordinal: usize,
    pub byte_length: u64,
}

/// `CatalogArchive` in `content/catalog/index.ts`. `format` is the
/// `ArchiveFormat` literal (`"pak"` / `"pk3"` / `"kpf"` / `"zip"`) as a
/// `String`, matching the sibling `archive_order` / `SyncCatalogArchive`
/// convention.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CatalogArchive {
    pub path: String,
    pub format: String,
    pub entries: Vec<CatalogArchiveEntry>,
}

impl CatalogArchive {
    /// `openArchive` + filter to files (the `inspect` construction in
    /// `discoverInstalledContent`).
    pub fn from_open(
        path: String,
        format: String,
        opened: &crate::archive_open::OpenArchive,
    ) -> Self {
        let entries = opened
            .entries()
            .iter()
            .filter(|entry| !entry.is_directory)
            .map(|entry| CatalogArchiveEntry {
                path: entry.path.clone(),
                ordinal: entry.ordinal,
                byte_length: entry.byte_length.max(0) as u64,
            })
            .collect();
        Self {
            path,
            format,
            entries,
        }
    }

    /// `inspect`: open `path` as `format` and build a [`CatalogArchive`].
    pub fn inspect(path: &str, format: &str) -> Result<Self, String> {
        let opened = crate::archive_open::open_archive_file(path, Some(format))
            .map_err(|error| format!("{error:?}"))?;
        Ok(Self::from_open(
            path.to_string(),
            format.to_string(),
            &opened,
        ))
    }
}

/// One product overlay directory (`userContent` / `redirectedContent` /
/// `addonContent` in `CatalogProduct`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CatalogContentDirectory {
    pub root: String,
    pub archives: Vec<CatalogArchive>,
}

/// `CatalogProduct` in `content/catalog/index.ts`. `expectation` reuses
/// `crate::catalog_products::ProductExpectation` (the `products.ts` owner);
/// overlays are `None` where TS has `null` / `undefined`.
#[derive(Clone, Debug, PartialEq)]
pub struct CatalogProduct {
    pub id: String,
    pub expectation: crate::catalog_products::ProductExpectation,
    pub availability: ProductAvailability,
    pub archives: Vec<CatalogArchive>,
    pub loose_root: Option<String>,
    pub user_content: Option<CatalogContentDirectory>,
    pub redirected_content: Option<CatalogContentDirectory>,
    pub addon_content: Option<CatalogContentDirectory>,
    pub maps: Vec<ContentMap>,
    pub diagnostics: Vec<String>,
}

/// `productDirectories` in `content/catalog/index.ts`: redirected, user,
/// corpus (minus overlay-identical paths — the sync `inspect` cache keys by
/// path, matching the TS object-identity `Set`), addon, in that order.
pub fn catalog_product_directories(
    product: &CatalogProduct,
) -> Vec<(Option<String>, Vec<CatalogArchive>)> {
    let overlay_paths =
        |overlay: &Option<CatalogContentDirectory>| -> std::collections::HashSet<String> {
            overlay
                .as_ref()
                .map(|overlay| {
                    overlay
                        .archives
                        .iter()
                        .map(|archive| archive.path.clone())
                        .collect()
                })
                .unwrap_or_default()
        };
    let user_paths = overlay_paths(&product.user_content);
    let redirected_paths = overlay_paths(&product.redirected_content);
    let addon_paths = overlay_paths(&product.addon_content);
    let corpus: Vec<CatalogArchive> = product
        .archives
        .iter()
        .filter(|archive| {
            !user_paths.contains(&archive.path)
                && !redirected_paths.contains(&archive.path)
                && !addon_paths.contains(&archive.path)
        })
        .cloned()
        .collect();
    let mut out = Vec::new();
    if let Some(overlay) = &product.redirected_content {
        out.push((Some(overlay.root.clone()), overlay.archives.clone()));
    }
    if let Some(overlay) = &product.user_content {
        out.push((Some(overlay.root.clone()), overlay.archives.clone()));
    }
    out.push((product.loose_root.clone(), corpus));
    if let Some(overlay) = &product.addon_content {
        out.push((Some(overlay.root.clone()), overlay.archives.clone()));
    }
    out
}

/// `RemoteContentBase` in `content/catalog/index.ts`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RemoteContentBase {
    Q1Quakeworld,
    Q2ClassicBaseq2,
    Q2RereleaseBaseq2,
    Q3Baseq3,
}

impl RemoteContentBase {
    /// Literal `RemoteContentBase` string.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Q1Quakeworld => "q1-quakeworld",
            Self::Q2ClassicBaseq2 => "q2-classic-baseq2",
            Self::Q2RereleaseBaseq2 => "q2-rerelease-baseq2",
            Self::Q3Baseq3 => "q3-baseq3",
        }
    }

    /// Parse a `RemoteContentBase` literal.
    pub fn from_str(value: &str) -> Option<Self> {
        match value {
            "q1-quakeworld" => Some(Self::Q1Quakeworld),
            "q2-classic-baseq2" => Some(Self::Q2ClassicBaseq2),
            "q2-rerelease-baseq2" => Some(Self::Q2RereleaseBaseq2),
            "q3-baseq3" => Some(Self::Q3Baseq3),
            _ => None,
        }
    }
}

/// All `RemoteContentBase` literals.
pub const REMOTE_CONTENT_BASES: [RemoteContentBase; 4] = [
    RemoteContentBase::Q1Quakeworld,
    RemoteContentBase::Q2ClassicBaseq2,
    RemoteContentBase::Q2RereleaseBaseq2,
    RemoteContentBase::Q3Baseq3,
];

/// `RemoteContentSelection` in `content/catalog/index.ts`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RemoteContentSelection {
    pub base: RemoteContentBase,
    pub directory: String,
}

/// `remoteContentSelection` over the typed [`RemoteContentBase`],
/// delegating the safe-directory rules to [`remote_content_selection`].
pub fn remote_content_selection_typed(
    base: RemoteContentBase,
    game_directory: &str,
) -> Result<RemoteContentSelection, String> {
    let (base_str, directory) = remote_content_selection(base.as_str(), game_directory)?;
    let base = RemoteContentBase::from_str(&base_str)
        .ok_or_else(|| format!("Unknown remote base product {base_str}"))?;
    Ok(RemoteContentSelection { base, directory })
}

/// `remoteExpectation` / `remoteContentProduct` in
/// `content/catalog/index.ts`: the known-product inheritance walk, or the
/// synthesized `{base}-mod-{directory}` id. TS defaults `products` to
/// `expectedProducts`; pass
/// [`crate::catalog_products::EXPECTED_PRODUCTS`] for that default.
pub fn remote_content_product(
    selection: &RemoteContentSelection,
    products: &[crate::catalog_products::ProductExpectation],
) -> Result<String, String> {
    let context = remote_content_selection_typed(selection.base, &selection.directory)?;
    let base = products
        .iter()
        .find(|product| product.id == context.base.as_str())
        .ok_or_else(|| format!("Missing remote base product {}", context.base.as_str()))?;
    let directory = format!("{}/{}", dirname(base.content_directory), context.directory);
    if let Some(known) = products.iter().find(|product| {
        product.content_directory.eq_ignore_ascii_case(&directory)
            && product.family == base.family
            && product.edition == base.edition
    }) {
        let mut visited = std::collections::HashSet::new();
        let mut current = Some(known);
        while let Some(entry) = current {
            if visited.contains(entry.id) {
                break;
            }
            if entry.id == base.id {
                return Ok(known.id.to_string());
            }
            visited.insert(entry.id.to_string());
            current = entry
                .base_product
                .and_then(|id| products.iter().find(|product| product.id == id));
        }
        return Err(format!(
            "Remote product {} does not inherit {}",
            known.id, base.id
        ));
    }
    Ok(format!("{}-mod-{}", base.id, context.directory))
}

#[cfg(test)]
mod nightdive_addon_and_base_chain_tests {
    use super::*;

    fn build_test_pak(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut data = vec![0u8; 12];
        let mut dir = Vec::with_capacity(files.len() * 64);
        for (name, bytes) in files {
            let offset = data.len() as u32;
            let length = bytes.len() as u32;
            data.extend_from_slice(bytes);
            let mut entry = [0u8; 64];
            entry[..name.len()].copy_from_slice(name.as_bytes());
            entry[56..60].copy_from_slice(&offset.to_le_bytes());
            entry[60..64].copy_from_slice(&length.to_le_bytes());
            dir.extend_from_slice(&entry);
        }
        let dir_offset = data.len() as u32;
        let dir_len = dir.len() as u32;
        data[0..4].copy_from_slice(b"PACK");
        data[4..8].copy_from_slice(&dir_offset.to_le_bytes());
        data[8..12].copy_from_slice(&dir_len.to_le_bytes());
        data.extend_from_slice(&dir);
        data
    }

    #[test]
    fn discover_sync_resolves_nightdive_q64_addon_and_inherits_base_progs() {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let temp_root = std::env::temp_dir().join(format!("qa_catalog_q64_{stamp}"));
        let corpus = temp_root.join("steamapps/common/Quake");
        let classic_id1 = corpus.join("Id1");
        let rerelease_id1 = corpus.join("rerelease/id1");
        let nightdive_q64 = temp_root
            .join("steamapps/compatdata/2310/pfx/drive_c/users/steamuser/Saved Games/Nightdive Studios/Quake/q64");

        std::fs::create_dir_all(&classic_id1).unwrap();
        std::fs::create_dir_all(&rerelease_id1).unwrap();
        std::fs::create_dir_all(&nightdive_q64).unwrap();

        let id1_pak = build_test_pak(&[("maps/start.bsp", b"BSP!"), ("progs.dat", b"PROGS")]);
        // `q64/pak0.pak` has `maps/start.bsp` and NO `progs.dat` of its own:
        // must inherit `progs.dat` from `q1-classic-id1` / `q1-rerelease-id1`!
        let q64_pak = build_test_pak(&[("maps/start.bsp", b"Q64BSP")]);

        std::fs::write(classic_id1.join("pak0.pak"), &id1_pak).unwrap();
        std::fs::write(classic_id1.join("pak1.pak"), &id1_pak).unwrap();
        std::fs::write(rerelease_id1.join("pak0.pak"), &id1_pak).unwrap();
        std::fs::write(nightdive_q64.join("pak0.pak"), &q64_pak).unwrap();

        let catalog = discover_installed_content_sync(
            corpus.to_str().unwrap(),
            None,
            crate::catalog_products::EXPECTED_PRODUCTS,
            1,
        )
        .expect("catalog discovery succeeds");

        let classic_q64 = catalog
            .products
            .iter()
            .find(|p| p.expectation_id == "q1-classic-quake64")
            .expect("q1-classic-quake64 product");
        let rr_q64 = catalog
            .products
            .iter()
            .find(|p| p.expectation_id == "q1-rerelease-quake64")
            .expect("q1-rerelease-quake64 product");

        assert_eq!(classic_q64.availability, SyncAvailability::Installed);
        assert_eq!(rr_q64.availability, SyncAvailability::Installed);
        assert!(classic_q64.addon_root.is_some());
        assert_eq!(classic_q64.addon_archives.len(), 1);

        let _ = std::fs::remove_dir_all(&temp_root);
    }

    #[test]
    fn append_discovered_addons_sync_discovers_nightdive_and_user_addons_in_both_editions() {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let temp_root = std::env::temp_dir().join(format!("qa_catalog_addons_{stamp}"));
        let corpus = temp_root.join("corpus");
        let user_root = temp_root.join("user");
        let classic_id1 = corpus.join("q1/id1");
        let rerelease_id1 = corpus.join("q1/rerelease/id1");
        let nightdive_q1 = corpus.join("Saved Games/Nightdive Studios/Quake");
        let nightdive_honey = nightdive_q1.join("honey");
        let nightdive_q64 = nightdive_q1.join("q64");
        let user_custom = user_root.join("q1/arcane");
        let user_empty_save = user_root.join("q1/honey");

        std::fs::create_dir_all(&classic_id1).unwrap();
        std::fs::create_dir_all(&rerelease_id1).unwrap();
        std::fs::create_dir_all(&nightdive_honey).unwrap();
        std::fs::create_dir_all(&nightdive_q64).unwrap();
        std::fs::create_dir_all(user_custom.join("maps")).unwrap();
        std::fs::create_dir_all(&user_empty_save).unwrap();

        let id1_pak = build_test_pak(&[("maps/start.bsp", b"BSP!"), ("progs.dat", b"PROGS")]);
        let honey_pak = build_test_pak(&[("maps/honey.bsp", b"HONEYBSP")]);
        let q64_pak = build_test_pak(&[("maps/start.bsp", b"Q64BSP")]);

        std::fs::write(classic_id1.join("pak0.pak"), &id1_pak).unwrap();
        std::fs::write(classic_id1.join("pak1.pak"), &id1_pak).unwrap();
        std::fs::write(rerelease_id1.join("pak0.pak"), &id1_pak).unwrap();
        std::fs::write(nightdive_honey.join("pak0.pak"), &honey_pak).unwrap();
        std::fs::write(nightdive_q64.join("pak0.pak"), &q64_pak).unwrap();
        std::fs::write(
            nightdive_q1.join("addons.json"),
            r#"{"addons":[{"id":"honey","gamedir":"honey","name":"Honey"},{"id":"q64","gamedir":"q64","name":"Quake 64"}]}"#,
        )
        .unwrap();
        std::fs::write(user_custom.join("maps/ad_sepulcher.bsp"), b"ADBSP").unwrap();

        let mut catalog = discover_installed_content_sync(
            corpus.to_str().unwrap(),
            Some(user_root.to_str().unwrap()),
            crate::catalog_products::EXPECTED_PRODUCTS,
            0,
        )
        .expect("discover base catalog");

        let addons = append_discovered_addons_sync(
            &mut catalog,
            corpus.to_str().unwrap(),
            Some(user_root.to_str().unwrap()),
        );
        catalog.validate().expect("catalog identity remains unique");

        // Canonical `q64` must be skipped; `honey` and `arcane` must appear in both classic & rerelease!
        assert!(!addons.iter().any(|a| a.slug == "q64"));
        let honey_classic = addons
            .iter()
            .find(|a| a.expectation_id == "q1-classic-addon-honey")
            .expect("q1-classic-addon-honey");
        let honey_rr = addons
            .iter()
            .find(|a| a.expectation_id == "q1-rerelease-addon-honey")
            .expect("q1-rerelease-addon-honey");
        assert_eq!(honey_classic.title, "Honey");
        assert_eq!(honey_rr.title, "Honey");

        let arcane_classic = catalog
            .require("q1-classic-addon-arcane")
            .expect("q1-classic-addon-arcane installed");
        assert_eq!(
            arcane_classic.base_product.as_deref(),
            Some("q1-classic-id1")
        );
        assert!(arcane_classic
            .maps
            .iter()
            .any(|m| m.path == "maps/ad_sepulcher.bsp"));

        let _ = std::fs::remove_dir_all(&temp_root);
    }
}
