// SPDX-License-Identifier: GPL-2.0-or-later
//! Archive entry paths.
//! Port of `src/content/archive/types.ts` (`tryNormalizeEntryPath`,
//! `compareEntryPath`, `checkRange`).

/// A range check failure.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ArchiveRangeError {
    pub source: String,
    pub offset: i64,
    pub message: String,
}

impl std::fmt::Display for ArchiveRangeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.source, self.message)
    }
}

/// `checkRange`: the range must fit inside the source.
pub fn check_range(
    source: &str,
    size: i64,
    offset: i64,
    length: i64,
) -> Result<(), ArchiveRangeError> {
    if offset < 0 || length < 0 || offset > size - length {
        return Err(ArchiveRangeError {
            source: source.to_string(),
            offset,
            message: format!("range of {length} bytes exceeds {size}-byte source"),
        });
    }
    Ok(())
}

/// `tryNormalizeEntryPath`: empty and "." segments collapse as the
/// original engines' lookups do. Returns None for members that can never
/// be addressed safely.
pub fn try_normalize_entry_path(path: &str) -> Option<String> {
    let separated = path.replace('\\', "/");
    if separated.contains('\0') || separated.contains(':') {
        return None;
    }
    let mut parts: Vec<&str> = Vec::new();
    for part in separated.split('/') {
        if part.is_empty() || part == "." {
            continue;
        }
        if part == ".." {
            if parts.is_empty() {
                return None;
            }
            parts.pop();
        } else {
            parts.push(part);
        }
    }
    if parts.is_empty() {
        return None;
    }
    let mut normalized = parts.join("/");
    if separated.ends_with('/') {
        normalized.push('/');
    }
    Some(normalized)
}

/// `normalizeEntryPath`.
pub fn normalize_entry_path(path: &str) -> Result<String, String> {
    try_normalize_entry_path(path).ok_or_else(|| format!("Unsafe archive member path: {path:?}"))
}

/// `compareEntryPath`: normalize then apply a comparison mode.
pub fn compare_entry_path(path: &str, comparison: &str) -> Result<String, String> {
    let normalized = normalize_entry_path(path)?;
    match comparison {
        "case-insensitive" => Ok(normalized.to_lowercase()),
        "exact" => Ok(normalized),
        _ => Ok(normalized.chars().map(|c| c.to_ascii_lowercase()).collect()),
    }
}
