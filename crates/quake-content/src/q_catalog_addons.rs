// SPDX-License-Identifier: GPL-2.0-or-later
//! Catalog addon kernels. Pure core of
//! `src/content/catalog/addons.ts`, `equipment.ts`.

/// Quaddicted catalog URL.
pub const QUADDICTED_URL: &str =
    "https://www.quaddicted.com/api/v1/?q=%2Btags%3A%22game%3Dquake%22%20%2Btags%3A%22game_mode%3Dsingleplayer%22&fl=sha256,tags,urls,bytes,install";
/// Equipment provider refs.
pub const EQUIPMENT_PROVIDERS: [(&str, &str); 4] = [
    ("threewave", "q1:equipment/threewave-grapple"),
    ("ctf", "q2:equipment/ctf-grapple"),
    ("lmctf", "q2:equipment/lmctf-grapple"),
    ("handGrenades", "q2:equipment/hand-grenades"),
];
/// Engine install dirs.
pub const ENGINE_DIRS: [&str; 7] = ["maps", "progs", "gfx", "sound", "music", "env", "textures"];

/// One row of a Nightdive `addons.json` (`NightdiveAddon`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NightdiveAddon {
    pub id: String,
    pub game_directory: String,
    pub title: String,
}

/// `readNightdiveAddons` in `src/content/catalog/addons.ts`: read `addons.json` beside an addon root,
/// returning an empty list when the file is missing or unparseable (sync FS read).
pub fn read_nightdive_addons(root: &str) -> Vec<NightdiveAddon> {
    let path = std::path::Path::new(root).join("addons.json");
    let bytes = match std::fs::read(&path) {
        Ok(bytes) => bytes,
        Err(_) => return Vec::new(),
    };
    let value: serde_json::Value = match serde_json::from_slice(&bytes) {
        Ok(value) => value,
        Err(_) => return Vec::new(),
    };
    parse_nightdive_addons(&value)
}

/// `parseNightdiveAddons`.
pub fn parse_nightdive_addons(value: &serde_json::Value) -> Vec<NightdiveAddon> {
    let Some(rows) = value.get("addons").and_then(serde_json::Value::as_array) else {
        return Vec::new();
    };
    let mut result = Vec::new();
    for row in rows {
        let Some(record) = row.as_object() else { continue };
        let Some(game_directory) = record.get("gamedir").and_then(serde_json::Value::as_str) else { continue };
        if !valid_game_directory(game_directory) {
            continue;
        }
        let id = record.get("id").and_then(serde_json::Value::as_str).filter(|id| !id.is_empty()).unwrap_or(game_directory);
        let title = record
            .get("name")
            .and_then(serde_json::Value::as_str)
            .filter(|name| !name.trim().is_empty())
            .unwrap_or(game_directory);
        result.push(NightdiveAddon { id: id.to_string(), game_directory: game_directory.to_string(), title: title.to_string() });
    }
    result
}

/// `^[a-zA-Z0-9][a-zA-Z0-9._+-]*$`.
fn valid_game_directory(name: &str) -> bool {
    let mut chars = name.chars();
    match chars.next() {
        Some(first) if first.is_ascii_alphanumeric() => {}
        _ => return false,
    }
    chars.all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '_' | '+' | '-'))
}

/// Addon tags by prefix: `name=` stripped.
pub fn addon_tags(tags: &[String], name: &str) -> Vec<String> {
    let prefix = format!("{name}=");
    tags.iter()
        .filter(|tag| tag.starts_with(&prefix))
        .map(|tag| tag[prefix.len()..].to_string())
        .collect()
}
/// Normalize a prefix value: strip `{base}/`, leading/trailing slashes.
pub fn path_prefix(value: &str) -> String {
    let mut path = value.strip_prefix("{base}/").unwrap_or(value).to_string();
    path = path.strip_prefix('/').unwrap_or(&path).to_string();
    path = path.strip_suffix('/').unwrap_or(&path).to_string();
    if path.is_empty() {
        String::new()
    } else if value.ends_with('/') {
        format!("{path}/")
    } else {
        path
    }
}
/// Install path: id1/ prefix for engine dirs or bare files.
pub fn install_path(path: &str) -> String {
    let first = path.split('/').next().unwrap_or("");
    if ENGINE_DIRS.contains(&first) || !path.contains('/') {
        format!("id1/{path}")
    } else {
        path.to_string()
    }
}
/// Dependency expression valid: `'name>=ver'` quoted comparisons.
pub fn dependency_expr_ok(expression: &str) -> bool {
    !expression.trim().is_empty() && expression.contains('\'')
}
/// Equipment provider lookup.
pub fn equipment_provider(name: &str) -> Option<&'static str> {
    EQUIPMENT_PROVIDERS
        .iter()
        .find(|entry| entry.0 == name)
        .map(|entry| entry.1)
}

/// Addon package (`AddonPackage` in `src/content/catalog/addons.ts`).
#[derive(Clone, Debug, PartialEq)]
pub struct AddonPackage {
    pub digest: String,
    pub sha256: String,
    pub title: String,
    pub filename: String,
    pub group: String,
    pub bytes: i64,
    pub url: String,
    pub tags: Vec<String>,
    pub starts: Vec<String>,
    pub game_directory: String,
    pub mappings: Vec<(String, Option<String>)>,
    pub unavailable: Option<String>,
}

/// `resolveAddonPackages`: depth-first dependency order with cycle,
/// availability, and version-expression checks.
pub fn resolve_addon_packages(
    catalog: &[AddonPackage],
    selected: &AddonPackage,
) -> Result<Vec<AddonPackage>, String> {
    fn visit(
        catalog: &[AddonPackage],
        item: &AddonPackage,
        result: &mut Vec<AddonPackage>,
        visiting: &mut Vec<String>,
    ) -> Result<(), String> {
        if result.iter().any(|existing| existing.sha256 == item.sha256) {
            return Ok(());
        }
        if visiting.contains(&item.sha256) {
            return Err(format!("Cyclic add-on dependency: {}", item.title));
        }
        if let Some(unavailable) = &item.unavailable {
            return Err(format!("{}: {unavailable}", item.title));
        }
        visiting.push(item.sha256.clone());
        let dependencies = addon_tags(&item.tags, "dependency");
        let expressions = addon_tags(&item.tags, "depends");
        if !expressions.is_empty() && dependencies.is_empty() {
            for expression in &expressions {
                let matches = dependency_expression(expression);
                if matches.is_empty() {
                    return Err(format!("Unsupported dependency requirement: {expression}"));
                }
                for (name, operator, version) in matches {
                    let dependency = catalog.iter().find(|candidate| {
                        addon_tags(&candidate.tags, "provides").iter().any(|provided| {
                            let (provided_name, provided_version) = match provided
                                .strip_prefix('\'')
                                .and_then(|rest| rest.strip_suffix('\''))
                            {
                                Some(inner) => match inner.split_once('=') {
                                    Some((n, v)) => (n.to_string(), v.to_string()),
                                    None => return false,
                                },
                                None => match provided.split_once('=') {
                                    Some((n, v)) => (n.to_string(), v.to_string()),
                                    None => return false,
                                },
                            };
                            if provided_name != name {
                                return false;
                            }
                            let compared = compare_versions(&provided_version, &version);
                            match operator.as_str() {
                                "=" => compared == 0,
                                ">=" => compared >= 0,
                                "<=" => compared <= 0,
                                ">" => compared > 0,
                                _ => compared < 0,
                            }
                        })
                    });
                    let Some(dependency) = dependency else {
                        return Err(format!("Missing dependency: {expression}"));
                    };
                    visit(catalog, dependency, result, visiting)?;
                }
            }
        }
        for name in &dependencies {
            let dependency = catalog
                .iter()
                .find(|candidate| candidate.filename == format!("{name}.zip") || candidate.filename == *name || candidate.sha256 == *name);
            let Some(dependency) = dependency else {
                return Err(format!("Missing dependency: {name}"));
            };
            visit(catalog, dependency, result, visiting)?;
        }
        visiting.remove(visiting.iter().position(|sha| *sha == item.sha256).unwrap());
        result.push(item.clone());
        Ok(())
    }
    let mut result = Vec::new();
    let mut visiting = Vec::new();
    visit(catalog, selected, &mut result, &mut visiting)?;
    Ok(result)
}

/// Parse `'name>=ver'` comparisons out of a dependency expression.
fn dependency_expression(expression: &str) -> Vec<(String, String, String)> {
    let mut matches = Vec::new();
    let mut rest = expression;
    while let Some(open) = rest.find('\'') {
        let after_open = &rest[open + 1..];
        let Some(close) = after_open.find('\'') else {
            break;
        };
        let inner = &after_open[..close];
        for operator in [">=", "<=", "=", ">", "<"] {
            if let Some(index) = inner.find(operator) {
                let (name, version) = inner.split_at(index);
                let version = &version[operator.len()..];
                if !name.is_empty()
                    && name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '+' | '-'))
                    && !version.is_empty()
                    && version.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '+' | '-'))
                {
                    matches.push((name.to_string(), operator.to_string(), version.to_string()));
                }
                break;
            }
        }
        rest = &after_open[close + 1..];
    }
    matches
}

/// Natural version compare: numeric runs compare numerically.
fn compare_versions(left: &str, right: &str) -> i32 {
    let left_parts = version_parts(left);
    let right_parts = version_parts(right);
    for index in 0..left_parts.len().max(right_parts.len()) {
        let empty = VersionPart::Text(String::new());
        let a = left_parts.get(index).unwrap_or(&empty);
        let b = right_parts.get(index).unwrap_or(&empty);
        let compared = match (a, b) {
            (VersionPart::Number(x), VersionPart::Number(y)) => x.cmp(y),
            (VersionPart::Number(_), VersionPart::Text(_)) => std::cmp::Ordering::Less,
            (VersionPart::Text(_), VersionPart::Number(_)) => std::cmp::Ordering::Greater,
            (VersionPart::Text(x), VersionPart::Text(y)) => x.cmp(y),
        };
        if compared != std::cmp::Ordering::Equal {
            return match compared {
                std::cmp::Ordering::Less => -1,
                std::cmp::Ordering::Greater => 1,
                std::cmp::Ordering::Equal => 0,
            };
        }
    }
    0
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum VersionPart {
    Number(i64),
    Text(String),
}

fn version_parts(version: &str) -> Vec<VersionPart> {
    let mut parts = Vec::new();
    let mut current = String::new();
    let mut numeric = false;
    let mut flush = |parts: &mut Vec<VersionPart>, current: &mut String, numeric: bool| {
        if current.is_empty() {
            return;
        }
        if numeric {
            parts.push(VersionPart::Number(current.parse().unwrap_or(0)));
        } else {
            parts.push(VersionPart::Text(current.clone()));
        }
        current.clear();
    };
    for c in version.chars() {
        if c.is_ascii_digit() {
            if !numeric && !current.is_empty() {
                flush(&mut parts, &mut current, false);
            }
            numeric = true;
            current.push(c);
        } else if c.is_alphabetic() {
            if numeric && !current.is_empty() {
                let parsed = current.parse::<i64>().unwrap_or(0);
                parts.push(VersionPart::Number(parsed));
                current.clear();
            }
            numeric = false;
            current.push(c);
        } else {
            flush(&mut parts, &mut current, numeric);
            numeric = false;
        }
    }
    flush(&mut parts, &mut current, numeric);
    parts
}

fn strings(value: &serde_json::Value) -> Result<Vec<String>, String> {
    let Some(items) = value.as_array() else {
        return Err("Invalid Quaddicted string list".to_string());
    };
    let mut result = Vec::with_capacity(items.len());
    for item in items {
        let Some(text) = item.as_str() else {
            return Err("Invalid Quaddicted string list".to_string());
        };
        result.push(text.to_string());
    }
    Ok(result)
}

fn parse_map_path(path: &str) -> bool {
    path.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '+' | '.' | '/' | '-'))
        && !path.contains("..")
}

fn extract_game_directory(commandline: &str) -> Result<String, String> {
    let mut game_directory = "id1".to_string();
    let mut parts = commandline.split_whitespace().peekable();
    while let Some(part) = parts.next() {
        if part == "-game" {
            if let Some(next) = parts.peek() {
                let next = *next;
                parts.next();
                if next.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '+' | '-')) {
                    game_directory = next.to_string();
                }
            }
        }
    }
    if game_directory == "." || game_directory == ".." {
        return Err(format!("Invalid game directory: {game_directory}"));
    }
    Ok(game_directory)
}

/// `parseAddonCatalog` in `src/content/catalog/addons.ts`.
/// `skipped` receives the reason for each skipped row.
pub fn parse_addon_catalog(
    value: &serde_json::Value,
    skipped: &mut dyn FnMut(String),
) -> Result<Vec<AddonPackage>, String> {
    let Some(rows) = value.as_array() else {
        return Err("Invalid Quaddicted catalog".to_string());
    };
    let mut result = Vec::new();
    for row in rows {
        match parse_addon_row(row) {
            Ok(Some(package)) => result.push(package),
            Ok(None) => {}
            Err(reason) => skipped(reason),
        }
    }
    Ok(result)
}

fn parse_addon_row(row: &serde_json::Value) -> Result<Option<AddonPackage>, String> {
    let Some(record) = row.as_object() else {
        return Err("Invalid Quaddicted package".to_string());
    };
    let tags = strings(record.get("tags").unwrap_or(&serde_json::Value::Null))?;
    let filename = addon_tags(&tags, "filename").into_iter().next();
    if !tags.iter().any(|tag| tag == "game=quake")
        || !tags.iter().any(|tag| tag == "game_mode=singleplayer")
        || filename.is_none()
        || !filename.as_deref().unwrap().ends_with(".zip")
    {
        return Ok(None);
    }
    let filename = filename.unwrap();
    let sha256 = record["sha256"].as_str().ok_or_else(|| format!("Invalid Quaddicted package identity: {filename}"))?.to_string();
    if sha256.len() != 64 || !sha256.chars().all(|c| c.is_ascii_digit() || ('a'..='f').contains(&c)) {
        return Err(format!("Invalid Quaddicted package identity: {filename}"));
    }
    let bytes = record["bytes"].as_i64().ok_or_else(|| format!("Invalid Quaddicted package identity: {filename}"))?;
    if bytes <= 0 {
        return Err(format!("Invalid Quaddicted package identity: {filename}"));
    }
    let urls = strings(record.get("urls").unwrap_or(&serde_json::Value::Null))?;
    let mut url = None;
    for candidate in urls {
        if !candidate.starts_with("https://") {
            continue;
        }
        let rest = &candidate["https://".len()..];
        let host_end = rest.find('/').unwrap_or(rest.len());
        let host = &rest[..host_end];
        let path = &rest[host_end..];
        if host != "www.quaddicted.com" || !path.starts_with(&format!("/files/by-sha256/{}/{}", &sha256[..2], sha256)) {
            continue;
        }
        url = Some(candidate);
        break;
    }
    let Some(url) = url else {
        return Ok(None);
    };
    let commandline = addon_tags(&tags, "commandline").join(" ");
    let game_directory = extract_game_directory(&commandline)?;
    let mut unavailable: Option<String> = None;
    for token in commandline.split_whitespace() {
        if matches!(token, "-hipnotic" | "-rogue" | "-quoth") {
            unavailable = Some("Requires a source gameplay option not yet supported by this installer".to_string());
            break;
        }
    }
    let mut mappings: Vec<(String, Option<String>)> = Vec::new();
    let install = record.get("install");
    let install_result: Result<(), String> = (|| {
        let Some(install) = install else {
            return Err("No authored installation metadata".to_string());
        };
        let Some(install) = install.as_object() else {
            return Err("No authored installation metadata".to_string());
        };
        let mapping = install.get("extractmapping");
        if let Some(mapping) = mapping.and_then(serde_json::Value::as_object) {
            for (from, to) in mapping {
                match to {
                    serde_json::Value::Null => mappings.push((path_prefix(from), None)),
                    serde_json::Value::String(to) => mappings.push((path_prefix(from), Some(path_prefix(to)))),
                    _ => return Err("Unsupported extraction mapping".to_string()),
                }
            }
        } else if let Some(extract) = install.get("extract").and_then(serde_json::Value::as_str) {
            mappings.push((String::new(), Some(path_prefix(extract))));
        } else {
            return Err("No authored extraction mapping".to_string());
        }
        Ok(())
    })();
    if let Err(reason) = install_result {
        unavailable = Some(reason);
    }
    Ok(Some(AddonPackage {
        digest: format!("sha256:{sha256}"),
        sha256,
        title: addon_tags(&tags, "title").into_iter().next().unwrap_or_else(|| filename.clone()),
        filename: filename.clone(),
        group: addon_tags(&tags, "release_group")
            .into_iter()
            .next()
            .unwrap_or_else(|| filename.trim_end_matches(".zip").to_string()),
        bytes,
        url,
        starts: addon_tags(&tags, "startmap").into_iter().filter(|path| parse_map_path(path)).collect(),
        tags,
        game_directory,
        mappings,
        unavailable,
    }))
}

/// `^qd_[a-f0-9]{20}_[a-f0-9]{20}$` on the last path segment
/// (`managedAddonHidden`/`managedAddonTitle` in
/// `src/content/catalog/addons.ts`).
pub fn is_managed_addon_directory(directory: &str) -> bool {
    let last = directory.split('/').next_back().unwrap_or("");
    let Some(rest) = last.strip_prefix("qd_") else {
        return false;
    };
    let Some((left, right)) = rest.split_once('_') else {
        return false;
    };
    let hex = |value: &str| value.len() == 20 && value.chars().all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase());
    // TS regex is lowercase-hex only.
    let lower_hex = |value: &str| value.len() == 20 && value.chars().all(|c| c.is_ascii_digit() || ('a'..='f').contains(&c));
    hex(left) && lower_hex(right) && left.chars().all(|c| c.is_ascii_digit() || ('a'..='f').contains(&c))
}

/// `managedAddonHidden` in `src/content/catalog/addons.ts` (sync):
/// a managed content directory is hidden when
/// `root/.addons/removed/<directory>` exists. Non-managed directories
/// are never hidden; a missing marker means not hidden.
pub fn managed_addon_hidden(root: &str, directory: &str) -> Result<bool, String> {
    if !is_managed_addon_directory(directory) {
        return Ok(false);
    }
    quake_foundation::contained_file_parts(directory)?;
    let marker = std::path::Path::new(root).join(".addons").join("removed").join(directory);
    match std::fs::metadata(&marker) {
        Ok(_) => Ok(true),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error.to_string()),
    }
}

/// `managedAddonTitle` in `src/content/catalog/addons.ts` (sync):
/// the `.quaddicted.json` title for a managed content directory.
pub fn managed_addon_title(root: &str, content_directory: &str) -> Result<Option<String>, String> {
    if !is_managed_addon_directory(content_directory) {
        return Ok(None);
    }
    let path = std::path::Path::new(root).join(content_directory).join(".quaddicted.json");
    let bytes = match std::fs::read(&path) {
        Ok(bytes) => bytes,
        Err(_) => return Ok(None),
    };
    let value: serde_json::Value = match serde_json::from_slice(&bytes) {
        Ok(value) => value,
        Err(_) => return Ok(None),
    };
    Ok(value.get("title").and_then(serde_json::Value::as_str).map(String::from))
}

#[cfg(test)]
mod q_catalog_addons_tests {
    use super::*;

    #[test]
    fn tags() {
        let tags = vec![
            "game=quake".to_string(),
            "filename=a.zip".to_string(),
            "filename=b.zip".to_string(),
        ];
        assert_eq!(addon_tags(&tags, "filename"), vec!["a.zip", "b.zip"]);
        assert_eq!(addon_tags(&tags, "missing"), Vec::<String>::new());
        assert_eq!(path_prefix("{base}/id1/"), "id1/");
        assert_eq!(path_prefix("/id1/"), "id1/");
        assert_eq!(path_prefix("{base}/"), "");
        assert_eq!(install_path("maps/e1m1.bsp"), "id1/maps/e1m1.bsp");
        assert_eq!(install_path("E1M1.BSP"), "id1/E1M1.BSP");
        assert_eq!(install_path("addons/x/y.bsp"), "addons/x/y.bsp");
    }

    #[test]
    fn catalog_parse() {
        let sha = "a".repeat(64);
        let value = serde_json::json!([{
            "sha256": sha,
            "bytes": 42,
            "tags": [
                "game=quake",
                "game_mode=singleplayer",
                "filename=episode.zip"
            ],
            "urls": [format!("https://www.quaddicted.com/files/by-sha256/{}/{}/episode.zip", &sha[..2], sha)],
            "install": {"extract": "id1"}
        }, {
            "not": "a-package"
        }]);
        let mut skipped = 0;
        let packages = parse_addon_catalog(&value, &mut |_| skipped += 1).unwrap();
        assert_eq!(packages.len(), 1);
        assert_eq!(packages[0].filename, "episode.zip");
        assert_eq!(packages[0].bytes, 42);
        assert_eq!(packages[0].game_directory, "id1");
        assert_eq!(skipped, 1);
    }

    #[test]
    fn equipment() {
        assert_eq!(EQUIPMENT_PROVIDERS.len(), 4);
        assert_eq!(equipment_provider("ctf"), Some("q2:equipment/ctf-grapple"));
        assert_eq!(equipment_provider("nope"), None);
        assert!(dependency_expr_ok("'a>=1'"));
        assert!(!dependency_expr_ok(""));
        assert!(QUADDICTED_URL.starts_with("https://www.quaddicted.com/"));
    }

    fn package(title: &str, sha: &str, filename: &str, tags: &[&str]) -> AddonPackage {
        AddonPackage {
            digest: String::new(),
            sha256: sha.to_string(),
            title: title.to_string(),
            filename: filename.to_string(),
            group: String::new(),
            bytes: 0,
            url: String::new(),
            tags: tags.iter().map(|tag| tag.to_string()).collect(),
            starts: Vec::new(),
            game_directory: "id1".to_string(),
            mappings: Vec::new(),
            unavailable: None,
        }
    }

    #[test]
    fn resolve_order() {
        let base = package("Base", "aa", "base.zip", &[]);
        let extra = package("Extra", "bb", "extra.zip", &["provides='lib=1.0'"]);
        let selected = package("Top", "cc", "top.zip", &["depends='lib>=0.9'"]);
        let resolved = resolve_addon_packages(&[base.clone(), extra.clone()], &selected).unwrap();
        assert_eq!(resolved.len(), 2);
        assert_eq!(resolved[0].title, "Extra");
        assert_eq!(resolved[1].title, "Top");
    }

    #[test]
    fn resolve_named_dependency() {
        let base = package("Base", "aa", "base.zip", &[]);
        let selected = package("Top", "cc", "top.zip", &["dependency=base"]);
        let resolved = resolve_addon_packages(&[base.clone()], &selected).unwrap();
        assert_eq!(resolved[0].title, "Base");
        let missing = package("Top", "cc", "top.zip", &["dependency=missing"]);
        assert!(resolve_addon_packages(&[base.clone()], &missing).is_err());
    }

    #[test]
    fn resolve_cycle_and_unavailable() {
        let a = package("A", "aa", "a.zip", &["dependency=b"]);
        let b = package("B", "bb", "b.zip", &["dependency=a"]);
        let selected = package("Top", "cc", "top.zip", &["dependency=a"]);
        assert!(resolve_addon_packages(&[a.clone(), b.clone()], &selected).is_err());
        let gone = AddonPackage { unavailable: Some("gone".into()), ..package("Gone", "dd", "g.zip", &[]) };
        assert!(resolve_addon_packages(&[], &gone).is_err());
    }

    #[test]
    fn nightdive_addons() {
        let value = serde_json::json!({
            "addons": [
                {"id": "a1", "gamedir": "hipnotic", "name": "Hipnotic"},
                {"gamedir": "rogue", "name": "   "},
                {"id": "", "gamedir": "mg3", "name": "  padded  "},
                {"gamedir": "-bad", "name": "Bad"},
                {"gamedir": "bad dir", "name": "Bad"},
                "not-a-record",
                {"gamedir": 3, "name": "Bad"},
            ]
        });
        let addons = parse_nightdive_addons(&value);
        assert_eq!(addons.len(), 3);
        assert_eq!(addons[0], NightdiveAddon { id: "a1".into(), game_directory: "hipnotic".into(), title: "Hipnotic".into() });
        // Missing id falls back to gamedir; blank name falls back to gamedir.
        assert_eq!(addons[1], NightdiveAddon { id: "rogue".into(), game_directory: "rogue".into(), title: "rogue".into() });
        // Padded name is kept verbatim (only blank names fall back).
        assert_eq!(addons[2].title, "  padded  ");
        assert!(parse_nightdive_addons(&serde_json::json!({})).is_empty());
        assert!(parse_nightdive_addons(&serde_json::json!({"addons": "x"})).is_empty());
        assert!(parse_nightdive_addons(&serde_json::json!([])).is_empty());
    }

    #[test]
    fn version_compare() {
        assert_eq!(compare_versions("1.0", "1.0"), 0);
        assert!(compare_versions("1.10", "1.9") > 0);
        assert!(compare_versions("2.0beta", "2.0") > 0);
        assert!(compare_versions("2.0", "2.0beta") < 0);
    }
}
