// NEEDS-LIB-REGISTRATION: pub mod app_campaign_live; in crates/quake-app/src/lib.rs
// SPDX-License-Identifier: GPL-2.0-or-later
//! Campaign stage attach/restore execution.
//! Port of the application-level execution glue of
//! `src/app/bootstrap/campaign-unit.ts` (`CampaignUnit`
//! stage/commit/attach/restore) as wired in
//! `src/app/bootstrap/application.ts`: restore on open, staged
//! travel with commit-only-after-admission, fresh-unit restore on
//! save load, and attach on save.
//!
//! The unit kernels (checkpoint encode/decode, world keys,
//! provider ownership) stay in [`crate::campaign_unit`]; this
//! module owns the execution order shared by every stage caller:
//! restore-before-world, publish-only-after-admission, and
//! abort-leaves-the-unit-untouched.

use quake_persistence::save_image::SaveImage;

use crate::campaign_unit::{CampaignUnit, CampaignUnitVisit, ResourceRequest};

/// Destination of a campaign travel leg (`stage` in
/// `application.ts`: `recipe.map.geometryContent` plus the target
/// map name).
pub fn travel_destination(geometry_content: &str, map_name: &str) -> ResourceRequest {
    ResourceRequest {
        content: geometry_content.to_string(),
        path: map_name.to_string(),
    }
}

/// Execution gate for loading a saved game (`restoreSavedGame` in
/// `application.ts`): a running campaign cinematic and an in-flight
/// world operation both block the load with the TS messages.
pub fn campaign_load_blocker(campaign_movie: bool, world_operation: &str) -> Option<String> {
    if campaign_movie {
        return Some("Finish or skip the campaign cinematic before loading a save".to_string());
    }
    if world_operation != "idle" {
        return Some("Another world operation is in progress".to_string());
    }
    None
}

/// A staged campaign travel leg (`stage` in `application.ts`).
///
/// `restore` is the previously parked world for the destination
/// (if any) and is handed to the world replacement. Publish with
/// [`CampaignStage::commit`] only after the destination world has
/// been admitted successfully; dropping or aborting the stage
/// leaves the unit untouched, matching the TS
/// `CampaignUnitVisit` (`commit` throws `Campaign visit was
/// superseded` when a later visit already committed).
pub struct CampaignStage {
    pub restore: Option<SaveImage>,
    visit: CampaignUnitVisit,
    settled: bool,
}

impl CampaignStage {
    /// Commit the staged visit: the unit adopts the destination
    /// and the parked-world table.
    pub fn commit(&mut self, unit: &mut CampaignUnit) -> Result<(), String> {
        if self.settled {
            return Err("Campaign visit was superseded".to_string());
        }
        self.visit.commit(unit)?;
        self.settled = true;
        Ok(())
    }

    /// Abort without publishing (a failed world admission).
    pub fn abort(&mut self) {
        self.settled = true;
    }
}

/// Stage a travel leg (`campaignUnit.stage` on Q2 travel in
/// `application.ts`).
pub fn stage_campaign_travel(
    unit: &CampaignUnit,
    destination: &ResourceRequest,
    new_unit: bool,
    departure: Option<&SaveImage>,
) -> Result<CampaignStage, String> {
    let visit = unit.stage(destination, new_unit, departure)?;
    Ok(CampaignStage {
        restore: visit.restore.clone(),
        visit,
        settled: false,
    })
}

/// Restore the unit from the initial save image on open
/// (`campaignUnit.restore(initialSave)` in `application.ts`).
pub fn restore_on_open(unit: &mut CampaignUnit, image: &SaveImage) -> Result<(), String> {
    unit.restore(image)
}

/// Attach the unit checkpoint to a save image of the active world
/// (`campaignUnit.attach` on save in `application.ts`).
pub fn attach_on_save(unit: &CampaignUnit, image: &SaveImage) -> Result<SaveImage, String> {
    unit.attach(image)
}

/// A prepared saved-game load: the world image for the
/// replacement plus the fresh unit restored from it
/// (`restoreSavedGame` in `application.ts` creates a new
/// `CampaignUnit` per image). Adopt `unit` only after the
/// destination world has been admitted; on failure the caller's
/// unit keeps its state.
pub struct SavedGameLoad {
    pub image: SaveImage,
    pub unit: CampaignUnit,
}

/// Prepare a saved-game load without touching the caller's unit.
pub fn prepare_saved_game_load(image: &SaveImage) -> Result<SavedGameLoad, String> {
    let mut unit = CampaignUnit::new();
    unit.restore(image)?;
    Ok(SavedGameLoad {
        image: image.clone(),
        unit,
    })
}
