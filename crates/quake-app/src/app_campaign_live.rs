// NEEDS-LIB-REGISTRATION: pub mod app_campaign_live; in crates/quake-app/src/lib.rs
// SPDX-License-Identifier: GPL-2.0-or-later
//! Campaign stage attach/restore execution.
//! Port of the application-level execution glue of
//! `src/app/bootstrap/campaign-unit.ts` (`CampaignUnit`
//! stage/commit/attach/restore) as wired in
//! `src/app/bootstrap/application.ts`: restore on open, staged
//! travel with commit-only-after-admission, fresh-unit restore on
//! save load, and attach on save, plus the campaign travel
//! execution around it: the `campaignMovie` guards on world
//! change/save/capture, `replaceWorld`'s default unit publish,
//! `changeLevel` routing, `advanceQ2Travel` (native, staged-map
//! and cinematic legs), the `applyTransition` campaign decision
//! arm, and `reportCampaignTravelError` / `travelOrRestart`
//! recovery.
//!
//! The unit kernels (checkpoint encode/decode, world keys,
//! provider ownership) stay in [`crate::campaign_unit`]; this
//! module owns the execution order shared by every stage caller:
//! restore-before-world, publish-only-after-admission, and
//! abort-leaves-the-unit-untouched. The fullscreen movie
//! registry (`movies` / `reserveMovie`, frame advance,
//! `systemCinematics`, `screenCaptions`) and the
//! world-replacement transaction itself stay with their hosts.

use quake_persistence::save_image::SaveImage;
use quake_world::transitions::{RecipeCampaign, TransitionDecision, TransitionMode};

use crate::app_session_cinematic::ScreenCinematicRequest;
use crate::campaign_unit::{CampaignUnit, CampaignUnitVisit, ResourceRequest};
use crate::q2_travel::{parse_q2_travel, q2_next_server_command, Q2TravelTarget};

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

impl SavedGameLoad {
    /// Adopt the restored unit (`this.campaignUnit = unit` in
    /// `restoreSavedGame`, after `prepareAndReplaceWorld` admitted
    /// the saved world).
    pub fn adopt(self, unit: &mut CampaignUnit) {
        *unit = self.unit;
    }
}

/// Execution gate for changing worlds (`replaceWorld` in
/// `application.ts`): a running campaign cinematic and an
/// in-flight world operation both block the replacement.
pub fn campaign_world_change_blocker(
    campaign_movie: bool,
    world_operation: &str,
) -> Option<String> {
    if campaign_movie {
        return Some("Finish or skip the campaign cinematic before changing worlds".to_string());
    }
    if world_operation != "idle" {
        return Some("Another world operation is in progress".to_string());
    }
    None
}

/// Pending world work that blocks saving (`pendingTeamArena`,
/// `pendingMap`, `pendingNativeTravel`, `pendingRestart`,
/// `pendingTransition` and `pendingSave` in `saveGame`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CampaignSavePending {
    pub team_arena: bool,
    pub map: bool,
    pub native_travel: bool,
    pub restart: bool,
    pub transition: bool,
    pub save: bool,
}

impl CampaignSavePending {
    pub fn any(&self) -> bool {
        self.team_arena
            || self.map
            || self.native_travel
            || self.restart
            || self.transition
            || self.save
    }
}

/// Execution gate for saving (`saveGame` in `application.ts`): a
/// campaign cinematic that is not component-owned, or any pending
/// world travel/restoration, blocks the save.
pub fn campaign_save_blocker(
    campaign_movie: bool,
    component_owned: bool,
    pending: &CampaignSavePending,
) -> Option<String> {
    if (campaign_movie && !component_owned) || pending.any() {
        return Some("Saving requires pending world travel or restoration to finish".to_string());
    }
    None
}

/// Execution gate for an original-format save (`saveGame` in
/// `application.ts`): any active campaign cinematic (component
/// or not) requires the shared format instead.
pub fn campaign_original_save_blocker(campaign_movie: bool) -> Option<String> {
    campaign_movie.then(|| "Active component cinematics require a shared save".to_string())
}

/// Execution gate for capturing the shared image
/// (`captureSharedImage` in `application.ts`): a component-owned
/// cinematic needs a graphical presentation with client sources
/// to own its checkpoint.
pub fn campaign_capture_blocker(
    component_owned_movie: bool,
    has_graphical: bool,
    presentation_sources: usize,
) -> Option<String> {
    if component_owned_movie && (!has_graphical || presentation_sources == 0) {
        return Some("Active component cinematic has no saved client owner".to_string());
    }
    None
}

/// The `active` fact `saveUnavailable` receives in
/// `application.ts`: an open application whose campaign
/// cinematic, if any, is component-owned.
pub fn campaign_save_active(closed: bool, campaign_movie: bool, component_owned: bool) -> bool {
    !closed && (!campaign_movie || component_owned)
}

/// Publish a replaced world to the unit (`replaceWorld` in
/// `application.ts`, the default leg when the caller supplied no
/// `published` callback): stage the destination recipe location
/// (`geometryContent` + `geometry.requestedPath`) with no
/// departure world and commit at once. `new_unit` is the native
/// travel target's flag (`nativeTravel?.newUnit ?? false`).
pub fn publish_replaced_world(
    unit: &mut CampaignUnit,
    geometry_content: &str,
    requested_path: &str,
    new_unit: bool,
) -> Result<(), String> {
    let mut stage = stage_campaign_travel(
        unit,
        &travel_destination(geometry_content, requested_path),
        new_unit,
        None,
    )?;
    stage.commit(unit)
}

/// A one-map travel target (`{ kind: "map", name: map,
/// spawnPoint, newUnit: false, next: null }` in `changeLevel`).
pub fn map_travel_target(map: &str, spawn_point: &str) -> Q2TravelTarget {
    Q2TravelTarget {
        kind: "map",
        name: map.to_string(),
        spawn_point: spawn_point.to_string(),
        new_unit: false,
        next: None,
    }
}

/// Application facts `changeLevel` routes on (`application.ts`):
/// a Q2-native world, or an offline singleplayer/coop Q2-source
/// campaign with no hosted network.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChangeLevelFacts {
    pub closed: bool,
    pub stepping: bool,
    pub q2_native: bool,
    pub q2_source: bool,
    pub has_network: bool,
    pub network_offline: bool,
    pub mode: String,
}

/// The `changeLevel` route in `application.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum ChangeLevelRoute {
    /// `advanceQ2Travel` to a one-map target; `capture_carry` is
    /// whether the caller captures travel state first (a native
    /// world travels without it: `native ? null :
    /// this.simulation.captureTravel(spawnPoint)`).
    AdvanceQ2Travel {
        target: Q2TravelTarget,
        capture_carry: bool,
    },
    /// `replaceWorld(map, this.simulation.captureTravel(spawnPoint))`.
    ReplaceWorld { map: String, spawn_point: String },
}

/// Route a level change (`changeLevel` in `application.ts`):
/// world travel requires an idle open application.
pub fn change_level_route(
    facts: &ChangeLevelFacts,
    map: &str,
    spawn_point: &str,
) -> Result<ChangeLevelRoute, String> {
    if facts.closed || facts.stepping {
        return Err("World travel requires an idle open application".to_string());
    }
    let campaign = facts.q2_source
        && !facts.has_network
        && facts.network_offline
        && (facts.mode == "singleplayer" || facts.mode == "coop");
    if facts.q2_native || campaign {
        return Ok(ChangeLevelRoute::AdvanceQ2Travel {
            target: map_travel_target(map, spawn_point),
            capture_carry: !facts.q2_native,
        });
    }
    Ok(ChangeLevelRoute::ReplaceWorld {
        map: map.to_string(),
        spawn_point: spawn_point.to_string(),
    })
}

/// Which leg of `advanceQ2Travel` a target takes: a map with no
/// captured carry travels natively, a map with carry is staged
/// through the campaign unit, and every other kind (cinematic,
/// picture, demo) plays as a campaign cinematic.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Q2TravelLeg {
    NativeMap,
    StagedMap,
    Cinematic,
}

pub fn q2_travel_leg(target: &Q2TravelTarget, carry_present: bool) -> Q2TravelLeg {
    if target.kind != "map" {
        Q2TravelLeg::Cinematic
    } else if carry_present {
        Q2TravelLeg::StagedMap
    } else {
        Q2TravelLeg::NativeMap
    }
}

/// The native leg of an `advanceQ2Travel` map target: the target
/// handed to `replaceWorld` as `nativeTravel` (whose default
/// publish stages it via [`publish_replaced_world`]) plus the
/// next-server command (`q2NextServerCommand`).
#[derive(Clone, Debug, PartialEq)]
pub struct Q2NativeMapTravel {
    pub target: Q2TravelTarget,
    pub next_server_command: String,
}

/// Prepare the native map leg (`advanceQ2Travel` in
/// `application.ts`): without a retained native Q2 world the
/// travel cannot happen.
pub fn native_q2_map_travel(
    target: &Q2TravelTarget,
    has_native: bool,
) -> Result<Q2NativeMapTravel, String> {
    if !has_native {
        return Err("Native campaign travel has no retained DLL".to_string());
    }
    Ok(Q2NativeMapTravel {
        target: target.clone(),
        next_server_command: q2_next_server_command(target),
    })
}

/// The staged leg of an `advanceQ2Travel` map target: the world
/// replacement receives `stage.restore` as its save image, the
/// carry with `spawn_point` applied, and `next_server_command`
/// as its next-server argument.
pub struct Q2StagedMapTravel {
    pub stage: CampaignStage,
    pub map: String,
    pub spawn_point: String,
    pub next_server_command: String,
}

impl Q2StagedMapTravel {
    /// The `published` callback of the staged leg: record the
    /// next-server command (`sourceCvars().set("nextserver", ...)`
    /// in TS; a caller with no source cvars ignores it), then
    /// commit the staged visit.
    pub fn publish(
        &mut self,
        unit: &mut CampaignUnit,
        set_nextserver: &mut dyn FnMut(&str),
    ) -> Result<(), String> {
        set_nextserver(&self.next_server_command);
        self.stage.commit(unit)
    }
}

/// Stage the map leg (`advanceQ2Travel` in `application.ts`):
/// `world_operation` is the state before the caller captures
/// the departure checkpoint (`checkpointLoading` under world
/// operation `"travel"`); a non-idle operation blocks the leg
/// with the TS message before any capture happens.
pub fn stage_q2_map_travel(
    unit: &CampaignUnit,
    geometry_content: &str,
    target: &Q2TravelTarget,
    captured: &SaveImage,
    world_operation: &str,
) -> Result<Q2StagedMapTravel, String> {
    if world_operation != "idle" {
        return Err("Another world operation is in progress".to_string());
    }
    let stage = stage_campaign_travel(
        unit,
        &travel_destination(geometry_content, &target.name),
        target.new_unit,
        Some(captured),
    )?;
    Ok(Q2StagedMapTravel {
        stage,
        map: target.name.clone(),
        spawn_point: target.spawn_point.clone(),
        next_server_command: q2_next_server_command(target),
    })
}

/// Presentation facts the cinematic leg of `advanceQ2Travel`
/// requires: a graphical presentation, a first local seat, and
/// no hosted network.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Q2CinematicFacts {
    pub has_graphical: bool,
    pub has_seat: bool,
    pub has_network: bool,
    pub mode: String,
}

/// A prepared campaign cinematic request plus where travel
/// resumes when it completes (`next` in `advanceQ2Travel`).
#[derive(Clone, Debug, PartialEq)]
pub struct Q2CinematicTravel {
    pub request: ScreenCinematicRequest,
    pub next: Option<Q2TravelTarget>,
    pub new_unit: bool,
}

/// Prepare the cinematic leg (`advanceQ2Travel` in
/// `application.ts`): campaign cinematics require an offline
/// local presentation. The request never loops, holds, or plays
/// silent; the `victory.pcx` picture in coop resumes at `*base1`
/// instead of the authored next target. Reserving the movie and
/// preparing the playback itself (`CampaignCinematic.prepare`)
/// stay with the caller.
pub fn q2_cinematic_travel(
    target: &Q2TravelTarget,
    facts: &Q2CinematicFacts,
) -> Result<Q2CinematicTravel, String> {
    if !facts.has_graphical || !facts.has_seat || facts.has_network {
        return Err("Campaign cinematics require an offline local presentation".to_string());
    }
    let next = if target.kind == "picture"
        && target.name.to_lowercase() == "victory.pcx"
        && facts.mode == "coop"
    {
        Some(parse_q2_travel("*base1")?)
    } else {
        target.next.as_deref().cloned()
    };
    Ok(Q2CinematicTravel {
        request: ScreenCinematicRequest {
            name: target.name.clone(),
            loop_flag: false,
            hold: false,
            silent: false,
        },
        next,
        new_unit: target.new_unit,
    })
}

/// Where a finished (or skipped) campaign cinematic resumes
/// travel: the next target, or a quit request when the chain
/// ends (`complete` in `advanceQ2Travel`).
#[derive(Clone, Debug, PartialEq)]
pub enum CinematicTravelOutcome {
    Advance(Q2TravelTarget),
    Quit,
}

/// Resolve the resume target (`advanceQ2Travel` in
/// `application.ts`): when the cinematic travelled without a
/// captured carry on a new unit, the resumed target joins that
/// new unit (`{ ...next, newUnit: true }`). The caller applies
/// the outcome only while the movie request is still current
/// (TS `complete` returns at once when superseded).
pub fn cinematic_completion(
    next: Option<Q2TravelTarget>,
    carry_present: bool,
    target_new_unit: bool,
) -> CinematicTravelOutcome {
    match next {
        None => CinematicTravelOutcome::Quit,
        Some(mut next) => {
            if !carry_present && target_new_unit {
                next.new_unit = true;
            }
            CinematicTravelOutcome::Advance(next)
        }
    }
}

/// The host message for a cinematic that cannot be played
/// (`advanceQ2Travel` in `application.ts`): it is skipped to the
/// next stop, never a blocked campaign transition.
pub fn campaign_cinematic_unavailable(error: &str) -> String {
    format!("Campaign cinematic unavailable: {error}\n")
}

/// Handle a cinematic prepare failure: a request superseded
/// while preparing rethrows the original error; a live request
/// yields the unavailable message and travel resumes through
/// [`cinematic_completion`].
pub fn cinematic_prepare_failure(current: bool, error: &str) -> Result<String, String> {
    if !current {
        return Err(error.to_string());
    }
    Ok(campaign_cinematic_unavailable(error))
}

/// Guard a prepared cinematic against a retired world request
/// (`advanceQ2Travel` in `application.ts`): the caller closes
/// the playback and fails with the TS message.
pub fn require_cinematic_current(current: bool) -> Result<(), String> {
    if current {
        Ok(())
    } else {
        Err("Campaign cinematic belongs to a retired world request".to_string())
    }
}

/// A movie activation failure (`activateMovie` in
/// `application.ts`): the activation error alone, or an
/// aggregate of activation and cleanup errors (TS
/// `AggregateError`).
#[derive(Clone, Debug, PartialEq)]
pub enum CinematicActivationError {
    Activation(String),
    Aggregate {
        errors: Vec<String>,
        message: String,
    },
}

impl CinematicActivationError {
    /// All errors, activation first.
    pub fn errors(&self) -> Vec<String> {
        match self {
            Self::Activation(error) => vec![error.clone()],
            Self::Aggregate { errors, .. } => errors.clone(),
        }
    }

    pub fn message(&self) -> String {
        match self {
            Self::Activation(error) => error.clone(),
            Self::Aggregate { message, .. } => message.clone(),
        }
    }
}

/// Activate a prepared movie (`activateMovie` in
/// `application.ts`): on activation failure the playback is
/// closed; a cleanup failure aggregates behind the activation
/// error.
pub fn activate_movie<A, C>(activate: A, close: C) -> Result<(), CinematicActivationError>
where
    A: FnOnce() -> Result<(), String>,
    C: FnOnce() -> Result<(), String>,
{
    match activate() {
        Ok(()) => Ok(()),
        Err(error) => match close() {
            Ok(()) => Err(CinematicActivationError::Activation(error)),
            Err(cleanup) => Err(CinematicActivationError::Aggregate {
                errors: vec![error, cleanup],
                message: "Cinematic activation and cleanup failed".to_string(),
            }),
        },
    }
}

/// The host message when a campaign completes (`applyTransition`
/// in `application.ts`).
pub const CAMPAIGN_COMPLETE_MESSAGE: &str = "Campaign complete.\n";

/// The transition mode a frame resolves intents under
/// (`application.ts` step tail): a campaign recipe resolves as
/// a campaign against its mission provider with no round
/// restart, anything else as a competitive match.
pub fn campaign_transition_mode(campaign: &RecipeCampaign, match_provider: &str) -> TransitionMode {
    match campaign {
        RecipeCampaign::Campaign { mission } => TransitionMode::Campaign {
            campaign: mission.clone(),
            allow_round_restart: false,
        },
        RecipeCampaign::None => TransitionMode::Competitive {
            match_: match_provider.to_string(),
        },
    }
}

/// The campaign arm of a resolved transition decision
/// (`applyTransition` in `application.ts`).
#[derive(Clone, Debug, PartialEq)]
pub enum CampaignTransitionAction {
    /// `advanceQ2Travel` to the parsed target; TS parses and
    /// advances inside one reporting guard, so a parse failure
    /// from [`campaign_transition_action`] takes the same
    /// [`report_campaign_travel_error`] leg as an advance failure.
    Q2Travel { target: Q2TravelTarget },
    /// `travelOrRestart` to the map after the family prefix.
    TravelOrRestart { map: String },
    /// Print [`CAMPAIGN_COMPLETE_MESSAGE`] to the host.
    CampaignComplete,
}

/// Act on a pending transition decision (`applyTransition` in
/// `application.ts`): no decision (or a coordinator `stay`,
/// which the pending slot never holds in TS) does nothing; a
/// round decision without the selected match provider fails. A
/// travel map is `family:rest` (the TS `${string}:${string}`
/// shape): a family other than the product's fails, Q2 travel
/// replays the level-change expression when the simulation
/// staged one (`takeLevelChange()?.map`, passed as
/// `level_change_map`) and otherwise rebuilds it from the map
/// and spawn point, and other families travel with a leading
/// `*` stripped. The host-lobby match finish and the travel
/// carry capture stay with the caller.
pub fn campaign_transition_action(
    decision: Option<&TransitionDecision>,
    product_family: &str,
    level_change_map: Option<&str>,
) -> Result<Option<CampaignTransitionAction>, String> {
    let Some(decision) = decision else {
        return Ok(None);
    };
    match decision {
        TransitionDecision::Stay { .. } => Ok(None),
        TransitionDecision::CampaignComplete { .. } => {
            Ok(Some(CampaignTransitionAction::CampaignComplete))
        }
        TransitionDecision::Round { .. } => {
            Err("Round restart requires the selected match provider".to_string())
        }
        TransitionDecision::Travel {
            map, spawn_point, ..
        } => {
            let provider_error = || {
                "Campaign travel selected another content provider without a resolved launch recipe"
                    .to_string()
            };
            let Some((family, rest)) = map.split_once(':') else {
                return Err(provider_error());
            };
            if family != product_family {
                return Err(provider_error());
            }
            if family == "q2" {
                let fallback = if spawn_point.is_empty() {
                    rest.to_string()
                } else {
                    format!("{rest}${spawn_point}")
                };
                let original = level_change_map.unwrap_or(&fallback);
                Ok(Some(CampaignTransitionAction::Q2Travel {
                    target: parse_q2_travel(original)?,
                }))
            } else {
                Ok(Some(CampaignTransitionAction::TravelOrRestart {
                    map: rest.strip_prefix('*').unwrap_or(rest).to_string(),
                }))
            }
        }
    }
}

/// The reported campaign travel failure message
/// (`reportCampaignTravelError` in `application.ts`).
pub fn campaign_travel_error_message(error: &str) -> String {
    format!("Campaign transition failed: {error}\n")
}

/// Report a campaign travel failure
/// (`reportCampaignTravelError` in `application.ts`): a fatal
/// world failure rethrows the original error; otherwise the
/// returned message goes to the host and to every local
/// console, which the caller opens so its focus stays in sync.
pub fn report_campaign_travel_error(
    fatal_world_failure: bool,
    error: &str,
) -> Result<String, String> {
    if fatal_world_failure {
        return Err(error.to_string());
    }
    Ok(campaign_travel_error_message(error))
}

/// Recovery from a failed rotation/changelevel travel
/// (`travelOrRestart` in `application.ts`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TravelRecovery {
    /// Report the failure and keep the current world.
    Stay { message: String },
    /// Report the failure, then restart the current map (a
    /// bad name keeps a dedicated server up on the map it has).
    RestartCurrentMap { message: String },
}

/// Recover from a travel failure (`travelOrRestart` in
/// `application.ts`): a fatal world failure, or a failure after
/// the content already changed, rethrows; otherwise the failure
/// is reported and a dedicated host restarts its current map
/// (`replaceWorld(this.options.map, null)`).
pub fn travel_or_restart_failure(
    fatal_world_failure: bool,
    content_changed: bool,
    dedicated: bool,
    error: &str,
) -> Result<TravelRecovery, String> {
    if fatal_world_failure || content_changed {
        return Err(error.to_string());
    }
    let message = campaign_travel_error_message(error);
    Ok(if dedicated {
        TravelRecovery::RestartCurrentMap { message }
    } else {
        TravelRecovery::Stay { message }
    })
}
