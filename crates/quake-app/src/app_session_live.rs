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
//! fan-out), `src/app/bootstrap/local-seat-change.ts`
//! (`prepareLocalSeatChange` join/drop preparation, validation and
//! publication over a live session), and
//! `src/app/bootstrap/component-scene.ts`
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
//! publication, world replacement and local-seat publication with
//! retired-resource hand-off, and the component-scene
//! admission → prepare → draw state machine.

use quake_contracts::identity::{ClientId, SeatId};
use quake_contracts::render::RendererBackend;
use quake_contracts::session::{
    InputBatch, SeatPresentation, Simulation, SimulationEvent, SimulationOutput, WorldSnapshot,
};
use quake_world::session::{
    event_targets_seat, ClientOwnershipChanges, EngineSession, ReplaceWorldOutput,
    ReplacementPresentation, RetiredResources, SeatOwnershipChanges, SessionClient,
    SessionConnection, SessionConnectionKind, SessionMode, SessionSeat, WorldLifetime,
};
use quake_world::ResourceScope;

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
// Session queries and teardown (`EngineSession.world` / `snapshot` /
// `clientAt` / `isClosed` / `close`, `WorldLifetime.isClosed` /
// `close`, `SessionClient.isClosed`, `SessionSeat.isClosed`).
// ---------------------------------------------------------------------------

/// The owned client at `slot`, if any (`EngineSession.clientAt` in
/// `session.ts`: a closed client reads as absent).
pub fn live_client_at(session: &EngineSession, slot: u32) -> Option<SessionClient> {
    session.client_at(slot)
}

/// The attached world handle, if any (`EngineSession.world` in
/// `session.ts`). The clone shares the TS object identity, so a
/// caller can hold it across a replacement and observe
/// `live_world_closed` once the retired world is closed.
pub fn live_world(session: &EngineSession) -> Option<WorldLifetime> {
    session.world().cloned()
}

/// The last published snapshot, if any (`EngineSession.snapshot`
/// in `session.ts`; cleared by world replacement and detach).
pub fn live_snapshot(session: &EngineSession) -> Option<&WorldSnapshot> {
    session.snapshot()
}

/// Whether the session is closed (`EngineSession.isClosed`).
pub fn live_session_closed(session: &EngineSession) -> bool {
    session.is_closed()
}

/// Close the whole session (`EngineSession.close` in
/// `session.ts`): world, seats, prepared seats, prepared clients
/// and clients shut down in reverse order. Closing twice is a
/// no-op.
pub fn close_live_session(session: &mut EngineSession) -> Result<(), String> {
    session.close()
}

/// Whether a world lifetime is closed (`WorldLifetime.isClosed`).
pub fn live_world_closed(world: &WorldLifetime) -> bool {
    world.is_closed()
}

/// Close one world lifetime (`WorldLifetime.close` in
/// `session.ts`: simulation first, then world resources). Closing
/// twice is a no-op.
pub fn close_live_world_lifetime(world: &WorldLifetime) -> Result<(), String> {
    world.close()
}

/// Whether a client is closed (`SessionClient.isClosed`).
pub fn live_client_closed(client: &SessionClient) -> bool {
    client.is_closed()
}

/// Whether a seat is closed (`SessionSeat.isClosed`).
pub fn live_seat_closed(seat: &SessionSeat) -> bool {
    seat.is_closed()
}

// ---------------------------------------------------------------------------
// World host legs (`EngineSession.attachWorld` /
// `validateWorldReplacement` / `replaceWorld` / `detachWorld` /
// `closeWorld` in `session.ts`, driven by `application.ts`
// `replaceWorld`).
// ---------------------------------------------------------------------------

/// Attach a simulation as the session world
/// (`EngineSession.attachWorld` in `session.ts`: `replaceWorld`
/// with no ownership changes, closing the retired world before
/// returning the new lifetime).
pub fn attach_live_world(
    session: &mut EngineSession,
    simulation: Box<dyn Simulation>,
) -> Result<WorldLifetime, String> {
    session.attach_world(simulation)
}

/// Validate a world replacement without applying it
/// (`EngineSession.validateWorldReplacement` in `session.ts`:
/// session open, no step running, simulation owned by this
/// session and not already attached, then the ownership-change
/// guards over prepared/retired clients, seats and presentations).
pub fn validate_live_world_replacement(
    session: &EngineSession,
    simulation: &dyn Simulation,
    presentations: &[ReplacementPresentation],
    clients: &ClientOwnershipChanges,
    seats: &SeatOwnershipChanges,
) -> Result<(), String> {
    session.validate_world_replacement(simulation, presentations, clients, seats)
}

/// Replace the session world (`EngineSession.replaceWorld` in
/// `session.ts`). Validates first; on success the prepared
/// clients/seats are published, retained seats swap presentations,
/// retained clients swap world resources, the published snapshot
/// clears, and every retired world/seat/presentation/client is
/// returned in `retired` for the caller to close
/// (`close_retired_live`, TS `retired.close()`).
pub fn replace_live_world(
    session: &mut EngineSession,
    simulation: Box<dyn Simulation>,
    presentations: Vec<ReplacementPresentation>,
    clients: ClientOwnershipChanges,
    seats: SeatOwnershipChanges,
) -> Result<ReplaceWorldOutput, String> {
    session.replace_world(simulation, presentations, clients, seats)
}

/// Detach the current world without closing it
/// (`EngineSession.detachWorld` in `session.ts`): presentations
/// clear, client world resources swap, the published snapshot
/// clears, and the retired bundle is returned for the caller to
/// close.
pub fn detach_live_world(session: &mut EngineSession) -> RetiredResources {
    session.detach_world()
}

/// Detach and close the current world (`EngineSession.closeWorld`
/// in `session.ts`: `detachWorld().close()`).
pub fn close_live_world(session: &mut EngineSession) -> Result<(), String> {
    session.close_world()
}

/// Close one retired bundle (`SessionResource.close` over the
/// `replaceWorld` / `detachWorld` / `publishLocalSeats` result in
/// `session.ts`: `closeAll` in retirement order, collecting every
/// failure into one error).
pub fn close_retired_live(retired: &mut RetiredResources) -> Result<(), String> {
    retired.close()
}

// ---------------------------------------------------------------------------
// Local-seat publication (`EngineSession.validateLocalSeats` /
// `publishLocalSeats` in `session.ts`).
// ---------------------------------------------------------------------------

/// Validate a local-seat change without applying it
/// (`EngineSession.validateLocalSeats` in `session.ts`: session
/// open, no step running, current world not retired, then the
/// ownership-change guards).
pub fn validate_live_local_seats(
    session: &EngineSession,
    presentations: &[ReplacementPresentation],
    clients: &ClientOwnershipChanges,
    seats: &SeatOwnershipChanges,
) -> Result<(), String> {
    session.validate_local_seats(presentations, clients, seats)
}

/// Publish only the changed seats (`EngineSession.publishLocalSeats`
/// in `session.ts`): the current simulation, snapshot and retained
/// client scopes survive. Removed seats/clients and replaced
/// presentations are returned as the retired bundle for the caller
/// to close.
pub fn publish_live_local_seats(
    session: &mut EngineSession,
    presentations: Vec<ReplacementPresentation>,
    clients: ClientOwnershipChanges,
    seats: SeatOwnershipChanges,
) -> Result<RetiredResources, String> {
    session.publish_local_seats(presentations, clients, seats)
}

// ---------------------------------------------------------------------------
// Client connection lifecycle (`SessionClient.replaceConnection` /
// `disconnect` / `clearWorld` / `replaceWorldResources` /
// `worldResources` / `bindSeat` / `validateSeatBinding` / `close`
// and `SessionConnection` in `session.ts`).
// ---------------------------------------------------------------------------

/// Replace one client's live connection
/// (`SessionClient.replaceConnection` in `session.ts`): the fresh
/// connection becomes active and the retired one is returned for
/// the caller to close (`close_live_connection`). Unlike
/// `admit_live_client`'s `connect`, the previous connection is not
/// disconnected first, so its reliable channel survives until the
/// caller retires it. Returns the new connection kind alongside
/// the retired connection.
pub fn replace_live_connection(
    client: &SessionClient,
    kind: SessionConnectionKind,
) -> Result<(SessionConnectionKind, Option<SessionConnection>), String> {
    client.replace_connection(kind)
}

/// The client a connection belongs to (`SessionConnection.client`
/// in `session.ts`).
pub fn live_connection_client(connection: &SessionConnection) -> ClientId {
    connection.client().clone()
}

/// Whether a connection scope is closed
/// (`SessionConnection` `ResourceScope.isClosed`).
pub fn live_connection_closed(connection: &SessionConnection) -> bool {
    connection.is_closed()
}

/// Close one retired connection (`SessionConnection.close` via
/// its `ResourceScope` in `session.ts`).
pub fn close_live_connection(connection: &mut SessionConnection) -> Result<(), String> {
    connection.close().map_err(|error| error.to_string())
}

/// Disconnect one client without closing it
/// (`SessionClient.disconnect` in `session.ts`): seat
/// presentations clear, world resources and the live connection
/// close, and a fresh world-resources scope takes over. This is
/// the per-client leg; retiring the client from the session is
/// `disconnect_live_client` (`closeClient`).
pub fn disconnect_live_connection(client: &SessionClient) -> Result<(), String> {
    client.disconnect()
}

/// Clear one client's world state (`SessionClient.clearWorld` in
/// `session.ts`): seat presentations clear and the previous world
/// resources close; the live connection survives.
pub fn clear_live_client_world(client: &SessionClient) -> Result<(), String> {
    client.clear_world()
}

/// Swap one client's world resources for a fresh scope
/// (`SessionClient.replaceWorldResources` in `session.ts`),
/// returning the previous scope for the caller to close. World
/// replacement runs this for every retained client.
pub fn replace_live_world_resources(client: &SessionClient) -> Result<ResourceScope, String> {
    client.replace_world_resources()
}

/// Assert one client's world resources are usable
/// (`SessionClient.worldResources` getter in `session.ts`, whose
/// `assertOpen` fails on a closed client). The scope object
/// itself is traded through `replace_live_world_resources`.
pub fn check_live_world_resources(client: &SessionClient) -> Result<(), String> {
    client.world_resources()
}

/// Validate binding one seat to one client
/// (`SessionClient.validateSeatBinding` in `session.ts`: both
/// open, seat bound to this client, not already bound).
pub fn validate_live_seat_binding(
    client: &SessionClient,
    seat: &SessionSeat,
) -> Result<(), String> {
    client.validate_seat_binding(seat)
}

/// Bind one seat to its client (`SessionClient.bindSeat` in
/// `session.ts`): the client owns the seat and unbinds it when
/// the seat closes. Publication paths bind on the caller's
/// behalf; this leg serves hosts that assemble seats directly.
pub fn bind_live_seat(client: &SessionClient, seat: &SessionSeat) -> Result<(), String> {
    client.bind_seat(seat)
}

/// Close one client handle directly (`SessionClient.close` in
/// `session.ts`): world resources, the live connection and bound
/// seats shut down with it. Retiring an owned client from its
/// session is `disconnect_live_client` (`closeClient`); this leg
/// serves prepared clients that were never published (the
/// `prepareLocalSeatChange` discard/cleanup path).
pub fn close_live_client(client: &SessionClient) -> Result<(), String> {
    client.close()
}

// ---------------------------------------------------------------------------
// Seat presentation lifecycle (`SessionSeat.attachPresentation` /
// `validatePresentation` / `clearPresentation` / `close` in
// `session.ts`).
// ---------------------------------------------------------------------------

/// Validate one presentation for one seat
/// (`SessionSeat.validatePresentation` in `session.ts`: seat and
/// client open, presentation state bound to this seat and client).
pub fn validate_live_presentation(
    seat: &SessionSeat,
    presentation: &dyn SeatPresentation,
) -> Result<(), String> {
    seat.validate_presentation(presentation)
}

/// Attach one presentation to one seat
/// (`SessionSeat.attachPresentation` in `session.ts`): validates,
/// swaps the presentation lifetime in under a fresh cleanup scope
/// and closes the replaced lifetime.
pub fn attach_live_presentation(
    seat: &SessionSeat,
    presentation: Box<dyn SeatPresentation>,
    cleanup: Box<dyn FnMut() -> Result<(), String> + 'static>,
) -> Result<(), String> {
    seat.attach_presentation(presentation, cleanup)
}

/// Clear one seat's presentation (`SessionSeat.clearPresentation`
/// in `session.ts`): the lifetime scope closes; the seat keeps no
/// presentation until the next attach or publication.
pub fn clear_live_presentation(seat: &SessionSeat) -> Result<(), String> {
    seat.clear_presentation()
}

/// Close one seat handle directly (`SessionSeat.close` in
/// `session.ts`): its presentation clears with it. Retiring an
/// owned seat from its session is `disconnect_live_seat`
/// (`closeSeat`).
pub fn close_live_seat(seat: &SessionSeat) -> Result<(), String> {
    seat.close()
}

// ---------------------------------------------------------------------------
// Live local-seat change (`prepareLocalSeatChange` in
// `local-seat-change.ts`): reserve identities before preparing
// input/assets; source admission belongs to the caller's commit
// boundary. The pure index planning rules live in
// `crate::local_seat_change`; this is the session-bound execution.
// ---------------------------------------------------------------------------

/// One live local-seat change request (`LocalSeatRequest` in
/// `local-seat-change.ts`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LiveLocalSeatRequest {
    Join,
    Drop { seat: SeatId },
}

/// Seat/client capacity for a join (`capacity` in
/// `local-seat-change.ts`: `{ localSeats, clients }`; the
/// `application.ts` caller passes `4` and
/// `simulation.options.maxClients`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LiveSeatCapacity {
    pub local_seats: u32,
    pub clients: u32,
}

/// Preparation phase (`phase` in `local-seat-change.ts`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LiveSeatChangePhase {
    Prepared,
    Published,
    Discarded,
}

impl LiveSeatChangePhase {
    fn as_str(self) -> &'static str {
        match self {
            LiveSeatChangePhase::Prepared => "prepared",
            LiveSeatChangePhase::Published => "published",
            LiveSeatChangePhase::Discarded => "discarded",
        }
    }
}

/// One prepared live local-seat change
/// (`PreparedLocalSeatChange` in `local-seat-change.ts`).
///
/// `validate` re-checks the change against the session (the
/// caller runs it after preparing input/assets, before its commit
/// boundary), `publish` validates again and publishes through
/// `publishLocalSeats`, and `discard` abandons the change, closing
/// the prepared client. The TS world-identity guard
/// (`session.world !== world`) narrows to the seams the Rust
/// session exposes: no current world, or the captured world
/// closed, both read as changed; `validateLocalSeats` separately
/// rejects publication over a retired current world.
pub struct PreparedLiveSeatChange {
    added: Option<SessionLiveSeat>,
    removed: Option<SessionLiveSeat>,
    next: Vec<SessionLiveSeat>,
    world: WorldLifetime,
    clients: ClientOwnershipChanges,
    seats: SeatOwnershipChanges,
    phase: LiveSeatChangePhase,
}

impl PreparedLiveSeatChange {
    /// The reserved joining seat, if this change joins one
    /// (`added` in TS).
    pub fn added(&self) -> Option<&SessionLiveSeat> {
        self.added.as_ref()
    }

    /// The dropping seat, if this change drops one (`removed` in
    /// TS).
    pub fn removed(&self) -> Option<&SessionLiveSeat> {
        self.removed.as_ref()
    }

    /// The seat list after the change, sorted by seat index
    /// (`next` in TS).
    pub fn next(&self) -> &[SessionLiveSeat] {
        &self.next
    }

    /// Whether `publish` has committed (`published` in TS).
    pub fn published(&self) -> bool {
        self.phase == LiveSeatChangePhase::Published
    }

    /// Validate against the session (`validate` in TS): the
    /// change must still be prepared, the captured world must not
    /// have changed, and the ownership change must validate.
    pub fn validate(
        &self,
        session: &EngineSession,
        presentations: &[ReplacementPresentation],
    ) -> Result<(), String> {
        if self.phase != LiveSeatChangePhase::Prepared {
            return Err(format!("Local seat change is {}", self.phase.as_str()));
        }
        if session.world().is_none() || self.world.is_closed() {
            return Err("Local player world changed during preparation".to_string());
        }
        session.validate_local_seats(presentations, &self.clients, &self.seats)
    }

    /// Publish the change (`publish` in TS): validate, then
    /// `publishLocalSeats`. The phase flips to published only
    /// after the session accepts, so a failed publish can still be
    /// discarded. Returns the retired bundle for the caller to
    /// close.
    pub fn publish(
        &mut self,
        session: &mut EngineSession,
        presentations: Vec<ReplacementPresentation>,
    ) -> Result<RetiredResources, String> {
        self.validate(session, &presentations)?;
        let clients = std::mem::take(&mut self.clients);
        let seats = std::mem::take(&mut self.seats);
        let retired = session.publish_local_seats(presentations, clients, seats)?;
        self.phase = LiveSeatChangePhase::Published;
        Ok(retired)
    }

    /// Abandon the change (`discard` in TS): a no-op once
    /// published or discarded; otherwise the prepared client
    /// closes (its prepared seat closes with it).
    pub fn discard(&mut self) -> Result<(), String> {
        if self.phase != LiveSeatChangePhase::Prepared {
            return Ok(());
        }
        self.phase = LiveSeatChangePhase::Discarded;
        if let Some(added) = &self.added {
            added.client.close()?;
        }
        Ok(())
    }
}

/// Prepare one live local-seat change (`prepareLocalSeatChange`
/// in `local-seat-change.ts`).
///
/// Requires an active world (`Local player changes require an
/// active world`). A join reserves the first free seat index
/// (`All local player slots are occupied` at capacity) and the
/// first free client slot (`The server has no free player slots`),
/// then prepares the client and seat without publishing them; a
/// failed seat preparation closes the prepared client, aggregating
/// both failures (`Local player preparation and cleanup failed`)
/// when cleanup also fails. A drop resolves the seat from
/// `current` (`Local player is no longer active`). Nothing is
/// published until `PreparedLiveSeatChange::publish`.
pub fn prepare_live_local_seat_change(
    session: &mut EngineSession,
    current: &[SessionLiveSeat],
    request: &LiveLocalSeatRequest,
    capacity: LiveSeatCapacity,
) -> Result<PreparedLiveSeatChange, String> {
    let world = match session.world() {
        Some(world) if !world.is_closed() => world.clone(),
        _ => return Err("Local player changes require an active world".to_string()),
    };
    let mut added: Option<SessionLiveSeat> = None;
    let mut removed: Option<SessionLiveSeat> = None;
    match request {
        LiveLocalSeatRequest::Join => {
            let mut index = 0u32;
            while current.iter().any(|local| local.seat.id().index() == index) {
                index += 1;
            }
            if index >= capacity.local_seats {
                return Err("All local player slots are occupied".to_string());
            }
            let mut slot = 0u32;
            while slot < capacity.clients && session.client_at(slot).is_some() {
                slot += 1;
            }
            if slot >= capacity.clients {
                return Err("The server has no free player slots".to_string());
            }
            let client = session.prepare_client(slot, None)?;
            match session.prepare_seat(index, &client, None) {
                Ok(seat) => added = Some(SessionLiveSeat::new(client, seat)),
                Err(error) => {
                    return match client.close() {
                        Ok(()) => Err(error),
                        Err(cleanup) => Err(format!(
                            "Local player preparation and cleanup failed: {error}; {cleanup}"
                        )),
                    };
                }
            }
        }
        LiveLocalSeatRequest::Drop { seat } => {
            removed = Some(
                current
                    .iter()
                    .find(|local| local.seat.id().equals(seat))
                    .cloned()
                    .ok_or_else(|| "Local player is no longer active".to_string())?,
            );
        }
    }
    let clients = ClientOwnershipChanges {
        added: added.iter().map(|local| local.client.clone()).collect(),
        removed: removed.iter().map(|local| local.client.clone()).collect(),
    };
    let seats = SeatOwnershipChanges {
        added: added.iter().map(|local| local.seat.clone()).collect(),
        removed: removed.iter().map(|local| local.seat.clone()).collect(),
    };
    let mut next: Vec<SessionLiveSeat> = current
        .iter()
        .filter(|local| {
            removed
                .as_ref()
                .is_none_or(|dropped| !local.seat.id().equals(&dropped.seat.id()))
        })
        .cloned()
        .collect();
    if let Some(joined) = &added {
        next.push(joined.clone());
    }
    next.sort_by_key(|local| local.seat.id().index());
    Ok(PreparedLiveSeatChange {
        added,
        removed,
        next,
        world,
        clients,
        seats,
        phase: LiveSeatChangePhase::Prepared,
    })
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


