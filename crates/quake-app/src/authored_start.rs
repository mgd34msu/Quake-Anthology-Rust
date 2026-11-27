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
    let start: Option<&AuthoredStartMap> =
        catalog.starts.iter().find(|entry| entry.path == normalized);
    let Some(start) = start else {
        return Ok(None);
    };
    // Validates the start-items expression; the parse result is unused.
    if quake_content::q2_foundation_far::parse_start_items(&start.start_items).is_none() {
        return Err(format!("Invalid Q2 starting item: {}", start.start_items));
    }
    let target = parse_q2_travel(&start.bsp)?;
    Ok(Some(AuthoredCampaignStart {
        target,
        start_items: start.start_items.clone(),
    }))
}
