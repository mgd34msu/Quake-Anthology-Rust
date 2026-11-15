// SPDX-License-Identifier: GPL-2.0-or-later
//! Campaign unit keys.
//! Port of `src/app/bootstrap/campaign-unit.ts`: map path
//! reduction and the campaign world key.

/// Map path reduction (`maps/<path>.bsp` → `<path>`).
pub fn campaign_path(value: &str) -> String {
    let stripped = value.strip_prefix("maps/").unwrap_or(value);
    stripped.strip_suffix(".bsp").unwrap_or(stripped).to_string()
}

/// Campaign world key: `<content>/<path>`.
pub fn campaign_key(content: &str, map_path: &str) -> String {
    format!("{content}/{}", campaign_path(map_path))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn campaign_keys() {
        assert_eq!(campaign_path("maps/start.bsp"), "start");
        assert_eq!(campaign_path("start"), "start");
        assert_eq!(campaign_key("q1:base", "maps/start.bsp"), "q1:base/start");
    }
}
