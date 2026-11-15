// NEEDS-LIB-REGISTRATION: add `pub mod sim_index;` to lib.rs (breadth-first: host remainder wires via lib.rs in Wire step)
// SPDX-License-Identifier: GPL-2.0-or-later
//! Simulation barrel (`simulation/index.ts`): the public surface of
//! the shared simulation runtime.
//!
//! TS re-exports `SharedSimulation`, `createSimulation`,
//! `loadSimulation` from `./runtime.ts`, the save helpers from
//! `./save.ts`, and the option/presentation types from `./types.ts`.
//! Rust keeps the runtime in `simulation_runtime.rs`, the save
//! readers in `quake-persistence`, and the presentation types in
//! `quake-contracts`/`quake-persistence`; this module re-exports
//! them so `crate::sim_index::SharedSimulation` matches the TS
//! barrel shape for the Wire step.

pub use crate::simulation_runtime::{create_simulation, SharedSimulation};
pub use crate::simulation_runtime::{LiveSnapshot, SimulationOptions};
pub use crate::simulation_runtime::{SourceRuntime, SourceRuntimeKind};

/// `SimulationOptions` is the `ExecutableRecipe`-carrying options
/// struct (`types.ts` `SimulationOptions`).
pub use crate::simulation_runtime::SimulationOptions as SimOptions;

/// `loadSimulation` from `runtime.ts`: create the simulation and run
/// the map sourcing (`loadSimulation` depth in
/// `simulation_runtime.rs`). TS is async (`nextFrame` callback);
/// Rust construction is synchronous, so `load_simulation` collapses
/// to [`create_simulation`] with the synthetic map installed (use
/// `SharedSimulation::install_map_*` for a mounted map source).
pub fn load_simulation(
    options: SimulationOptions,
    runtime: SourceRuntime,
) -> Result<SharedSimulation, String> {
    create_simulation(options, runtime)
}

// ---------------------------------------------------------------------------
// Save helpers (`save.ts`)
// ---------------------------------------------------------------------------

pub use quake_persistence::bots_checkpoint::{saved_bot_checkpoint, DecodedApplicationBotsCheckpoint};
pub use quake_persistence::simulation_save::{read_saved_simulation_settings, SavedSimulationSettings};
pub use quake_persistence::simulation_reader::{saved_simulation_settings, SimulationSettings};

// ---------------------------------------------------------------------------
// Presentation types (`types.ts`)
// ---------------------------------------------------------------------------

pub use quake_contracts::session::SimulationPresentationEvent;
pub use quake_persistence::unified_frame_values::{PlayerUi, PlayerUiItem, PlayerView, SimulationPresentation};

use quake_contracts::identity::{ActorId, ClientId};

/// One travel player row (`SimulationTravel.players[number]` in
/// `types.ts`): the admitted client slot/generation and its carried
/// state. The handles are the slot/generation projection (like the
/// saved-actor rows in checkpoints) because `ClientId` handles are
/// only mintable by the identity owner; the `state` kernel is
/// [`crate::simulation_runtime::CarriedPlayerState`].
#[derive(Clone, Debug, PartialEq)]
pub struct SimulationTravelPlayer {
    pub slot: u32,
    pub generation: u32,
    pub state: crate::simulation_runtime::CarriedPlayerState,
}

/// `SimulationTravel` from `types.ts`: a campaign level-change
/// capture (`spawnPoint` plus the source carry and per-player
/// state). The source half (`serverFlags`/landmark) is
/// [`crate::sim_strategy_types::TravelContext`].
#[derive(Clone, Debug, PartialEq)]
pub struct SimulationTravel {
    pub spawn_point: String,
    pub source: crate::sim_strategy_types::TravelContext,
    pub players: Vec<SimulationTravelPlayer>,
}

impl SimulationTravel {
    pub fn empty(spawn_point: &str) -> Self {
        Self {
            spawn_point: spawn_point.to_string(),
            source: crate::sim_strategy_types::TravelContext::empty(),
            players: Vec::new(),
        }
    }

    /// Capture the travel image from a live simulation: spawn point
    /// plus one row per admitted client record (`client_records`
    /// slot/generation, `carried_player_state` carry).
    pub fn from_simulation(sim: &SharedSimulation, spawn_point: &str) -> Self {
        let mut out = Self::empty(spawn_point);
        for record in sim.client_records() {
            let state = sim.carried_player_state(record.slot).unwrap_or(
                crate::simulation_runtime::CarriedPlayerState::Shared {
                    health: record.health,
                    inventory: Vec::new(),
                },
            );
            out.players.push(SimulationTravelPlayer {
                slot: record.slot,
                generation: record.actor.generation(),
                state,
            });
        }
        out
    }
}

/// `PlayerAdmission` from `types.ts`: the admitted actor and its
/// view height.
#[derive(Clone, Debug, PartialEq)]
pub struct PlayerAdmission {
    pub actor: ActorId,
    pub view_height: f64,
}

/// `SimulationPresentationAccess` from `types.ts`: the presentation
/// surface the simulation exposes to the frontend. TS is genuinely
/// host-shaped (per-actor UI/view reads, travel capture/admission,
/// presentation listing and event drain); Rust models it as a trait
/// whose implementations live with the composition host, mirroring
/// the SDL-FFI host-seam allowance. The barrel provides the trait;
/// `SharedSimulation` itself does not implement it (its
/// `capture_live_presentation` is the lower-level snapshot).
pub trait SimulationPresentationAccess {
    fn player_ui(&self, actor: &ActorId) -> PlayerUi;
    fn player_view(&self, actor: &ActorId) -> PlayerView;
    fn capture_travel(&self, spawn_point: Option<&str>) -> SimulationTravel;
    fn admit_travel(&mut self, client: &ClientId, travel: &SimulationTravel) -> PlayerAdmission;
    fn presentations(&self) -> Vec<SimulationPresentation>;
    fn drain_presentation_events(&mut self) -> Vec<SimulationPresentationEvent>;
    fn admit_player(&mut self, client: &ClientId) -> PlayerAdmission;
}

/// Names the barrel provides, in TS export order
/// (`src/app/bootstrap/simulation/index.ts`).
pub const BARREL_EXPORTS: [&str; 14] = [
    "SharedSimulation",
    "createSimulation",
    "loadSimulation",
    "savedSimulationSettings",
    "savedBotCheckpoint",
    "SimulationOptions",
    "SimulationTravel",
    "SimulationPresentation",
    "SimulationPresentationAccess",
    "SimulationPresentationEvent",
    "PlayerAdmission",
    "PlayerView",
    "PlayerUi",
    "PlayerUiItem",
];

#[cfg(test)]
mod tests {
    use super::*;
    use quake_contracts::identity::create_identity_owner;

    #[test]
    fn barrel_names_match_ts() {
        assert_eq!(BARREL_EXPORTS.len(), 14);
        for name in [
            "SharedSimulation",
            "createSimulation",
            "loadSimulation",
            "savedSimulationSettings",
            "savedBotCheckpoint",
            "SimulationOptions",
            "SimulationTravel",
            "SimulationPresentation",
            "SimulationPresentationAccess",
            "SimulationPresentationEvent",
            "PlayerAdmission",
            "PlayerView",
            "PlayerUi",
            "PlayerUiItem",
        ] {
            assert!(BARREL_EXPORTS.contains(&name), "missing {name}");
        }
    }

    #[test]
    fn barrel_types_resolve() {
        let _: Option<SharedSimulation> = None;
        let _: Option<SimulationOptions> = None;
        let _: Option<SimulationTravel> = None;
        let _: Option<PlayerAdmission> = None;
        let _: Option<SimulationPresentation> = None;
        let _: Option<SimulationPresentationEvent> = None;
    }

    #[test]
    fn load_simulation_constructs() {
        let owner = create_identity_owner("sim-index");
        let _session = owner.session();
        let options = SimulationOptions {
            recipe: "id1:classic".to_string(),
            map: "start".to_string(),
            mode: "deathmatch".to_string(),
            skill: 1,
            seed: 0,
            max_clients: 1,
            dedicated: false,
        };
        let runtime = SourceRuntime {
            kind: SourceRuntimeKind::Q1,
            product: "id1".to_string(),
            edition: "classic".to_string(),
        };
        let sim = load_simulation(options, runtime).unwrap();
        assert_eq!(sim.clock_frame(), 0);
        assert_eq!(sim.options.map, "start");
    }

    #[test]
    fn travel_empty_and_from_simulation() {
        let travel = SimulationTravel::empty("start");
        assert_eq!(travel.spawn_point, "start");
        assert!(travel.players.is_empty());
        let options = SimulationOptions {
            recipe: "id1:classic".to_string(),
            map: "start".to_string(),
            mode: "deathmatch".to_string(),
            skill: 1,
            seed: 0,
            max_clients: 1,
            dedicated: false,
        };
        let runtime = SourceRuntime {
            kind: SourceRuntimeKind::Q1,
            product: "id1".to_string(),
            edition: "classic".to_string(),
        };
        let sim = load_simulation(options, runtime).unwrap();
        let captured = SimulationTravel::from_simulation(&sim, "start");
        assert_eq!(captured.spawn_point, "start");
        // No clients admitted yet: the image carries no rows.
        assert_eq!(captured.players.len(), 0);
    }

    #[test]
    fn save_helpers_resolve() {
        let _: Option<fn(&serde_json::Value) -> Result<SavedSimulationSettings, quake_persistence::save_value::SaveFormatError>> =
            Some(read_saved_simulation_settings);
        let _: Option<fn(&quake_persistence::save_image::SaveImage) -> Result<Option<DecodedApplicationBotsCheckpoint>, quake_persistence::save_value::SaveFormatError>> =
            Some(saved_bot_checkpoint);
        let _: Option<SimulationSettings> = None;
    }

    #[test]
    fn travel_from_simulation_collects_clients() {
        let options = SimulationOptions {
            recipe: "id1:classic".to_string(),
            map: "start".to_string(),
            mode: "deathmatch".to_string(),
            skill: 1,
            seed: 0,
            max_clients: 2,
            dedicated: false,
        };
        let runtime = SourceRuntime {
            kind: SourceRuntimeKind::Q1,
            product: "id1".to_string(),
            edition: "classic".to_string(),
        };
        let mut sim = load_simulation(options, runtime).unwrap();
        sim.add_client("hero".to_string()).unwrap();
        let captured = SimulationTravel::from_simulation(&sim, "start");
        assert_eq!(captured.players.len(), 1);
        assert_eq!(captured.players[0].slot, 0);
        assert_eq!(captured.players[0].state.health(), 100.0);
    }
}
