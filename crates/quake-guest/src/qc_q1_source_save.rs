// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 source save gating.
//! Port of the source checks in
//! `src/compat/qc/q1-source-save.ts`: singleplayer NetQuake
//! gating, comment sanitization, map/skill/player agreement,
//! and lightstyle defaults.

/// Source options gate for capture/restoration.
#[derive(Clone, Debug, PartialEq)]
pub struct Q1SourceOptions {
    pub kind: String,
    pub max_clients: i32,
    pub mode: String,
    pub loading: bool,
    pub skill: i32,
    pub map_path: String,
}

/// Singleplayer NetQuake gate (`captureQ1SourceSave`).
pub fn check_capture_gate(options: &Q1SourceOptions) -> Result<(), String> {
    if options.kind != "netquake" || options.max_clients != 1 || options.mode != "singleplayer" {
        return Err("Original Quake saves require a singleplayer NetQuake source".to_string());
    }
    Ok(())
}

/// Restoration gate (`restoreQ1SourceSave`).
pub fn check_restore_gate(options: &Q1SourceOptions) -> Result<(), String> {
    if options.kind != "netquake"
        || options.max_clients != 1
        || options.mode != "singleplayer"
        || options.loading
    {
        return Err(
            "Original Quake restoration requires a precached singleplayer NetQuake candidate"
                .to_string(),
        );
    }
    Ok(())
}

/// Comment sanitization: whitespace to underscores.
pub fn sanitize_comment(comment: &str) -> String {
    comment
        .chars()
        .map(|ch| if ch.is_whitespace() { '_' } else { ch })
        .collect()
}

/// Map path: strip the leading `maps/` and trailing `.bsp`.
pub fn map_name(path: &str) -> String {
    let path = path.strip_prefix("maps/").unwrap_or(path);
    path.strip_suffix(".bsp").unwrap_or(path).to_string()
}

/// Saved-vs-candidate agreement: map, skill, at least the world
/// and player edicts present.
pub fn check_save_match(
    options: &Q1SourceOptions,
    save_map: &str,
    save_skill: i32,
    entity_count: usize,
    first_lengths: (usize, usize),
) -> Result<(), String> {
    if save_map != map_name(&options.map_path)
        || save_skill != options.skill
        || entity_count < 2
        || first_lengths.0 == 0
        || first_lengths.1 == 0
    {
        return Err(
            "Original Quake save does not match the candidate map, skill or player".to_string(),
        );
    }
    Ok(())
}

/// Lightstyle default: empty patterns become `"m"`.
pub fn light_style(pattern: &str) -> String {
    if pattern.is_empty() {
        "m".to_string()
    } else {
        pattern.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn options() -> Q1SourceOptions {
        Q1SourceOptions {
            kind: "netquake".to_string(),
            max_clients: 1,
            mode: "singleplayer".to_string(),
            loading: false,
            skill: 2,
            map_path: "maps/start.bsp".to_string(),
        }
    }

    #[test]
    fn save_gates() {
        assert!(check_capture_gate(&options()).is_ok());
        let mut bad = options();
        bad.mode = "multiplayer".to_string();
        assert!(check_capture_gate(&bad).is_err());
        assert!(check_restore_gate(&options()).is_ok());
        let mut bad = options();
        bad.loading = true;
        assert!(check_restore_gate(&bad).is_err());
        assert_eq!(sanitize_comment("hello world"), "hello_world");
        assert_eq!(map_name("maps/level1.bsp"), "level1");
        assert_eq!(map_name("level1"), "level1");
        assert!(check_save_match(&options(), "start", 2, 2, (1, 1)).is_ok());
        assert!(check_save_match(&options(), "other", 2, 2, (1, 1)).is_err());
        assert!(check_save_match(&options(), "start", 2, 1, (1, 1)).is_err());
        assert_eq!(light_style(""), "m");
        assert_eq!(light_style("a"), "a");
    }
}
