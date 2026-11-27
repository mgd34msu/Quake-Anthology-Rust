// SPDX-License-Identifier: GPL-2.0-or-later
//! Relative resource path validation.
//! Port of `content/mounts/paths.ts` (`normalizeResourcePath`,
//! `pathWithinRoot`, `isMissingFile`, `findContentPath` — the last as a
//! synchronous walk; TS injects its `list` for tests).

/// `normalizeResourcePath` in `content/mounts/paths.ts`.
pub fn normalize_resource_path(path: &str) -> Result<String, String> {
    let normalized = path.replace('\\', "/");
    let invalid = normalized.is_empty()
        || normalized.contains('\0')
        || has_drive_prefix(&normalized)
        || normalized
            .split('/')
            .any(|part| part.is_empty() || part == "." || part == "..");
    if invalid {
        return Err(format!("Invalid relative resource path: {path}"));
    }
    Ok(normalized)
}

fn has_drive_prefix(path: &str) -> bool {
    let bytes = path.as_bytes();
    bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':'
}

/// `modelImagePath` in `render/scene/models/image-path.ts`. Embedded model
/// image names are content-root relative, including sibling-directory
/// references.
pub fn model_image_path(name: &str) -> Result<String, String> {
    let path = name.replace('\\', "/");
    if path.contains('\0') || has_drive_prefix(&path) {
        return Err(format!("Invalid model image path: {name}"));
    }
    let mut parts: Vec<&str> = Vec::new();
    for part in path.split('/') {
        if part.is_empty() {
            return Err(format!("Invalid model image path: {name}"));
        }
        if part == "." {
            continue;
        }
        if part == ".." {
            if parts.pop().is_none() {
                return Err(format!("Model image escapes content root: {name}"));
            }
        } else {
            parts.push(part);
        }
    }
    normalize_resource_path(&parts.join("/"))
        .map_err(|_| format!("Invalid model image path: {name}"))
}

// ---------------------------------------------------------------------------
// Root containment. Port of `src/content/mounts/paths.ts`
// (`pathWithinRoot`, `isMissingFile`).

use std::path::PathBuf;

/// `pathWithinRoot`: join a normalized resource path inside a root,
/// rejecting escapes.
pub fn path_within_root(root: &str, path: &str) -> Result<PathBuf, String> {
    let normalized = normalize_resource_path(path)?;
    let destination = PathBuf::from(root).join(&normalized);
    let root_parts = split_components(root);
    let dest_parts = split_components(destination.to_str().unwrap_or(""));
    if !dest_parts.starts_with(&root_parts) {
        return Err(format!("Resource escapes content root: {path}"));
    }
    let relative = &dest_parts[root_parts.len()..];
    if relative.iter().any(|part| part == "..") {
        return Err(format!("Resource escapes content root: {path}"));
    }
    Ok(destination)
}

fn split_components(path: &str) -> Vec<String> {
    path.split('/')
        .filter(|part| !part.is_empty() && *part != ".")
        .map(|part| part.to_string())
        .collect()
}

/// `isMissingFile`: ENOENT or ENOTDIR.
pub fn is_missing_file(error: &std::io::Error) -> bool {
    matches!(
        error.kind(),
        std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory
    )
}

/// `findContentPath`: resolve spelling on case-sensitive hosts,
/// rejecting ambiguous case collisions and symlink escapes.
/// Returns `None` for missing paths; the returned path keeps the
/// non-canonical spelling (TS returns `current`, not `canonical`).
pub fn find_content_path(
    root: &str,
    path: &str,
    case_insensitive: bool,
) -> Result<Option<PathBuf>, String> {
    let parts = normalize_resource_path(path)?;
    let canonical_root = match PathBuf::from(root).canonicalize() {
        Ok(root) => root,
        Err(error) if is_missing_file(&error) => return Ok(None),
        Err(error) => return Err(error.to_string()),
    };
    let mut current = PathBuf::from(root);
    for part in parts.split('/') {
        if case_insensitive {
            match std::fs::read_dir(&current) {
                Ok(entries) => {
                    let mut matching: Vec<PathBuf> = Vec::new();
                    let mut exact: Option<PathBuf> = None;
                    for entry in entries {
                        let entry = entry.map_err(|error| error.to_string())?;
                        let name = entry.file_name();
                        let name = name.to_str().unwrap_or("").to_string();
                        if name == part {
                            exact = Some(entry.path());
                        }
                        if name.to_lowercase() == part.to_lowercase() {
                            matching.push(entry.path());
                        }
                    }
                    if let Some(exact) = exact {
                        current = exact;
                    } else if matching.len() > 1 {
                        return Err(format!("Ambiguous content path: {path}"));
                    } else if matching.len() == 1 {
                        current = matching.into_iter().next().unwrap();
                    } else {
                        return Ok(None);
                    }
                }
                Err(error) if is_missing_file(&error) => return Ok(None),
                Err(error) => return Err(error.to_string()),
            }
        } else {
            current.push(part);
        }
    }
    let canonical = match current.canonicalize() {
        Ok(canonical) => canonical,
        Err(error) if is_missing_file(&error) => return Ok(None),
        Err(error) => return Err(error.to_string()),
    };
    if canonical.strip_prefix(&canonical_root).is_err() {
        return Err(format!("Content symlink escapes root: {path}"));
    }
    Ok(Some(current))
}
