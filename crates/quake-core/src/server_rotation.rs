// SPDX-License-Identifier: GPL-2.0-or-later
//! Server mask toggles, rotation maps, and provider selection.
//! Pure core of `src/settings/server/cvars.ts` (`projected`, `merged`),
//! `src/settings/server/rotation.ts` (`rotationMapName`,
//! `moveRotationMap`), and `src/settings/server/selection.ts`
//! (provider dispatch).

/// Mask-target readback: whether the bit is enabled (xor inverted).
pub fn projected(mask_value: f64, mask: u32, inverted: bool) -> String {
    let enabled = (mask_value as i64 & mask as i64) != 0;
    if enabled != inverted {
        "1".to_string()
    } else {
        "0".to_string()
    }
}

/// Mask-target write: set or clear the bit, unsigned 32.
pub fn merged(current: f64, value: &str, mask: u32, inverted: bool) -> String {
    let enabled = (value == "1") != inverted;
    let current = current as i64 as u32;
    if enabled {
        format!("{}", (current | mask) as u32)
    } else {
        format!("{}", (current & !mask) as u32)
    }
}

/// Map-rotation name: trim, strip `maps/`/`.bsp`, single word or
/// `dir/name` path, max 127.
pub fn rotation_map_name(value: &str) -> Result<String, String> {
    let name = value.trim();
    let name = name.strip_prefix("maps/").unwrap_or(name);
    let name = if name.to_lowercase().ends_with(".bsp") {
        &name[..name.len() - 4]
    } else {
        name
    };
    if name.is_empty() || name.len() > 127 {
        return Err("Enter a map name, such as q2dm1 or q64/outpost".to_string());
    }
    let valid = name
        .split('/')
        .all(|part| !part.is_empty() && part.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-'));
    if !valid {
        return Err("Enter a map name, such as q2dm1 or q64/outpost".to_string());
    }
    Ok(name.to_string())
}

/// Swap a map with its neighbor; invalid indices return the input.
pub fn move_rotation_map(maps: &[String], index: i32, direction: i32) -> Vec<String> {
    let destination = index + direction;
    if index < 0
        || (index as usize) >= maps.len()
        || destination < 0
        || (destination as usize) >= maps.len()
    {
        return maps.to_vec();
    }
    let mut result = maps.to_vec();
    result.swap(index as usize, destination as usize);
    result
}

/// Provider selection: which server family owns the settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ServerFamily {
    Q1,
    Q2,
    Q3,
}

/// Provider dispatch over `selection.ts` prefixes and content tags.
pub fn server_family(
    source_provider: &str,
    source_content: &str,
    match_content: &str,
    combat_provider: &str,
) -> Option<ServerFamily> {
    if source_provider.starts_with("q1:") {
        Some(ServerFamily::Q1)
    } else if source_provider.starts_with("q2:") {
        Some(ServerFamily::Q2)
    } else if source_provider.starts_with("q3:") {
        Some(ServerFamily::Q3)
    } else {
        let _ = (source_content, match_content, combat_provider);
        None
    }
}

/// Q1 match variant from content tags.
pub fn q1_variant(content: &str) -> &'static str {
    if content.contains(":rogue:") {
        "rogue"
    } else if content.contains(":ctf:") {
        "ctf"
    } else {
        "standard"
    }
}

/// Q3 product from match content.
pub fn q3_product(match_content: &str) -> &'static str {
    if match_content.contains("missionpack") {
        "missionpack"
    } else {
        "baseq3"
    }
}

/// Whether the rerelease rotation shuffle applies.
pub fn has_rotation_shuffle(source_content: &str) -> bool {
    source_content.contains(":rerelease:")
}

#[cfg(test)]
mod server_rotation_tests {
    use super::*;

    #[test]
    fn masks() {
        assert_eq!(projected(3.0, 2, false), "1");
        assert_eq!(projected(1.0, 2, false), "0");
        assert_eq!(projected(3.0, 2, true), "0");
        assert_eq!(merged(1.0, "1", 2, false), "3");
        assert_eq!(merged(3.0, "0", 2, false), "1");
        assert_eq!(merged(3.0, "0", 2, true), "3");
    }

    #[test]
    fn rotation() {
        assert_eq!(rotation_map_name("maps/q2dm1.bsp"), Ok("q2dm1".to_string()));
        assert_eq!(rotation_map_name("q64/outpost"), Ok("q64/outpost".to_string()));
        assert!(rotation_map_name("").is_err());
        assert!(rotation_map_name("bad name!").is_err());
        let maps = vec!["a".to_string(), "b".to_string(), "c".to_string()];
        assert_eq!(move_rotation_map(&maps, 0, 1), vec!["b".to_string(), "a".to_string(), "c".to_string()]);
        assert_eq!(move_rotation_map(&maps, 0, -1), maps);
        assert_eq!(move_rotation_map(&maps, 5, 1), maps);
    }

    #[test]
    fn families() {
        assert_eq!(server_family("q1:netquake", "", "", "q3:x"), Some(ServerFamily::Q1));
        assert_eq!(server_family("q2:classic", "", "", ""), Some(ServerFamily::Q2));
        assert_eq!(server_family("q3:arena", "", "", ""), Some(ServerFamily::Q3));
        assert_eq!(server_family("qw:x", "", "", ""), None);
        assert_eq!(q1_variant("q1:rogue:pack"), "rogue");
        assert_eq!(q1_variant("q1:ctf:x"), "ctf");
        assert_eq!(q1_variant("q1:base:x"), "standard");
        assert_eq!(q3_product("q3:missionpack:arena"), "missionpack");
        assert_eq!(q3_product("q3:baseq3:arena"), "baseq3");
        assert!(has_rotation_shuffle("q2:rerelease:game"));
        assert!(!has_rotation_shuffle("q2:classic:game"));
    }
}
