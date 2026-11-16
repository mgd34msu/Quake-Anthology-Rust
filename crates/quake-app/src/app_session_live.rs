// NEEDS-LIB-REGISTRATION: pub mod app_session_live; in crates/quake-app/src/lib.rs
// SPDX-License-Identifier: GPL-2.0-or-later
//! Application session live legs: client admission and frame execution
//! plus component-scene receive/prepare/draw execution completion.
//!
//! Ports of `src/world/session/session.ts` (`EngineSession`,
//! `SessionClient`, `SessionSeat`, `eventTargetsSeat`,
//! `SessionConnection` lifecycle), `src/app/bootstrap/application.ts`
//! (`session.createClient` / `session.createSeat` /
//! `session.stepAsync` / `publishLocalSeats` admission and stepping
//! legs, `WorldSeatPresentation` `receive` / `prepare` / `frame`
//! fan-out), and `src/app/bootstrap/component-scene.ts`
//! (`selectComponentScene` viewer admission, visibility
//! selection, area-mask staging, command filtering) over the
//! existing `quake-world::session` state machines and the
//! `app_component_scene` snapshot assembly.
//!
//! Host remainders are trait seams with fail-closed errors: the
//! `Simulation` world step, `SeatPresentation` frame/render hooks,
//! mounted-file lookup and Q3 scene queries stay with their owners;
//! this module owns the live sequencing: slot admission and
//! connection establishment with rollback, frame stepping with
//! closed-world guards, event fan-out by audience, snapshot
//! publication, and the component-scene admission → prepare → draw
//! state machine.

use quake_contracts::identity::ClientId;
use quake_contracts::render::RendererBackend;
use quake_contracts::session::{InputBatch, SimulationEvent, SimulationOutput, WorldSnapshot};
use quake_world::session::{
    event_targets_seat, EngineSession, SessionClient, SessionConnectionKind, SessionMode,
    SessionSeat,
};

use crate::app_component_scene::{
    ComponentCommandPublication, ComponentPlayer, ComponentSceneCommand, ComponentSceneContext,
    ComponentSceneSource, ComponentSnapshotEntity, select_component_scene, stage_area_mask,
};
use crate::simulation_runtime::{PlayerAdmission, SharedSimulation};

// ---------------------------------------------------------------------------
// Session client admission (`application.ts` admit legs + `session.ts`
// `createClient` / `createSeat` / `connect` / `disconnect`).
// ---------------------------------------------------------------------------

/// One admitted local seat: the session client and its bound seat.
/// Mirrors `ClientBootstrapSeat` in `client-bootstrap.ts`
/// (`{ client, seat, prepared }`) narrowed to the live legs the
/// caller needs before presentation.
#[derive(Clone)]
pub struct SessionLiveSeat {
    pub client: SessionClient,
    pub seat: SessionSeat,
}

impl SessionLiveSeat {
    pub fn new(client: SessionClient, seat: SessionSeat) -> Self {
        Self { client, seat }
    }
}

/// Admit one session client for `slot` (`EngineSession.createClient` in
/// `session.ts`, `application.ts` `session.createClient(slot)` leg).
///
/// The caller supplies `kind` (`"loopback"` for local seats,
/// `"remote"` for network peers, `"demo"` for demo playback); the
/// helper mirrors `client.connect(kind)` in `session.ts` and
/// `application.ts` `sourceConnections.set(client, client.connect(...))`
/// by connecting the fresh client immediately so its reliable
/// channel survives world replacement. Returns the admitted client
/// for subsequent `admit_live_seat` / `Simulation::admitPlayer`
/// (the world-owned `admitPlayer` leg stays with the simulation).
pub fn admit_live_client(
    session: &mut EngineSession,
    slot: u32,
    kind: SessionConnectionKind,
) -> Result<SessionClient, String> {
    let client = session.create_client(slot)?;
    client.connect(kind)?;
    Ok(client)
}

/// Prepare one session client without publishing it
/// (`EngineSession.prepareClient` in `session.ts`:
/// `session.prepareClient(slot, previous?)` used by
/// `application.ts` restore paths). The prepared client is not
/// yet owned; it becomes owned only via
/// `replaceWorld` / `publishLocalSeats` `added` lists.
pub fn prepare_live_client(
    session: &mut EngineSession,
    slot: u32,
    retiring: Option<&SessionClient>,
) -> Result<SessionClient, String> {
    session.prepare_client(slot, retiring)
}

/// Admit one local seat for `index` bound to `client`
/// (`EngineSession.createSeat` in `session.ts`,
/// `application.ts` `session.createSeat(index, client)` leg).
///
/// Headless sessions reject seats (`Headless sessions do not have
/// local seats` in `session.ts` `prepareSeat` guard) and the client
/// must be owned by the session.
pub fn admit_live_seat(
    session: &mut EngineSession,
    index: u32,
    client: &SessionClient,
) -> Result<SessionSeat, String> {
    // `SessionMode::Headless` rejection is enforced inside
    // `create_seat` (`Headless sessions do not have local seats`).
    session.create_seat(index, client)
}

/// Prepare one seat without publishing it
/// (`EngineSession.prepareSeat` in `session.ts`).
pub fn prepare_live_seat(
    session: &mut EngineSession,
    index: u32,
    client: &SessionClient,
    retiring: Option<&SessionSeat>,
) -> Result<SessionSeat, String> {
    session.prepare_seat(index, client, retiring)
}

/// Client connection kind (`SessionClient::connection` in
/// `session.ts`): `None` until `connect` establishes a channel.
pub fn live_connection_kind(client: &SessionClient) -> Option<SessionConnectionKind> {
    client.connection_kind()
}

/// Disconnect one client (`EngineSession.closeClient` in
/// `session.ts`: `session.closeClient(id)`). Retires bound seats
/// in reverse order and closes the client resources.
pub fn disconnect_live_client(
    session: &mut EngineSession,
    id: &ClientId,
) -> Result<(), String> {
    session.close_client(id)
}

/// Disconnect one seat (`EngineSession.closeSeat` in
/// `session.ts`).
pub fn disconnect_live_seat(session: &mut EngineSession, seat: &SessionSeat) -> Result<(), String> {
    session.close_seat(&seat.id())
}

/// Admit one agreed simulation player for a session client
/// (`SharedSimulation.admitPlayer` in `runtime.ts`:
/// `admitPlayer(client.id, travel, userinfo)` with the
/// `Client does not belong to an available session slot` /
/// `Client already has a player` guards). Delegates to
/// `SharedSimulation::admit_player` so the world-owned
/// `PlayerAdmission` (actor + view height) is produced by the
/// simulation's authoritative registry, inventory and record
/// kernels. The session client must already be created via
/// `admit_live_client`/`prepare_live_client`.
pub fn admit_live_player(
    simulation: &mut SharedSimulation,
    client: &SessionClient,
    userinfo: Option<&str>,
) -> Result<PlayerAdmission, String> {
    simulation.admit_player(&client.id(), userinfo)
}

/// Admit one session player end-to-end with rollback
/// (`network-q1.ts` `admit` leg: `session.createClient(slot)` +
/// `client.connect` + `simulation.admitPlayer` with
/// `if (actor !== null) simulation.disconnectPlayer(actor)` +
/// `session.closeClient` on throw). Creates the session client,
/// connects it, then admits the simulation player; on
/// admission failure the client is closed and the error
/// propagates. Returns the admitted player and the session
/// client so the caller can bind the seat via
/// `admit_live_seat`.
pub fn admit_live_client_player(
    session: &mut EngineSession,
    simulation: &mut SharedSimulation,
    slot: u32,
    kind: SessionConnectionKind,
    userinfo: Option<&str>,
) -> Result<(SessionClient, PlayerAdmission), String> {
    let client = session.create_client(slot)?;
    client.connect(kind)?;
    let id = client.id();
    match simulation.admit_player(&id, userinfo) {
        Ok(admission) => Ok((client, admission)),
        Err(error) => {
            let _ = session.close_client(&id);
            Err(error)
        }
    }
}

// ---------------------------------------------------------------------------
// Frame execution (`EngineSession.step` / `stepAsync` / `publish` +
// `SessionSeat.receive` / `present`).
// ---------------------------------------------------------------------------

/// Advance one frame through the session's attached world
/// (`EngineSession.step` in `session.ts`):
/// `beginStep` guards (`Session has no active simulation`,
/// `Simulation step is already running`) then
/// `world.simulation.step(input)` and
/// `completeStep` (`Simulation closed during its step`) which
/// publishes the output to every seat before returning it.
pub fn step_live(
    session: &mut EngineSession,
    input: &InputBatch,
) -> Result<SimulationOutput, String> {
    session.step(input)
}

/// Advance one frame with an observed progress callback
/// (`EngineSession.stepAsync` in `session.ts`). The contract has no
/// `stepAsync`; the Rust session observes the single completed frame
/// and re-checks the closed-world guard after the callback.
pub fn step_async_live(
    session: &mut EngineSession,
    input: &InputBatch,
    progress: Option<&mut dyn FnMut(quake_contracts::session::SimulationProgress) -> Result<(), String>>,
) -> Result<SimulationOutput, String> {
    session.step_async(input, progress)
}

/// Publish one decoded output to every bound seat
/// (`EngineSession.publish` in `session.ts`: remote clients
/// publish decoded snapshots without a local server loop).
/// Guards `Snapshot belongs to another session` and fans the events
/// out through `SessionSeat::receive` (audience-filtered).
pub fn publish_live(
    session: &mut EngineSession,
    output: &SimulationOutput,
) -> Result<(), String> {
    session.publish(output)
}

/// Filter one batch for one seat (`eventTargetsSeat` in
/// `session.ts`: world → all, seat → matching seat, client →
/// matching client). Exposed for the component-scene receive leg
/// and for callers that fan events outside `EngineSession::publish`.
pub fn live_event_targets_seat(
    event: &SimulationEvent,
    seat: &SessionSeat,
) -> bool {
    let seat_id = seat.id();
    let client_id = seat.client().id();
    event_targets_seat(event, &seat_id, &client_id)
}

/// Deliver one batch to one seat (`SessionSeat.receive` in
/// `session.ts`: audience-filtered `presentation.receive`).
pub fn receive_live(
    seat: &SessionSeat,
    events: &[SimulationEvent],
) -> Result<(), String> {
    seat.receive(events)
}

/// Present one snapshot through one seat
/// (`SessionSeat.present` in `session.ts`: `presentation.frame`
/// then `presentation.render`). Guards `Snapshot belongs to
/// another session` and `Seat has no presentation`.
pub fn present_live(
    seat: &SessionSeat,
    snapshot: &WorldSnapshot,
    backend: &mut dyn RendererBackend,
) -> Result<quake_contracts::render::RenderFrame, String> {
    seat.present(snapshot, backend)
}

/// Whether a mode is headless (`SessionMode` in `session.ts`:
/// headless hosts have no local seats).
pub fn is_headless_mode(mode: SessionMode) -> bool {
    mode == SessionMode::Headless
}

// ---------------------------------------------------------------------------
// Component scene receive / prepare / draw execution completion
// (`component-scene.ts` `selectComponentScene` + the
// `WorldSeatPresentation` `receive` / `prepare` / `frame` legs).
// ---------------------------------------------------------------------------

/// Live state for one viewer of a `QvmModScenePublication`.
///
/// `receive` admits the viewer and stages the publication,
/// `prepare` selects the viewer's scene (visibility, area mask,
/// actors, filtered commands), and `draw` returns the draw
/// commands for the prepared frame. The three legs mirror
/// `WorldSeatPresentation::receive` / `prepare` / `frame` in
/// `presentation.ts` narrowed to the component-scene publication.
#[derive(Clone, Debug, Default)]
pub struct ComponentSceneLive {
    viewer: String,
    source: Option<ComponentSceneSource>,
    prepared: Option<ComponentSceneContext>,
}

impl ComponentSceneLive {
    /// Create a live viewer before any publication arrives.
    /// `receive` will validate the viewer against
    /// `source.clients` (TS `Component snapshot has no admitted
    /// viewing player`).
    pub fn new(viewer: String) -> Self {
        Self {
            viewer,
            source: None,
            prepared: None,
        }
    }

    pub fn viewer(&self) -> &str {
        &self.viewer
    }

    pub fn has_source(&self) -> bool {
        self.source.is_some()
    }

    pub fn has_prepared(&self) -> bool {
        self.prepared.is_some()
    }

    /// Receive legs (`WorldSeatPresentation::receive` /
    /// `ComponentDrawings::receive` entry point): validate the
    /// viewer admission and stage the publication for the next
    /// `prepare`. The TS validation is the `selectComponentScene`
    /// player lookup; here it runs at receive time so a
    /// non-admitted viewer fails before prepare. A newer
    /// `source` replaces the staged one (revision ordering is
    /// enforced by the caller via `replaceWorld` semantics); the
    /// previously prepared frame is discarded.
    pub fn receive(&mut self, source: ComponentSceneSource) -> Result<(), String> {
        if !source
            .clients
            .iter()
            .any(|client| client.actor == self.viewer)
        {
            return Err("Component snapshot has no admitted viewing player".to_string());
        }
        self.source = Some(source);
        self.prepared = None;
        Ok(())
    }

    /// Prepare leg (`WorldSeatPresentation::prepare` /
    /// `selectComponentScene` in `component-scene.ts`): select
    /// the viewer's scene from the staged source. Discards the
    /// previously staged source only after a successful select;
    /// a failed select leaves the staged source intact so the
    /// caller can retry with corrected inputs.
    pub fn prepare(&mut self) -> Result<ComponentSceneContext, String> {
        let source = self
            .source
            .as_ref()
            .ok_or_else(|| "Component scene has no received publication".to_string())?;
        let prepared = select_component_scene(source, &self.viewer)?;
        // Enforce the visibility capacity guard at prepare time so
        // an over-capacity area mask fails before draw (TS
        // `Uint8Array(32)` copy guard, `check_area_bits` in the
        // visibility kernel). `select_component_scene` already
        // stages it, but we re-validate the prepared mask length.
        stage_area_mask(&source.area_bits)?;
        self.prepared = Some(prepared.clone());
        Ok(prepared)
    }

    /// Draw legs (`WorldSeatPresentation::frame` draw assembly
    /// and the `QvmSceneContext.commands` filter in
    /// `component-scene.ts`): return the draw commands for the
    /// prepared frame. Each command's argv is already filtered
    /// by recipient (`tokenizeCommand(text, "q3")` for the viewer,
    /// empty otherwise); the caller executes them in order.
    pub fn draw(&self) -> Result<Vec<ComponentSceneCommand>, String> {
        let prepared = self
            .prepared
            .as_ref()
            .ok_or_else(|| "Component scene has no prepared frame".to_string())?;
        Ok(prepared.commands.clone())
    }

    /// The full prepared context (`QvmSceneContext` subset) after
    /// `prepare` succeeds. Returns `None` before `prepare`.
    pub fn prepared(&self) -> Option<&ComponentSceneContext> {
        self.prepared.as_ref()
    }

    /// The staged publication, if `receive` succeeded.
    pub fn source(&self) -> Option<&ComponentSceneSource> {
        self.source.as_ref()
    }
}

/// One-shot receive → prepare → draw helper for callers that do
/// not keep a `ComponentSceneLive` across frames. Mirrors the
/// three legs above in one call:
/// admission check, `select_component_scene`, and the filtered
/// draw commands.
pub fn execute_component_scene(
    source: &ComponentSceneSource,
    viewer: &str,
) -> Result<(ComponentSceneContext, Vec<ComponentSceneCommand>), String> {
    let mut live = ComponentSceneLive::new(viewer.to_string());
    live.receive(source.clone())?;
    let context = live.prepare()?;
    let commands = live.draw()?;
    Ok((context, commands))
}

/// Component snapshot assembly inputs as row helpers for
/// callers that build a `ComponentSceneSource` from raw
/// `QvmModScenePublication` rows (the TS `source.entities` /
/// `source.clients` / `source.commands` shape). `player_state`
/// and `player_view_height` are the viewer row's state copied
/// through to the assembled context.
pub fn component_player_for<'a>(
    players: &'a [ComponentPlayer],
    viewer: &str,
) -> Result<&'a ComponentPlayer, String> {
    players
        .iter()
        .find(|player| player.actor == viewer)
        .ok_or_else(|| "Component snapshot has no admitted viewing player".to_string())
}

/// Entity number projection (`source.entities.map(...state.number)`
/// in `component-scene.ts`, stored as `QvmSceneContext.actors[].slot`).
pub fn component_entity_numbers(entities: &[ComponentSnapshotEntity]) -> Vec<i32> {
    entities.iter().map(|entity| entity.number).collect()
}

/// Command publication rows that target `viewer`
/// (`command.recipient === null || command.recipient.equals(viewer)`
/// in `component-scene.ts`).
pub fn component_commands_for_viewer<'a>(
    commands: &'a [ComponentCommandPublication],
    viewer: &str,
) -> Vec<&'a ComponentCommandPublication> {
    commands
        .iter()
        .filter(|command| {
            command.recipient.is_none()
                || command.recipient.as_deref() == Some(viewer)
        })
        .collect()
}


