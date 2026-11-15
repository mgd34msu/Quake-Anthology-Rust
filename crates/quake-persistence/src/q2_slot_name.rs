// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 save slot names and level names.
//! Pure core of `src/persistence/q2-save-folder.ts`
//! (`q2SaveSlotName`, `q2LevelName`, `parseQ2MapCommand`,
//! `q2MapCommand`) plus the native-save helpers
//! (`withExtension`, inside-root check) from
//! `src/settings/native-saves.ts`.

/// Map name pattern: `^[A-Za-z0-9_][A-Za-z0-9_-]*$`.
pub fn valid_name_pattern(name: &str) -> bool {
    let mut chars = name.chars();
    match chars.next() {
        Some(c) if c.is_ascii_alphanumeric() || c == '_' => {}
        _ => return false,
    }
    chars.all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

/// Level name from a map path (`maps/` prefix and `.bsp` stripped).
pub fn q2_level_name(map: &str) -> Result<String, String> {
    let name = map.strip_prefix("maps/").unwrap_or(map);
    let name = if name.to_lowercase().ends_with(".bsp") {
        &name[..name.len() - 4]
    } else {
        name
    };
    if !valid_name_pattern(name) {
        return Err(format!("map {map} cannot be named in a save folder"));
    }
    Ok(name.to_string())
}

/// Save slot name the original accepts.
pub fn q2_save_slot_name(name: &str) -> Result<String, String> {
    let slot = if name.to_lowercase().ends_with(".sav") {
        &name[..name.len() - 4]
    } else {
        name
    };
    if slot.is_empty() || slot.len() > 64 {
        return Err("Bad savedir.".to_string());
    }
    if slot.contains("..")
        || slot.chars().any(|c| matches!(c, '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|' | '\0'))
    {
        return Err("Bad savedir.".to_string());
    }
    if slot.to_lowercase() == "current" {
        return Err("Can't save to 'current'".to_string());
    }
    Ok(slot.to_string())
}


/// `q2SaveComment` in `persistence/q2-save-folder.ts`
/// (`"%2i:%i%i %2i/%2i  "` and the level name; autosaves read
/// `ENTERING name`). Truncated to 31 bytes like the 32-byte buffer.
pub fn q2_save_comment(
    level_name: &str,
    autosave: bool,
    hour: u32,
    minute: u32,
    month: u32,
    day: u32,
) -> String {
    let text = if autosave {
        format!("ENTERING {level_name}")
    } else {
        format!(
            "{:>2}:{}{} {:>2}/{:>2}  {level_name}",
            hour,
            minute / 10,
            minute % 10,
            month,
            day
        )
    };
    text.chars().take(31).collect()
}

/// Parsed map command: `mapname`, `*mapname`, or `mapname$spawnpoint`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MapCommand {
    pub map: String,
    pub spawn_point: String,
}

pub fn parse_q2_map_command(command: &str) -> Result<MapCommand, String> {
    let text = command.strip_prefix('*').unwrap_or(command);
    let (map, spawn_point) = match text.find('$') {
        Some(dollar) => (&text[..dollar], &text[dollar + 1..]),
        None => (text, ""),
    };
    if map.contains('+') || !valid_name_pattern(map) {
        return Err(format!("save names an unsupported map command: {command}"));
    }
    Ok(MapCommand {
        map: format!("maps/{map}.bsp"),
        spawn_point: spawn_point.to_string(),
    })
}

/// Map command from a map path and spawn point.
pub fn q2_map_command(map: &str, spawn_point: &str) -> Result<String, String> {
    let level = q2_level_name(map)?;
    if spawn_point.is_empty() {
        Ok(level)
    } else {
        Ok(format!("{level}${spawn_point}"))
    }
}

/// Append `.sav` when missing (case-insensitive).
pub fn with_extension(name: &str) -> String {
    if name.to_lowercase().ends_with(".sav") {
        name.to_string()
    } else {
        format!("{name}.sav")
    }
}

/// Whether `path` is strictly inside `root` (no leading `../`).
pub fn inside_root(root: &str, path: &str) -> bool {
    // Compare path components: resolve both lexically (no FS access).
    let root_parts: Vec<&str> = root.split('/').filter(|p| !p.is_empty()).collect();
    let path_parts: Vec<&str> = path.split('/').filter(|p| !p.is_empty()).collect();
    if path_parts.len() <= root_parts.len() {
        return false;
    }
    if path_parts[..root_parts.len()] != root_parts[..] {
        return false;
    }
    !path_parts[root_parts.len()..].iter().any(|p| *p == "..")
}

#[cfg(test)]
mod q2_slot_name_tests {
    use super::*;

    #[test]
    fn slot_names() {
        assert_eq!(q2_save_slot_name("slot1"), Ok("slot1".to_string()));
        assert_eq!(q2_save_slot_name("slot1.sav"), Ok("slot1".to_string()));
        assert_eq!(q2_save_slot_name("slot1.SAV"), Ok("slot1".to_string()));
        assert!(q2_save_slot_name("").is_err());
        assert!(q2_save_slot_name("a/b").is_err());
        assert!(q2_save_slot_name("..").is_err());
        assert!(q2_save_slot_name("current").is_err());
        assert!(q2_save_slot_name("CURRENT").is_err());
        assert_eq!(q2_save_slot_name(&"x".repeat(64)).is_ok(), true);
        assert!(q2_save_slot_name(&"x".repeat(65)).is_err());
    }

    #[test]
    fn levels_and_commands() {
        assert_eq!(q2_level_name("maps/e1m1.bsp"), Ok("e1m1".to_string()));
        assert_eq!(q2_level_name("maps/e1m1.BSP"), Ok("e1m1".to_string()));
        assert!(q2_level_name("maps/bad name.bsp").is_err());
        let command = parse_q2_map_command("*e1m1$home").unwrap();
        assert_eq!(command.map, "maps/e1m1.bsp");
        assert_eq!(command.spawn_point, "home");
        let command = parse_q2_map_command("e1m1").unwrap();
        assert_eq!(command.spawn_point, "");
        assert_eq!(q2_map_command("maps/e1m1.bsp", ""), Ok("e1m1".to_string()));
        assert_eq!(q2_map_command("maps/e1m1.bsp", "home"), Ok("e1m1$home".to_string()));
        assert!(parse_q2_map_command("bad+name").is_err());
        assert_eq!(with_extension("slot"), "slot.sav");
        assert_eq!(with_extension("slot.SAV"), "slot.SAV");
        assert!(inside_root("/game", "/game/save/slot.sav"));
        assert!(!inside_root("/game", "/game/../game/save/slot"));
        assert!(!inside_root("/game", "/game"));
    }

    #[test]
    fn save_comment() {
        assert_eq!(q2_save_comment("e1m1", true, 0, 0, 0, 0), "ENTERING e1m1");
        assert_eq!(q2_save_comment("e1m1", false, 9, 45, 3, 7), " 9:45  3/ 7  e1m1");
        assert_eq!(q2_save_comment("e1m1", false, 23, 5, 12, 31), "23:05 12/31  e1m1");
        assert_eq!(q2_save_comment(&"a".repeat(40), true, 0, 0, 0, 0).len(), 31);
    }
}
