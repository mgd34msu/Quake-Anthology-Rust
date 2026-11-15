// SPDX-License-Identifier: GPL-2.0-or-later
//! Authored campaign starts.
//! Port of `src/app/bootstrap/authored-start.ts`
//! (`authoredCampaignStart`).

use quake_content::start_maps::{AuthoredStartCatalog, AuthoredStartMap};

use crate::q2_travel::{parse_q2_travel, Q2TravelTarget};

/// Authored campaign start.
#[derive(Clone, Debug, PartialEq)]
pub struct AuthoredCampaignStart {
    pub target: Q2TravelTarget,
    pub start_items: String,
}

/// Normalize a selected map name to `maps/<name>.bsp`.
pub fn normalize_selected_map(selected_map: &str) -> String {
    let base = selected_map.strip_prefix("maps/").unwrap_or(selected_map);
    let base = base.strip_suffix(".bsp").unwrap_or(base);
    format!("maps/{base}.bsp")
}

/// Find an authored start for a selected map.
///
/// Only a selected authored start runs its intro and starting inventory.
/// Arbitrary maps remain direct.
pub fn authored_campaign_start(
    catalog: Option<&AuthoredStartCatalog>,
    selected_map: &str,
) -> Result<Option<AuthoredCampaignStart>, String> {
    let normalized = normalize_selected_map(selected_map);
    let Some(catalog) = catalog else {
        return Ok(None);
    };
    let start: Option<&AuthoredStartMap> = catalog
        .starts
        .iter()
        .find(|entry| entry.path == normalized);
    let Some(start) = start else {
        return Ok(None);
    };
    // Validates the start-items expression; the parse result is unused.
    if quake_content::q2_foundation_far::parse_start_items(&start.start_items).is_none() {
        return Err(format!(
            "Invalid Q2 starting item: {}",
            start.start_items
        ));
    }
    let target = parse_q2_travel(&start.bsp)?;
    Ok(Some(AuthoredCampaignStart {
        target,
        start_items: start.start_items.clone(),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use quake_content::start_maps::AuthoredStartMap;

    fn start(path: &str, bsp: &str, items: &str) -> AuthoredStartMap {
        AuthoredStartMap {
            episode: "baseq2".to_string(),
            bsp: bsp.to_string(),
            path: path.to_string(),
            title: "Start".to_string(),
            start_items: items.to_string(),
            singleplayer: true,
            cooperative: true,
            capture_the_flag: false,
        }
    }

    fn catalog() -> AuthoredStartCatalog {
        AuthoredStartCatalog {
            episode: None,
            starts: vec![start("maps/base1.bsp", "base1", "weapon_shotgun; ammo_shells 40")],
        }
    }

    #[test]
    fn normalizes_map_names() {
        assert_eq!(normalize_selected_map("base1"), "maps/base1.bsp");
        assert_eq!(normalize_selected_map("maps/base1.bsp"), "maps/base1.bsp");
        assert_eq!(normalize_selected_map("base1.bsp"), "maps/base1.bsp");
    }

    #[test]
    fn finds_authored_start() {
        let result =
            authored_campaign_start(Some(&catalog()), "base1").expect("result");
        let result = result.expect("found");
        assert_eq!(result.target.name, "base1");
        assert_eq!(result.start_items, "weapon_shotgun; ammo_shells 40");
    }

    #[test]
    fn misses_arbitrary_maps() {
        assert_eq!(
            authored_campaign_start(Some(&catalog()), "arbitrary").unwrap(),
            None
        );
        assert_eq!(authored_campaign_start(None, "base1").unwrap(), None);
    }

    #[test]
    fn rejects_bad_start_items() {
        let catalog = AuthoredStartCatalog {
            episode: None,
            starts: vec![start("maps/base1.bsp", "base1", "bad-name")],
        };
        assert!(authored_campaign_start(Some(&catalog), "base1").is_err());
    }
}
