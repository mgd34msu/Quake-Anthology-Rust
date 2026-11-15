// SPDX-License-Identifier: GPL-2.0-or-later
//! App bootstrap small kernels: server-map paths, frame-clock math,
//! authored-start normalization, localization suffix core.

/// Normalize a resource path: strip, reject escapes.
pub fn normalize_resource_path(name: &str) -> Option<String> {
    let trimmed = name.trim();
    if trimmed.is_empty() || trimmed.starts_with('/') || trimmed.contains("..") {
        return None;
    }
    Some(trimmed.to_string())
}

/// Server map path: prefix `maps/`, suffix `.bsp`.
pub fn server_map_path(name: &str) -> Option<String> {
    let normalized = normalize_resource_path(name)?;
    let prefixed = if normalized.starts_with("maps/") {
        normalized.clone()
    } else {
        format!("maps/{normalized}")
    };
    Some(if prefixed.ends_with(".bsp") {
        prefixed
    } else {
        format!("{prefixed}.bsp")
    })
}

/// Frame-clock advance: committed base plus presentation elapsed.
pub fn frame_advance(
    committed: Option<f64>,
    wall: f64,
    wall_elapsed: f64,
    presentation_elapsed: f64,
) -> f64 {
    committed.unwrap_or(wall - wall_elapsed) + presentation_elapsed
}

/// Authored-start normalized path.
pub fn authored_path(selected_map: &str) -> String {
    let stripped = selected_map.strip_prefix("maps/").unwrap_or(selected_map);
    let stripped = stripped.strip_suffix(".bsp").unwrap_or(stripped);
    format!("maps/{stripped}.bsp")
}

/// Localization text split: (key, suffix).
pub fn localize_split(text: &str) -> (String, String) {
    if text.starts_with('$') {
        let end = text.trim_end_matches(['\r', '\n']).len();
        (text[..end].to_string(), text[end..].to_string())
    } else {
        (text.to_string(), String::new())
    }
}

#[cfg(test)]
mod bootstrap_small_tests {
    use super::*;

    #[test]
    fn maps() {
        assert_eq!(server_map_path("e1m1").as_deref(), Some("maps/e1m1.bsp"));
        assert_eq!(
            server_map_path("maps/e1m1.bsp").as_deref(),
            Some("maps/e1m1.bsp")
        );
        assert_eq!(
            server_map_path("maps/e1m1").as_deref(),
            Some("maps/e1m1.bsp")
        );
        assert_eq!(server_map_path("../x"), None);
        assert_eq!(authored_path("e1m1"), "maps/e1m1.bsp");
        assert_eq!(authored_path("maps/e1m1.bsp"), "maps/e1m1.bsp");
    }

    #[test]
    fn clock() {
        assert_eq!(frame_advance(None, 1000.0, 50.0, 16.0), 966.0);
        assert_eq!(frame_advance(Some(2000.0), 1000.0, 50.0, 16.0), 2016.0);
    }

    #[test]
    fn localize() {
        assert_eq!(
            localize_split("$HI\r\n"),
            ("$HI".to_string(), "\r\n".to_string())
        );
        assert_eq!(
            localize_split("plain"),
            ("plain".to_string(), String::new())
        );
    }
}
