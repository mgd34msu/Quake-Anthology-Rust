// SPDX-License-Identifier: GPL-2.0-or-later
//! App archive + arena catalog kernels. Pure core of
//! `src/app/bootstrap/cvar-archives.ts` and `base-arena-catalog.ts`.

/// Archive file version.
pub const ARCHIVE_VERSION: i32 = 1;
/// Archive commands kept as data.
pub const ARCHIVE_COMMANDS: [&str; 7] =
    ["seta", "set", "sets", "setu", "bind", "unbind", "unbindall"];
/// Audio preferences version.
pub const AUDIO_VERSION: i32 = 1;
/// Audio volume bounds.
pub const VOLUME_MIN: f64 = 0.0;
pub const VOLUME_MAX: f64 = 1.0;

/// Cvar archive path: segments joined with `/`.
pub fn archive_path(owner: &[&str]) -> String {
    format!("cvars/{}.json", owner.join("/"))
}

/// Is an archive command.
pub fn is_archive_command(command: &str) -> bool {
    ARCHIVE_COMMANDS.contains(&command.to_lowercase().as_str())
}

/// Archive data text: keep variable/binding lines only.
pub fn archive_data_text(text: &str, is_command: impl Fn(&str) -> bool) -> String {
    let mut kept: Vec<String> = Vec::new();
    for raw_line in text.split(['\n', '\r']) {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() || trimmed.starts_with("//") {
            continue;
        }
        let mut quoted = false;
        let mut chained = false;
        for character in trimmed.chars() {
            if character == '"' {
                quoted = !quoted;
            } else if character == ';' && !quoted {
                chained = true;
            }
        }
        let first = trimmed.split_whitespace().next().unwrap_or("");
        let bare_variable = is_bare_variable(trimmed) && !is_command(first);
        if quoted
            || chained
            || (!ARCHIVE_COMMANDS.contains(&first.to_lowercase().as_str()) && !bare_variable)
        {
            continue;
        }
        kept.push(trimmed.to_string());
    }
    if kept.is_empty() {
        String::new()
    } else {
        format!("{}\n", kept.join("\n"))
    }
}

/// Bare `name "value"` variable line.
pub fn is_bare_variable(line: &str) -> bool {
    let mut parts = line.splitn(2, ' ');
    let name = parts.next().unwrap_or("");
    let rest = parts.next().unwrap_or("");
    !name.is_empty()
        && !name.contains('"')
        && !name.contains(';')
        && rest.len() >= 2
        && rest.starts_with('"')
        && rest.ends_with('"')
        && !rest[1..rest.len() - 1].contains('"')
        && !rest[1..rest.len() - 1].contains(';')
}

/// Audio device validity: null or non-empty without NUL.
pub fn device_valid(device: Option<&str>) -> bool {
    match device {
        None => true,
        Some(name) => !name.is_empty() && !name.contains('\0'),
    }
}

/// Audio volume validity: finite 0..1.
pub fn volume_valid(volume: f64) -> bool {
    volume.is_finite() && (VOLUME_MIN..=VOLUME_MAX).contains(&volume)
}

/// Audio preferences valid (version 1 + valid fields).
pub fn audio_valid(version: i32, device: Option<&str>, effects: f64, music: f64) -> bool {
    version == AUDIO_VERSION && device_valid(device) && volume_valid(effects) && volume_valid(music)
}

/// Arena entry (parsed).
#[derive(Clone, Debug, PartialEq)]
pub struct ArenaEntry {
    pub number: i32,
    pub map: String,
    pub title: String,
    pub bots: Vec<String>,
    pub special: String,
    pub selection: i32,
    pub frag_limit: i32,
    pub time_limit: i32,
}

/// Map-name validity for arena entries.
pub fn valid_map_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '/' || c == '-')
}

/// Regular arena count: groups of four non-special singles.
pub fn regular_count(single_count: usize) -> usize {
    (single_count / 4) * 4
}

/// Arena selection: training -4, final regularCount, else the number.
pub fn arena_selection(special: &str, number: i32, regular: i32) -> i32 {
    let lowered = special.to_lowercase();
    if lowered == "training" {
        -4
    } else if lowered == "final" {
        regular
    } else {
        number
    }
}

/// Frag limit default: 10 when both limits are zero.
pub fn frag_limit(frag: i32, time: i32) -> i32 {
    if frag == 0 && time == 0 {
        10
    } else {
        frag
    }
}

/// Arena map path.
pub fn arena_map_path(name: &str) -> String {
    format!("maps/{name}.bsp")
}

/// Bots split on whitespace.
pub fn arena_bots(field: &str) -> Vec<String> {
    field
        .split_whitespace()
        .map(|item| item.to_string())
        .collect()
}

/// Arena lookup by map: lowercase, strip `maps/` and `.bsp`.
pub fn arena_for_map(arenas: &[ArenaEntry], map: &str) -> Option<ArenaEntry> {
    let mut path = map.to_lowercase();
    path = path.strip_prefix("maps/").unwrap_or(&path).to_string();
    path = path.strip_suffix(".bsp").unwrap_or(&path).to_string();
    let target = format!("maps/{path}.bsp");
    arenas
        .iter()
        .find(|arena| arena.map.to_lowercase() == target)
        .cloned()
}

#[cfg(test)]
mod app_archives_tests {
    use super::*;

    #[test]
    fn archive_gate() {
        assert_eq!(ARCHIVE_VERSION, 1);
        assert_eq!(archive_path(&["source", "q3"]), "cvars/source/q3.json");
        assert!(is_archive_command("SETA"));
        assert!(!is_archive_command("cat"));
        assert_eq!(
            archive_data_text("// comment\nseta cheats 1\nbind x +moveup\n; chained\nset name \"a;b\"\nbare \"val\"\n", |_| false),
            "seta cheats 1\nbind x +moveup\nset name \"a;b\"\nbare \"val\"\n"
        );
        assert_eq!(archive_data_text("", |_| false), "");
        assert!(is_bare_variable("name \"value\""));
        assert!(!is_bare_variable("set name value"));
    }

    #[test]
    fn audio() {
        assert!(audio_valid(1, None, 0.5, 0.5));
        assert!(audio_valid(1, Some("dev"), 0.0, 1.0));
        assert!(!audio_valid(2, None, 0.5, 0.5));
        assert!(!audio_valid(1, Some(""), 0.5, 0.5));
        assert!(!audio_valid(1, None, -0.1, 0.5));
        assert!(!audio_valid(1, None, 1.1, 0.5));
        assert!(!audio_valid(1, None, f64::NAN, 0.5));
    }

    #[test]
    fn catalog() {
        assert!(valid_map_name("maps/base3"));
        assert!(!valid_map_name("bad name!"));
        assert_eq!(regular_count(9), 8);
        assert_eq!(regular_count(4), 4);
        assert_eq!(arena_selection("training", 3, 12), -4);
        assert_eq!(arena_selection("final", 3, 12), 12);
        assert_eq!(arena_selection("", 3, 12), 3);
        assert_eq!(frag_limit(0, 0), 10);
        assert_eq!(frag_limit(20, 0), 20);
        assert_eq!(arena_map_path("base3"), "maps/base3.bsp");
        assert_eq!(arena_bots("a b  c"), vec!["a", "b", "c"]);
        let arenas = vec![ArenaEntry {
            number: 0,
            map: "maps/base3.bsp".to_string(),
            title: "Base3".to_string(),
            bots: vec![],
            special: String::new(),
            selection: 0,
            frag_limit: 10,
            time_limit: 0,
        }];
        assert!(arena_for_map(&arenas, "base3").is_some());
        assert!(arena_for_map(&arenas, "MAPS/BASE3.BSP").is_some());
        assert!(arena_for_map(&arenas, "unknown").is_none());
    }
}
