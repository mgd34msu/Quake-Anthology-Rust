// SPDX-License-Identifier: GPL-2.0-or-later
//! Contained relative-path validation.
//! Pure core of `src/core/files/contained.ts` (`containedFileParts`):
//! a path must be relative and stay inside its storage directory.
//! The descriptor-anchored filesystem walk stays host-side.

/// Splits a relative path into parts, or fails if it escapes.
pub fn contained_file_parts(name: &str) -> Result<Vec<String>, String> {
    let parts: Vec<&str> = name.split('/').collect();
    if name.is_empty()
        || name.contains('\\')
        || name.contains('\0')
        || name.contains(':')
        || parts
            .iter()
            .any(|part| part.is_empty() || *part == "." || *part == "..")
    {
        return Err("File path must be relative and stay inside its storage directory".to_string());
    }
    Ok(parts.iter().map(|part| part.to_string()).collect())
}
