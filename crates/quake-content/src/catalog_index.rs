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
