// SPDX-License-Identifier: GPL-2.0-or-later
//! Session ownership state machines.
//! Port of `src/world/session/session.ts`: `WorldLifetime`,
//! `SessionClient`, `SessionSeat`, and `EngineSession` over the
//! `SessionResource` scope, with `Simulation`/`SeatPresentation` host
//! traits from `quake-contracts` stored as `Box<dyn …>`.
//!
//! Handles are `Rc<RefCell<…>>` clones sharing one state machine (TS
//! object identity); client↔seat back-references cycle like TS and
//! break on close. `step_async` runs the synchronous `step` because
//! the `Simulation` contract has no `stepAsync`; a progress callback
//! observes the single output frame.
//!
//! Mod execution legs ([`EngineSession::step_with_mods`] and friends)
//! compose the simulation step with the [`SessionMods`](crate::session_mods::SessionMods)
//! owner the way `runtime.ts` drives `modOwner` at frame-exit and at
//! checkpoint boundaries: the snapshot frame advances the mods, and
//! checkpoint/restore captures and replays `SaveImage.mods` through
//! the mods owner, which the session does not retain.

use quake_contracts::identity::{ClientId, IdentityOwner, SeatId, SessionId};
use quake_contracts::mods::ModTravelCheckpoint;
use quake_contracts::render::{RenderFrame, RendererBackend};
use quake_contracts::session::{
    InputBatch, SaveImage, SeatPresentation, Simulation, SimulationEvent, SimulationOutput,
    SimulationProgress, WorldSnapshot,
};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use crate::resources::{CloseError, ResourceScope, SessionResource};
use crate::session_mods::{SessionMods, SessionModsOptions};

/// `closeAll` in `src/world/session/session.ts`: close each resource in
/// order, collecting every failure into one `AggregateError`-style
/// message.
fn close_all(resources: &mut [&mut dyn SessionResource], message: &str) -> Result<(), String> {
    let mut errors: Vec<String> = Vec::new();
    for resource in resources {
        if let Err(error) = resource.close() {
            errors.push(error);
        }
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(format!("{}: {}", message, errors.join("; ")))
    }
}

/// Close a scope field without holding the owner's cell borrow: the
/// deferred cleanups mirror TS closures that read `this`, so they may
/// reborrow the owner while running.
fn close_field<F>(
    cell: &Rc<RefCell<F>>,
    scope: fn(&mut F) -> &mut ResourceScope,
) -> Result<(), CloseError> {
    let mut taken = {
        let mut borrowed = cell.borrow_mut();
        let name = scope(&mut borrowed).name().to_string();
        std::mem::replace(scope(&mut borrowed), ResourceScope::new(&name))
    };
    let result = taken.close();
    {
        let mut borrowed = cell.borrow_mut();
        std::mem::swap(scope(&mut borrowed), &mut taken);
    }
    result
}

/// `eventTargetsSeat` in `src/world/session/session.ts`.
pub fn event_targets_seat(event: &SimulationEvent, seat: &SeatId, client: &ClientId) -> bool {
    match &event.audience {
        quake_contracts::session::EventAudience::World => true,
        quake_contracts::session::EventAudience::Seat { seat: event_seat } => {
            event_seat.equals(seat)
        }
        quake_contracts::session::EventAudience::Client { client: event_client } => {
            event_client.slot() == client.slot() && event_client.generation() == client.generation()
        }
    }
}

/// Connection kind (`"loopback" | "remote" | "demo"`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SessionConnectionKind {
    Loopback,
    Remote,
    Demo,
}

impl SessionConnectionKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            SessionConnectionKind::Loopback => "loopback",
            SessionConnectionKind::Remote => "remote",
            SessionConnectionKind::Demo => "demo",
        }
    }
}

/// A connection's reliable channel/download handles survive replacement
/// of its active world.
pub struct SessionConnection {
    scope: ResourceScope,
    client: ClientId,
    kind: SessionConnectionKind,
}

impl SessionConnection {
    pub fn new(client: ClientId, kind: SessionConnectionKind) -> Self {
        Self {
            scope: ResourceScope::new(&format!("Client {} {} connection", client.slot(), kind.as_str())),
            client,
            kind,
        }
    }

    pub fn client(&self) -> &ClientId {
        &self.client
    }

    pub fn kind(&self) -> SessionConnectionKind {
        self.kind
    }

    pub fn is_closed(&self) -> bool {
        self.scope.is_closed()
    }

    pub fn assert_open(&self) -> Result<(), String> {
        self.scope.assert_open()
    }

    pub fn defer(&mut self, cleanup: impl FnMut() -> Result<(), String> + 'static) -> Result<(), String> {
        self.scope.defer(cleanup)
    }

    pub fn own(&mut self, resource: impl SessionResource + 'static) -> Result<(), String> {
        self.scope.own(resource)
    }

    pub fn close(&mut self) -> Result<(), CloseError> {
        self.scope.close()
    }

    pub fn scope(&self) -> &ResourceScope {
        &self.scope
    }
}

impl SessionResource for SessionConnection {
    fn close(&mut self) -> Result<(), String> {
        self.scope.close().map_err(|error| error.to_string())
    }
}

/// `WorldLifetime` in `src/world/session/session.ts`: owns one
/// simulation plus the world resources scope.
#[derive(Clone)]
pub struct WorldLifetime {
    inner: Rc<RefCell<WorldLifetimeInner>>,
}

struct WorldLifetimeInner {
    simulation: Box<dyn Simulation>,
    resources: ResourceScope,
    closed: bool,
}

impl WorldLifetime {
    pub fn new(simulation: Box<dyn Simulation>) -> WorldLifetime {
        WorldLifetime {
            inner: Rc::new(RefCell::new(WorldLifetimeInner {
                simulation,
                resources: ResourceScope::new("World resources"),
                closed: false,
            })),
        }
    }

    pub fn is_closed(&self) -> bool {
        self.inner.borrow().closed
    }

    /// `WorldLifetime.close` in `src/world/session/session.ts`:
    /// `closeAll([simulation, resources])` (simulation first). The
    /// scope is closed outside the cell borrow; `isClosed` comes from
    /// the lifetime flag, so the fresh placeholder never leaks.
    pub fn close(&self) -> Result<(), String> {
        let mut resources = {
            let mut inner = self.inner.borrow_mut();
            if inner.closed {
                return Ok(());
            }
            inner.closed = true;
            std::mem::replace(&mut inner.resources, ResourceScope::new("World resources"))
        };
        // TS closeAll order: simulation first, then resources.
        self.inner.borrow_mut().simulation.close();
        resources.close().map_err(|error| error.to_string())
    }
}

impl SessionResource for WorldLifetime {
    fn close(&mut self) -> Result<(), String> {
        WorldLifetime::close(self)
    }
}

/// One retired world/client/seat/scope from a session transition; the
/// `SessionResource` returned by `replaceWorld`/`detachWorld` in
/// `src/world/session/session.ts`. Close order is retirement order.
pub struct RetiredResources {
    items: Vec<RetiredResource>,
}

/// A retired resource in `RetiredResources` close order.
pub enum RetiredResource {
    World(WorldLifetime),
    Client(SessionClient),
    Seat(SessionSeat),
    Scope(ResourceScope),
}

impl RetiredResources {
    pub fn new(items: Vec<RetiredResource>) -> RetiredResources {
        RetiredResources { items }
    }

    /// `closeAll(retired, …)` in `src/world/session/session.ts`.
    pub fn close(&mut self) -> Result<(), String> {
        let mut errors: Vec<String> = Vec::new();
        for item in self.items.iter_mut() {
            let result = match item {
                RetiredResource::World(world) => world.close(),
                RetiredResource::Client(client) => client.close(),
                RetiredResource::Seat(seat) => seat.close(),
                RetiredResource::Scope(scope) => scope.close().map_err(|error| error.to_string()),
            };
            if let Err(error) = result {
                errors.push(error);
            }
        }
        if errors.is_empty() {
            Ok(())
        } else {
            Err(format!("Retired world shutdown failed: {}", errors.join("; ")))
        }
    }
}

impl SessionResource for RetiredResources {
    fn close(&mut self) -> Result<(), String> {
        self.close()
    }
}

/// `SessionClient` in `src/world/session/session.ts`.
#[derive(Clone)]
pub struct SessionClient {
    inner: Rc<RefCell<SessionClientInner>>,
}

struct SessionClientInner {
    id: ClientId,
    resources: ResourceScope,
    seats: Vec<SessionSeat>,
    active_resources: ResourceScope,
    active_connection: Option<SessionConnection>,
}

impl SessionClient {
    pub fn new(id: ClientId) -> SessionClient {
        let inner = Rc::new(RefCell::new(SessionClientInner {
            id,
            resources: ResourceScope::new("Client resources"),
            seats: Vec::new(),
            active_resources: ResourceScope::new("Client world resources"),
            active_connection: None,
        }));
        let this = SessionClient { inner: inner.clone() };
        {
            let mut borrowed = inner.borrow_mut();
            let active = inner.clone();
            borrowed
                .resources
                .defer(move || {
                    close_field(&active, |inner: &mut SessionClientInner| {
                        &mut inner.active_resources
                    })
                    .map_err(|error| error.to_string())
                })
                .expect("fresh client scope is open");
            let disconnect = this.clone();
            borrowed
                .resources
                .defer(move || disconnect.disconnect())
                .expect("fresh client scope is open");
        }
        this
    }

    pub fn id(&self) -> ClientId {
        self.inner.borrow().id.clone()
    }

    pub fn is_closed(&self) -> bool {
        self.inner.borrow().resources.is_closed()
    }

    /// `SessionClient.worldResources` (open check) in
    /// `src/world/session/session.ts`. The scope object itself is
    /// traded for `replace_world_resources`.
    pub fn world_resources(&self) -> Result<(), String> {
        self.inner.borrow().resources.assert_open()
    }

    /// `SessionClient.connection` in `src/world/session/session.ts`:
    /// the kind of the live connection, if any.
    pub fn connection_kind(&self) -> Option<SessionConnectionKind> {
        self.inner.borrow().active_connection.as_ref().map(|connection| connection.kind())
    }

    pub fn validate_seat_binding(&self, seat: &SessionSeat) -> Result<(), String> {
        self.inner.borrow().resources.assert_open()?;
        seat.inner.borrow().resources.assert_open()?;
        let seat_client = seat.client();
        if !Rc::ptr_eq(&seat_client.inner, &self.inner) {
            return Err("Seat belongs to another client".to_string());
        }
        if self
            .inner
            .borrow()
            .seats
            .iter()
            .any(|bound| Rc::ptr_eq(&bound.inner, &seat.inner))
        {
            return Err("Seat is already bound".to_string());
        }
        Ok(())
    }

    pub fn bind_seat(&self, seat: &SessionSeat) -> Result<(), String> {
        self.validate_seat_binding(seat)?;
        self.inner.borrow_mut().seats.push(seat.clone());
        {
            let seats = self.inner.clone();
            let bound = seat.clone();
            seat.inner
                .borrow_mut()
                .resources
                .defer(move || {
                    seats
                        .borrow_mut()
                        .seats
                        .retain(|other| !Rc::ptr_eq(&other.inner, &bound.inner));
                    Ok(())
                })
                .expect("open seat scope accepts the binding defer");
        }
        self.inner.borrow_mut().resources.own(seat.clone())?;
        Ok(())
    }

    /// `SessionClient.connect` in `src/world/session/session.ts`.
    pub fn connect(&self, kind: SessionConnectionKind) -> Result<(), String> {
        self.inner.borrow().resources.assert_open()?;
        self.disconnect()?;
        self.replace_connection(kind)?;
        Ok(())
    }

    /// `SessionClient.replaceConnection` in
    /// `src/world/session/session.ts`: retires the live connection and
    /// returns it for the caller to close.
    pub fn replace_connection(
        &self,
        kind: SessionConnectionKind,
    ) -> Result<(SessionConnectionKind, Option<SessionConnection>), String> {
        self.inner.borrow().resources.assert_open()?;
        let (connection, retired) = {
            let mut borrowed = self.inner.borrow_mut();
            let retired = borrowed.active_connection.take();
            let connection = SessionConnection::new(borrowed.id.clone(), kind);
            let kind = connection.kind();
            borrowed.active_connection = Some(connection);
            (kind, retired)
        };
        Ok((connection, retired))
    }

    /// `SessionClient.disconnect` in `src/world/session/session.ts`.
    pub fn disconnect(&self) -> Result<(), String> {
        let (connection, active) = {
            let mut borrowed = self.inner.borrow_mut();
            let connection = borrowed.active_connection.take();
            let active = std::mem::replace(
                &mut borrowed.active_resources,
                ResourceScope::new("Client world resources"),
            );
            (connection, active)
        };
        let mut errors: Vec<String> = Vec::new();
        if let Err(error) = self.clear_seat_presentations() {
            errors.push(error);
        }
        let mut active = active;
        if let Err(error) = active.close() {
            errors.push(error.to_string());
        }
        if let Some(mut connection) = connection {
            if let Err(error) = connection.close() {
                errors.push(error.to_string());
            }
        }
        if errors.is_empty() {
            Ok(())
        } else {
            Err(format!("Client disconnect failed: {}", errors.join("; ")))
        }
    }

    /// `SessionClient.clearWorld` in `src/world/session/session.ts`.
    pub fn clear_world(&self) -> Result<(), String> {
        let previous = self.replace_world_resources()?;
        let mut errors: Vec<String> = Vec::new();
        if let Err(error) = self.clear_seat_presentations() {
            errors.push(error);
        }
        let mut previous = previous;
        if let Err(error) = previous.close() {
            errors.push(error.to_string());
        }
        if errors.is_empty() {
            Ok(())
        } else {
            Err(format!(
                "Client world shutdown failed: {}",
                errors.join("; ")
            ))
        }
    }

    /// `SessionClient.replaceWorldResources` in
    /// `src/world/session/session.ts`.
    pub fn replace_world_resources(&self) -> Result<ResourceScope, String> {
        self.inner.borrow().resources.assert_open()?;
        let mut borrowed = self.inner.borrow_mut();
        Ok(std::mem::replace(
            &mut borrowed.active_resources,
            ResourceScope::new("Client world resources"),
        ))
    }

    pub fn close(&self) -> Result<(), String> {
        close_field(&self.inner, |inner: &mut SessionClientInner| {
            &mut inner.resources
        })
        .map_err(|error| error.to_string())
    }

    fn clear_seat_presentations(&self) -> Result<(), String> {
        let mut errors: Vec<String> = Vec::new();
        for seat in self.inner.borrow().seats.clone() {
            if let Err(error) = seat.clear_presentation() {
                errors.push(error);
            }
        }
        if errors.is_empty() {
            Ok(())
        } else {
            Err(format!(
                "Seat presentation shutdown failed: {}",
                errors.join("; ")
            ))
        }
    }
}

impl SessionResource for SessionClient {
    fn close(&mut self) -> Result<(), String> {
        SessionClient::close(self)
    }
}

/// `SessionSeat` in `src/world/session/session.ts`.
#[derive(Clone)]
pub struct SessionSeat {
    inner: Rc<RefCell<SessionSeatInner>>,
}

struct SessionSeatInner {
    id: SeatId,
    client: SessionClient,
    resources: ResourceScope,
    presentation: Option<PresentationLifetime>,
}

pub struct PresentationLifetime {
    presentation: Box<dyn SeatPresentation>,
    resources: ResourceScope,
}

impl SessionSeat {
    pub fn new(id: SeatId, client: SessionClient) -> SessionSeat {
        let inner = Rc::new(RefCell::new(SessionSeatInner {
            id,
            client: client.clone(),
            resources: ResourceScope::new("Seat resources"),
            presentation: None,
        }));
        let this = SessionSeat { inner: inner.clone() };
        {
            let clear = this.clone();
            inner
                .borrow_mut()
                .resources
                .defer(move || clear.clear_presentation())
                .expect("fresh seat scope is open");
        }
        this
    }

    pub fn id(&self) -> SeatId {
        self.inner.borrow().id.clone()
    }

    pub fn client(&self) -> SessionClient {
        self.inner.borrow().client.clone()
    }

    pub fn is_closed(&self) -> bool {
        self.inner.borrow().resources.is_closed()
    }

    pub fn validate_presentation(&self, presentation: &dyn SeatPresentation) -> Result<(), String> {
        self.inner.borrow().resources.assert_open()?;
        if self.inner.borrow().client.is_closed() {
            return Err("Seat client is closed".to_string());
        }
        let state = presentation.state();
        let (id, client_id) = {
            let borrowed = self.inner.borrow();
            (borrowed.id.clone(), borrowed.client.id())
        };
        let same_client = state.client.slot() == client_id.slot()
            && state.client.generation() == client_id.generation();
        if !state.seat.equals(&id) || !same_client {
            return Err("Presentation belongs to another seat or client".to_string());
        }
        Ok(())
    }

    /// `SessionSeat.attachPresentation` in `src/world/session/session.ts`
    /// (TS returns the new presentation scope; here the seat owns it
    /// and closes it on replace/clear).
    pub fn attach_presentation(
        &self,
        presentation: Box<dyn SeatPresentation>,
        cleanup: Box<dyn FnMut() -> Result<(), String> + 'static>,
    ) -> Result<(), String> {
        self.validate_presentation(&*presentation)?;
        let index = self.id().index();
        let mut resources = ResourceScope::new(&format!("Seat {index} presentation"));
        resources.defer(cleanup)?;
        let previous = self.replace_presentation(Some(PresentationLifetime {
            presentation,
            resources,
        }));
        if let Some(mut previous) = previous {
            previous.close().map_err(|error| error.to_string())?;
        }
        Ok(())
    }

    /// `SessionSeat.replacePresentation` in `src/world/session/session.ts`:
    /// swap the lifetime, returning the previous scope.
    pub fn replace_presentation(
        &self,
        lifetime: Option<PresentationLifetime>,
    ) -> Option<ResourceScope> {
        let mut borrowed = self.inner.borrow_mut();
        let previous = std::mem::replace(&mut borrowed.presentation, lifetime);
        previous.map(|lifetime| lifetime.resources)
    }

    /// `SessionSeat.clearPresentation` in `src/world/session/session.ts`.
    pub fn clear_presentation(&self) -> Result<(), String> {
        let lifetime = self.inner.borrow_mut().presentation.take();
        match lifetime {
            None => Ok(()),
            Some(mut lifetime) => lifetime
                .resources
                .close()
                .map_err(|error| error.to_string()),
        }
    }

    /// `SessionSeat.receive` in `src/world/session/session.ts`. The
    /// presentation is taken out for the callback and restored, so a
    /// reentrant `receive`/`present` during it observes no presentation
    /// instead of double-borrowing the cell (TS shares the object).
    pub fn receive(&self, events: &[SimulationEvent]) -> Result<(), String> {
        self.inner.borrow().resources.assert_open()?;
        let (seat_id, client_id) = {
            let borrowed = self.inner.borrow();
            (borrowed.id.clone(), borrowed.client.id())
        };
        let filtered: Vec<SimulationEvent> = events
            .iter()
            .filter(|event| event_targets_seat(event, &seat_id, &client_id))
            .cloned()
            .collect();
        let mut lifetime = self.inner.borrow_mut().presentation.take();
        if let Some(lifetime) = lifetime.as_mut() {
            lifetime.presentation.receive(&filtered);
        }
        self.inner.borrow_mut().presentation = lifetime;
        Ok(())
    }

    /// `SessionSeat.present` in `src/world/session/session.ts`.
    pub fn present(
        &self,
        snapshot: &WorldSnapshot,
        backend: &mut dyn RendererBackend,
    ) -> Result<RenderFrame, String> {
        self.inner.borrow().resources.assert_open()?;
        if snapshot.session.token() != self.inner.borrow().id.token() {
            return Err("Snapshot belongs to another session".to_string());
        }
        let frame = {
            let borrowed = self.inner.borrow();
            match borrowed.presentation.as_ref() {
                None => return Err("Seat has no presentation".to_string()),
                Some(lifetime) => lifetime.presentation.frame(snapshot),
            }
        };
        {
            let mut borrowed = self.inner.borrow_mut();
            match borrowed.presentation.as_mut() {
                None => return Err("Seat has no presentation".to_string()),
                Some(lifetime) => lifetime.presentation.render(&frame, backend),
            }
        }
        Ok(frame)
    }

    pub fn close(&self) -> Result<(), String> {
        close_field(&self.inner, |inner: &mut SessionSeatInner| {
            &mut inner.resources
        })
        .map_err(|error| error.to_string())
    }
}

impl SessionResource for SessionSeat {
    fn close(&mut self) -> Result<(), String> {
        SessionSeat::close(self)
    }
}

/// `SessionMode` in `src/world/session/session.ts`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SessionMode {
    Headless,
    Local,
}

/// Client ownership change (`replaceWorld` `clients` argument).
#[derive(Clone, Default)]
pub struct ClientOwnershipChanges {
    pub added: Vec<SessionClient>,
    pub removed: Vec<SessionClient>,
}

/// Seat ownership change (`replaceWorld` `seats` argument).
#[derive(Clone, Default)]
pub struct SeatOwnershipChanges {
    pub added: Vec<SessionSeat>,
    pub removed: Vec<SessionSeat>,
}

/// One replacement presentation entry (`replaceWorld` `presentations`).
pub struct ReplacementPresentation {
    pub seat: SessionSeat,
    pub presentation: Box<dyn SeatPresentation>,
    pub cleanup: Box<dyn FnMut() -> Result<(), String> + 'static>,
}

/// `EngineSession.replaceWorld` result in `src/world/session/session.ts`.
pub struct ReplaceWorldOutput {
    pub world: WorldLifetime,
    pub retired: RetiredResources,
}

fn client_key(client: &SessionClient) -> usize {
    Rc::as_ptr(&client.inner) as usize
}

fn seat_key(seat: &SessionSeat) -> usize {
    Rc::as_ptr(&seat.inner) as usize
}

/// `EngineSession` in `src/world/session/session.ts`: one session calls
/// one simulation. Presentation never advances the simulation.
pub struct EngineSession {
    resources: ResourceScope,
    identity: IdentityOwner,
    session: SessionId,
    mode: SessionMode,
    clients: HashMap<u32, SessionClient>,
    prepared_clients: Rc<RefCell<HashMap<usize, Option<SessionClient>>>>,
    seats: HashMap<u32, SessionSeat>,
    prepared_seats: Rc<RefCell<HashMap<usize, Option<SessionSeat>>>>,
    generations: HashMap<u32, i64>,
    current_world: Option<WorldLifetime>,
    published: Option<WorldSnapshot>,
    stepping: bool,
}

impl EngineSession {
    pub fn new(identity: IdentityOwner, mode: SessionMode) -> EngineSession {
        let session = identity.session().clone();
        EngineSession {
            resources: ResourceScope::new("Session resources"),
            identity,
            session,
            mode,
            clients: HashMap::new(),
            prepared_clients: Rc::new(RefCell::new(HashMap::new())),
            seats: HashMap::new(),
            prepared_seats: Rc::new(RefCell::new(HashMap::new())),
            generations: HashMap::new(),
            current_world: None,
            published: None,
            stepping: false,
        }
    }

    pub fn is_closed(&self) -> bool {
        self.resources.is_closed()
    }

    pub fn world(&self) -> Option<&WorldLifetime> {
        self.current_world.as_ref()
    }

    pub fn snapshot(&self) -> Option<&WorldSnapshot> {
        self.published.as_ref()
    }

    pub fn client_at(&self, slot: u32) -> Option<SessionClient> {
        self.clients
            .get(&slot)
            .filter(|client| !client.is_closed())
            .cloned()
    }

    /// `EngineSession.attachWorld` in `src/world/session/session.ts`.
    pub fn attach_world(&mut self, simulation: Box<dyn Simulation>) -> Result<WorldLifetime, String> {
        let output = self.replace_world(
            simulation,
            Vec::new(),
            ClientOwnershipChanges::default(),
            SeatOwnershipChanges::default(),
        )?;
        let mut retired = output.retired;
        retired.close()?;
        Ok(output.world)
    }

    pub fn validate_world_replacement(
        &self,
        simulation: &dyn Simulation,
        presentations: &[ReplacementPresentation],
        clients: &ClientOwnershipChanges,
        seats: &SeatOwnershipChanges,
    ) -> Result<(), String> {
        self.resources.assert_open()?;
        if self.stepping {
            return Err("Cannot replace a world during simulation.step".to_string());
        }
        if simulation.session() != &self.session {
            return Err("Simulation belongs to another session".to_string());
        }
        if let Some(world) = &self.current_world {
            let current = &*world.inner.borrow().simulation;
            if std::ptr::eq(current, simulation) {
                return Err("Simulation is already attached".to_string());
            }
        }
        self.validate_ownership_change(presentations, clients, seats)
    }

    fn validate_ownership_change(
        &self,
        presentations: &[ReplacementPresentation],
        clients: &ClientOwnershipChanges,
        seats: &SeatOwnershipChanges,
    ) -> Result<(), String> {
        let mut additions: HashMap<u32, SessionClient> = HashMap::new();
        let mut removals: Vec<SessionClient> = Vec::new();
        let mut seat_additions: HashMap<u32, SessionSeat> = HashMap::new();
        let mut seat_removals: Vec<SessionSeat> = Vec::new();
        let prepared_clients = self.prepared_clients.borrow();
        let prepared_seats = self.prepared_seats.borrow();
        for seat in &seats.removed {
            if seat_removals
                .iter()
                .any(|removed| Rc::ptr_eq(&removed.inner, &seat.inner))
            {
                return Err("Duplicate retired seat".to_string());
            }
            let owned = self
                .seats
                .get(&seat.id().index())
                .is_some_and(|current| Rc::ptr_eq(&current.inner, &seat.inner));
            if !owned || seat.is_closed() {
                return Err("Retired seat is not owned by this session".to_string());
            }
            seat_removals.push(seat.clone());
        }
        for client in &clients.removed {
            if removals
                .iter()
                .any(|removed| Rc::ptr_eq(&removed.inner, &client.inner))
            {
                return Err("Duplicate retired client".to_string());
            }
            let owned = self
                .clients
                .get(&client.id().slot())
                .is_some_and(|current| Rc::ptr_eq(&current.inner, &client.inner));
            if !owned || client.is_closed() {
                return Err("Retired client is not owned by this session".to_string());
            }
            if self.seats.values().any(|seat| {
                let seat_client = seat.client();
                Rc::ptr_eq(&seat_client.inner, &client.inner)
                    && !seat.is_closed()
                    && !seat_removals
                        .iter()
                        .any(|removed| Rc::ptr_eq(&removed.inner, &seat.inner))
            }) {
                return Err(
                    "Cannot retire a client with a local seat during world replacement".to_string(),
                );
            }
            removals.push(client.clone());
        }
        for client in &clients.added {
            let incumbent: Option<Option<SessionClient>> = prepared_clients
                .get(&client_key(client))
                .map(|option| option.as_ref().cloned());
            if client.is_closed() || incumbent.is_none() {
                return Err("Replacement client was not prepared by this session".to_string());
            }
            if additions.contains_key(&client.id().slot()) {
                return Err("Duplicate prepared client slot".to_string());
            }
            let existing = self.clients.get(&client.id().slot());
            client_incumbent_ok(existing, incumbent.as_ref().unwrap(), &removals)?;
            if incumbent.as_ref().unwrap().is_none()
                && existing.is_some_and(|current| !current.is_closed())
            {
                return Err(format!("Client slot {} is occupied", client.id().slot()));
            }
            additions.insert(client.id().slot(), client.clone());
        }
        for seat in &seats.added {
            let incumbent: Option<Option<SessionSeat>> = prepared_seats
                .get(&seat_key(seat))
                .map(|option| option.as_ref().cloned());
            if seat.is_closed() || incumbent.is_none() {
                return Err("Replacement seat was not prepared by this session".to_string());
            }
            if seat_additions.contains_key(&seat.id().index()) {
                return Err("Duplicate prepared seat slot".to_string());
            }
            let client = seat.client();
            let client_ok = !client.is_closed()
                && !removals
                    .iter()
                    .any(|removed| Rc::ptr_eq(&removed.inner, &client.inner))
                && (self
                    .clients
                    .get(&client.id().slot())
                    .is_some_and(|current| Rc::ptr_eq(&current.inner, &client.inner))
                    || additions
                        .get(&client.id().slot())
                        .is_some_and(|current| Rc::ptr_eq(&current.inner, &client.inner)));
            if !client_ok {
                return Err("Replacement seat client is not published by this transition".to_string());
            }
            client.validate_seat_binding(seat)?;
            let existing = self.seats.get(&seat.id().index());
            seat_incumbent_ok(existing, incumbent.as_ref().unwrap(), &seat_removals)?;
            if incumbent.as_ref().unwrap().is_none()
                && existing.is_some_and(|current| !current.is_closed())
            {
                return Err(format!("Seat {} is occupied", seat.id().index()));
            }
            seat_additions.insert(seat.id().index(), seat.clone());
        }
        drop(prepared_clients);
        drop(prepared_seats);
        let mut presented: Vec<usize> = Vec::new();
        for entry in presentations {
            let seat_key = seat_key(&entry.seat);
            let owned = self
                .seats
                .get(&entry.seat.id().index())
                .is_some_and(|current| Rc::ptr_eq(&current.inner, &entry.seat.inner));
            let added = seat_additions
                .get(&entry.seat.id().index())
                .is_some_and(|current| Rc::ptr_eq(&current.inner, &entry.seat.inner));
            if seat_removals
                .iter()
                .any(|removed| Rc::ptr_eq(&removed.inner, &entry.seat.inner))
                || (!owned && !added)
            {
                return Err("Presentation seat is not owned by this session".to_string());
            }
            if presented.contains(&seat_key) {
                return Err("Duplicate replacement presentation".to_string());
            }
            entry.seat.validate_presentation(&*entry.presentation)?;
            presented.push(seat_key);
        }
        Ok(())
    }

    /// `EngineSession.replaceWorld` in `src/world/session/session.ts`.
    pub fn replace_world(
        &mut self,
        simulation: Box<dyn Simulation>,
        presentations: Vec<ReplacementPresentation>,
        clients: ClientOwnershipChanges,
        seats: SeatOwnershipChanges,
    ) -> Result<ReplaceWorldOutput, String> {
        self.validate_world_replacement(&*simulation, &presentations, &clients, &seats)?;
        let additions: HashMap<u32, SessionClient> = clients
            .added
            .iter()
            .map(|client| (client.id().slot(), client.clone()))
            .collect();
        let removals: Vec<SessionClient> = clients.removed.clone();
        let mut next_presentations: Vec<(SessionSeat, PresentationLifetime)> = Vec::new();
        for entry in presentations {
            let index = entry.seat.id().index();
            let mut resources = ResourceScope::new(&format!("Seat {index} presentation"));
            resources.defer(entry.cleanup)?;
            next_presentations.push((
                entry.seat.clone(),
                PresentationLifetime {
                    presentation: entry.presentation,
                    resources,
                },
            ));
        }
        let world = WorldLifetime::new(simulation);
        let mut retired: Vec<RetiredResource> = Vec::new();
        if let Some(current) = self.current_world.take() {
            retired.push(RetiredResource::World(current));
        }
        for seat in &seats.removed {
            self.seats.remove(&seat.id().index());
            retired.push(RetiredResource::Seat(seat.clone()));
        }
        for seat in &seats.added {
            seat.client().bind_seat(seat)?;
            self.seats.insert(seat.id().index(), seat.clone());
            self.prepared_seats.borrow_mut().remove(&seat_key(seat));
        }
        for seat in self.seats.values() {
            let next = next_presentations
                .iter()
                .position(|(seat_id, _)| Rc::ptr_eq(&seat_id.inner, &seat.inner))
                .map(|index| next_presentations.remove(index).1);
            let previous = seat.replace_presentation(next);
            if let Some(scope) = previous {
                retired.push(RetiredResource::Scope(scope));
            }
        }
        for client in self.clients.values() {
            if client.is_closed()
                || removals
                    .iter()
                    .any(|removed| Rc::ptr_eq(&removed.inner, &client.inner))
            {
                continue;
            }
            retired.push(RetiredResource::Scope(client.replace_world_resources()?));
        }
        for client in removals {
            self.clients.remove(&client.id().slot());
            retired.push(RetiredResource::Client(client));
        }
        for (slot, client) in additions {
            self.clients.insert(slot, client.clone());
            self.prepared_clients.borrow_mut().remove(&client_key(&client));
        }
        self.current_world = Some(world.clone());
        self.published = None;
        Ok(ReplaceWorldOutput {
            world,
            retired: RetiredResources::new(retired),
        })
    }

    pub fn validate_local_seats(
        &self,
        presentations: &[ReplacementPresentation],
        clients: &ClientOwnershipChanges,
        seats: &SeatOwnershipChanges,
    ) -> Result<(), String> {
        self.resources.assert_open()?;
        if self.stepping {
            return Err("Cannot change local seats during simulation.step".to_string());
        }
        if self.current_world.as_ref().is_some_and(|world| world.is_closed()) {
            return Err("Local seat publication cannot use a retired world".to_string());
        }
        self.validate_ownership_change(presentations, clients, seats)
    }

    /// `EngineSession.publishLocalSeats` in `src/world/session/session.ts`:
    /// publish only changed seats; the current simulation, snapshot
    /// and retained client scopes survive.
    pub fn publish_local_seats(
        &mut self,
        presentations: Vec<ReplacementPresentation>,
        clients: ClientOwnershipChanges,
        seats: SeatOwnershipChanges,
    ) -> Result<RetiredResources, String> {
        self.validate_local_seats(&presentations, &clients, &seats)?;
        let mut retired: Vec<RetiredResource> = Vec::new();
        for seat in &seats.removed {
            self.seats.remove(&seat.id().index());
            retired.push(RetiredResource::Seat(seat.clone()));
        }
        for client in &clients.removed {
            self.clients.remove(&client.id().slot());
            retired.push(RetiredResource::Client(client.clone()));
        }
        for client in &clients.added {
            self.clients.insert(client.id().slot(), client.clone());
            self.prepared_clients.borrow_mut().remove(&client_key(client));
        }
        for seat in &seats.added {
            seat.client().bind_seat(seat)?;
            self.seats.insert(seat.id().index(), seat.clone());
            self.prepared_seats.borrow_mut().remove(&seat_key(seat));
        }
        for entry in presentations {
            let index = entry.seat.id().index();
            let mut resources = ResourceScope::new(&format!("Seat {index} presentation"));
            resources.defer(entry.cleanup)?;
            let previous = entry.seat.replace_presentation(Some(PresentationLifetime {
                presentation: entry.presentation,
                resources,
            }));
            if let Some(scope) = previous {
                retired.push(RetiredResource::Scope(scope));
            }
        }
        Ok(RetiredResources::new(retired))
    }

    /// `EngineSession.detachWorld` in `src/world/session/session.ts`.
    pub fn detach_world(&mut self) -> RetiredResources {
        let mut retired: Vec<RetiredResource> = Vec::new();
        if let Some(current) = self.current_world.take() {
            retired.push(RetiredResource::World(current));
        }
        self.published = None;
        for seat in self.seats.values() {
            if let Some(scope) = seat.replace_presentation(None) {
                retired.push(RetiredResource::Scope(scope));
            }
        }
        for client in self.clients.values() {
            if !client.is_closed() {
                if let Ok(scope) = client.replace_world_resources() {
                    retired.push(RetiredResource::Scope(scope));
                }
            }
        }
        RetiredResources::new(retired)
    }

    pub fn close_world(&mut self) -> Result<(), String> {
        self.detach_world().close()
    }

    pub fn prepare_client(
        &mut self,
        slot: u32,
        retiring: Option<&SessionClient>,
    ) -> Result<SessionClient, String> {
        self.resources.assert_open()?;
        let existing = self.clients.get(&slot);
        match (existing, retiring) {
            (Some(current), Some(retiree))
                if Rc::ptr_eq(&current.inner, &retiree.inner) && !retiree.is_closed() => {}
            (Some(_), Some(_)) => {
                return Err("Retiring client is not the current slot owner".to_string());
            }
            (Some(current), None) if !current.is_closed() => {
                return Err(format!("Client slot {slot} is occupied"));
            }
            _ => {}
        }
        let generation = self.generations.get(&slot).copied().unwrap_or(-1) + 1;
        let id = self.identity.client(slot, generation as u32);
        let client = SessionClient::new(id);
        self.generations.insert(slot, generation);
        self.prepared_clients
            .borrow_mut()
            .insert(client_key(&client), retiring.cloned());
        let prepared_clients = self.prepared_clients.clone();
        let prepared_seats = self.prepared_seats.clone();
        let key = client_key(&client);
        let owner = client.clone();
        client.inner.borrow_mut().resources.defer(move || {
            prepared_clients.borrow_mut().remove(&key);
            // Prepared seats owned by this client close with it.
            let seats: Vec<SessionSeat> = prepared_seats
                .borrow()
                .values()
                .filter_map(|seat| seat.clone())
                .filter(|seat| Rc::ptr_eq(&seat.client().inner, &owner.inner))
                .collect();
            let mut errors: Vec<String> = Vec::new();
            for seat in &seats {
                if let Err(error) = seat.close() {
                    errors.push(error);
                }
            }
            if errors.is_empty() {
                Ok(())
            } else {
                Err(format!(
                    "Prepared client seats shutdown failed: {}",
                    errors.join("; ")
                ))
            }
        })?;
        Ok(client)
    }

    pub fn create_client(&mut self, slot: u32) -> Result<SessionClient, String> {
        let client = self.prepare_client(slot, None)?;
        self.clients.insert(slot, client.clone());
        self.prepared_clients
            .borrow_mut()
            .remove(&client_key(&client));
        Ok(client)
    }

    pub fn close_client(&mut self, id: &ClientId) -> Result<(), String> {
        let Some(mut client) = self.clients.get(&id.slot()).cloned() else {
            return Ok(());
        };
        if client.id().generation() != id.generation() || !self.identity.owns_client(id) {
            return Ok(());
        }
        let mut bound: Vec<SessionSeat> = Vec::new();
        self.seats.retain(|_, seat| {
            if Rc::ptr_eq(&seat.client().inner, &client.inner) {
                bound.push(seat.clone());
                false
            } else {
                true
            }
        });
        self.clients.remove(&id.slot());
        bound.reverse();
        let mut resources: Vec<&mut dyn SessionResource> = bound
            .iter_mut()
            .map(|seat| seat as &mut dyn SessionResource)
            .collect();
        resources.push(&mut client as &mut dyn SessionResource);
        close_all(&mut resources, "Client shutdown failed")
    }

    pub fn create_seat(&mut self, index: u32, client: &SessionClient) -> Result<SessionSeat, String> {
        let owned = self
            .clients
            .get(&client.id().slot())
            .is_some_and(|current| Rc::ptr_eq(&current.inner, &client.inner));
        if !owned || client.is_closed() {
            return Err("Client is not owned by this session".to_string());
        }
        let seat = self.prepare_seat(index, client, None)?;
        client.bind_seat(&seat)?;
        self.seats.insert(index, seat.clone());
        self.prepared_seats.borrow_mut().remove(&seat_key(&seat));
        Ok(seat)
    }

    pub fn prepare_seat(
        &mut self,
        index: u32,
        client: &SessionClient,
        retiring: Option<&SessionSeat>,
    ) -> Result<SessionSeat, String> {
        self.resources.assert_open()?;
        if self.mode == SessionMode::Headless {
            return Err("Headless sessions do not have local seats".to_string());
        }
        let owned = self
            .clients
            .get(&client.id().slot())
            .is_some_and(|current| Rc::ptr_eq(&current.inner, &client.inner));
        let prepared = self.prepared_clients.borrow().contains_key(&client_key(client));
        if (!owned && !prepared) || client.is_closed() {
            return Err("Client is not owned by this session".to_string());
        }
        let previous = self.seats.get(&index);
        match (previous, retiring) {
            (Some(current), Some(retiree))
                if Rc::ptr_eq(&current.inner, &retiree.inner) && !retiree.is_closed() => {}
            (Some(_), Some(_)) => {
                return Err("Retiring seat is not the current index owner".to_string());
            }
            (Some(current), None) if !current.is_closed() => {
                return Err(format!("Seat {index} is occupied"));
            }
            _ => {}
        }
        let seat = SessionSeat::new(self.identity.seat(index), client.clone());
        let key = seat_key(&seat);
        self.prepared_seats
            .borrow_mut()
            .insert(key, retiring.cloned());
        let prepared_seats = self.prepared_seats.clone();
        seat.inner.borrow_mut().resources.defer(move || {
            prepared_seats.borrow_mut().remove(&key);
            Ok(())
        })?;
        Ok(seat)
    }

    pub fn close_seat(&mut self, id: &SeatId) -> Result<(), String> {
        let Some(seat) = self.seats.get(&id.index()).cloned() else {
            return Ok(());
        };
        if !seat.id().equals(id) {
            return Ok(());
        }
        self.seats.remove(&id.index());
        seat.close()
    }

    /// `EngineSession.step` in `src/world/session/session.ts`.
    pub fn step(&mut self, input: &InputBatch) -> Result<SimulationOutput, String> {
        let world = self.begin_step()?;
        let output = world
            .inner
            .borrow_mut()
            .simulation
            .step(input);
        let result = self.complete_step(&world, output);
        self.stepping = false;
        result
    }

    /// `EngineSession.stepAsync` in `src/world/session/session.ts`. The
    /// `Simulation` contract has no `stepAsync`, so this is `step` with
    /// one observed progress frame.
    pub fn step_async(
        &mut self,
        input: &InputBatch,
        progress: Option<&mut dyn FnMut(SimulationProgress) -> Result<(), String>>,
    ) -> Result<SimulationOutput, String> {
        let world = self.begin_step()?;
        let output = world
            .inner
            .borrow_mut()
            .simulation
            .step(input);
        let result = self.complete_step(&world, output);
        self.stepping = false;
        let result = result?;
        if let Some(progress) = progress {
            progress(SimulationProgress {
                output: result.clone(),
                elapsed_milliseconds: input.elapsed_milliseconds,
                pending_milliseconds: 0.0,
            })?;
            if self.is_closed()
                || self
                    .current_world
                    .as_ref()
                    .is_none_or(|current| !Rc::ptr_eq(&current.inner, &world.inner))
                || world.is_closed()
            {
                return Err("Simulation closed during its step".to_string());
            }
        }
        Ok(result)
    }

    /// `EngineSession.step` with the `SessionMods` frame-execution
    /// loop (`src/world/session/session.ts` step, with `runtime.ts`
    /// `modOwner?.advance(sourceFrame)` at frame-exit): the mods
    /// advance over the completed output's snapshot frame after the
    /// simulation step and before the output is published. A mods
    /// advance failure drops the output without publishing, matching
    /// the TS order where the advance runs inside the step.
    pub fn step_with_mods(
        &mut self,
        input: &InputBatch,
        mods: &mut SessionMods,
    ) -> Result<SimulationOutput, String> {
        let world = self.begin_step()?;
        let output = world
            .inner
            .borrow_mut()
            .simulation
            .step(input);
        let result = (|| -> Result<SimulationOutput, String> {
            mods.advance(&output.snapshot.frame)?;
            self.complete_step(&world, output)
        })();
        self.stepping = false;
        result
    }

    /// `EngineSession.stepAsync` with the `SessionMods`
    /// frame-execution loop: same order as [`EngineSession::step_with_mods`],
    /// with the single observed progress frame of `step_async`.
    pub fn step_async_with_mods(
        &mut self,
        input: &InputBatch,
        mods: &mut SessionMods,
        progress: Option<&mut dyn FnMut(SimulationProgress) -> Result<(), String>>,
    ) -> Result<SimulationOutput, String> {
        let world = self.begin_step()?;
        let output = world
            .inner
            .borrow_mut()
            .simulation
            .step(input);
        let result = (|| -> Result<SimulationOutput, String> {
            mods.advance(&output.snapshot.frame)?;
            self.complete_step(&world, output)
        })();
        self.stepping = false;
        let result = result?;
        if let Some(progress) = progress {
            progress(SimulationProgress {
                output: result.clone(),
                elapsed_milliseconds: input.elapsed_milliseconds,
                pending_milliseconds: 0.0,
            })?;
            if self.is_closed()
                || self
                    .current_world
                    .as_ref()
                    .is_none_or(|current| !Rc::ptr_eq(&current.inner, &world.inner))
                || world.is_closed()
            {
                return Err("Simulation closed during its step".to_string());
            }
        }
        Ok(result)
    }

    fn active_world(&self) -> Result<WorldLifetime, String> {
        let world = self
            .current_world
            .clone()
            .ok_or_else(|| "Session has no active simulation".to_string())?;
        if world.is_closed() {
            return Err("Session has no active simulation".to_string());
        }
        Ok(world)
    }

    /// Session checkpoint execution (`runtime.ts`
    /// `checkpointLoading`'s `mods = await modOwner?.checkpoint()`
    /// captured at a completed frame, `checkpointFromSource`'s
    /// embedded `mods`): the simulation image plus the mods owner's
    /// capture in `SaveImage.mods`. The session captures the mods;
    /// the concrete simulation does not own them. Requires a
    /// completed frame, like `checkpointModsForTravel`.
    pub fn checkpoint_with_mods(&self, mods: &mut SessionMods) -> Result<SaveImage, String> {
        self.resources.assert_open()?;
        if self.stepping {
            return Err("Mod checkpoint requires a completed frame".to_string());
        }
        let world = self.active_world()?;
        let mut image = world.inner.borrow().simulation.checkpoint();
        image.mods = Some(mods.checkpoint()?);
        Ok(image)
    }

    /// Session travel-checkpoint execution (`runtime.ts`
    /// `checkpointModsForTravel`): the mods owner's travel capture at
    /// a completed frame, without the simulation image.
    pub fn checkpoint_for_travel_with_mods(
        &self,
        mods: &mut SessionMods,
    ) -> Result<ModTravelCheckpoint, String> {
        self.resources.assert_open()?;
        if self.stepping {
            return Err("Mod checkpoint requires a completed frame".to_string());
        }
        mods.checkpoint_for_travel()
    }

    /// Session restore execution (`SessionMods.open` with the saved
    /// checkpoint): reopen the mods owner from `SaveImage.mods`,
    /// validating the image targets this session's attached
    /// simulation (recipe id). The `Simulation` contract has no
    /// restore; restoring world state stays with the concrete
    /// simulation that produced the image. A `None` mods checkpoint
    /// opens the mods fresh.
    pub fn restore_mods<'a>(
        &self,
        options: SessionModsOptions<'a>,
        image: &SaveImage,
    ) -> Result<SessionMods<'a>, String> {
        self.resources.assert_open()?;
        if self.stepping {
            return Err("Cannot restore mods during simulation.step".to_string());
        }
        let world = self.active_world()?;
        if world.inner.borrow().simulation.recipe().id != image.recipe.id {
            return Err("Save image belongs to another recipe".to_string());
        }
        SessionMods::open(options, image.mods.clone(), None)
    }

    /// Session travel-restore execution (`SessionMods.open` with the
    /// travel checkpoint): reopen the mods owner retaining travel
    /// state. Unlike [`EngineSession::restore_mods`] there is no
    /// recipe gate; travel crosses worlds by design.
    pub fn restore_travel_mods<'a>(
        &self,
        options: SessionModsOptions<'a>,
        travel: ModTravelCheckpoint,
    ) -> Result<SessionMods<'a>, String> {
        self.resources.assert_open()?;
        if self.stepping {
            return Err("Cannot restore mods during simulation.step".to_string());
        }
        SessionMods::open(options, None, Some(travel))
    }

    fn begin_step(&mut self) -> Result<WorldLifetime, String> {
        self.resources.assert_open()?;
        if self.stepping {
            return Err("Simulation step is already running".to_string());
        }
        let world = self
            .current_world
            .clone()
            .ok_or_else(|| "Session has no active simulation".to_string())?;
        if world.is_closed() {
            return Err("Session has no active simulation".to_string());
        }
        self.stepping = true;
        Ok(world)
    }

    fn complete_step(
        &mut self,
        world: &WorldLifetime,
        output: SimulationOutput,
    ) -> Result<SimulationOutput, String> {
        if self.is_closed()
            || self
                .current_world
                .as_ref()
                .is_none_or(|current| !Rc::ptr_eq(&current.inner, &world.inner))
            || world.is_closed()
        {
            return Err("Simulation closed during its step".to_string());
        }
        self.publish(&output)?;
        Ok(output)
    }

    /// `EngineSession.publish` in `src/world/session/session.ts`: remote
    /// clients publish decoded snapshots through this path without a
    /// local server loop.
    pub fn publish(&mut self, output: &SimulationOutput) -> Result<(), String> {
        self.resources.assert_open()?;
        if output.snapshot.session != self.session {
            return Err("Snapshot belongs to another session".to_string());
        }
        self.published = Some(output.snapshot.clone());
        for seat in self.seats.values().cloned().collect::<Vec<_>>() {
            if self.is_closed() {
                break;
            }
            if !seat.is_closed() && !seat.client().is_closed() {
                seat.receive(&output.events)?;
            }
        }
        Ok(())
    }

    /// `EngineSession.close` in `src/world/session/session.ts`. The TS
    /// deferred teardown order — world, seats, prepared seats, prepared
    /// clients, clients — runs explicitly because the deferred closures
    /// borrow `this`.
    pub fn close(&mut self) -> Result<(), String> {
        if self.is_closed() {
            return Ok(());
        }
        // Marks the session closed; the engine scope holds no defers.
        self.resources.close().map_err(|error| error.to_string())?;
        let mut errors: Vec<String> = Vec::new();
        if let Err(error) = self.close_world() {
            errors.push(error);
        }
        for seat in self.seats.values().cloned().collect::<Vec<_>>().into_iter().rev() {
            if let Err(error) = seat.close() {
                errors.push(error);
            }
        }
        for seat in self
            .prepared_seats
            .borrow()
            .values()
            .filter_map(|incumbent| incumbent.clone())
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
        {
            if let Err(error) = seat.close() {
                errors.push(error);
            }
        }
        for client in self
            .prepared_clients
            .borrow()
            .values()
            .filter_map(|incumbent| incumbent.clone())
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
        {
            if let Err(error) = client.close() {
                errors.push(error);
            }
        }
        for client in self.clients.values().cloned().collect::<Vec<_>>().into_iter().rev() {
            if let Err(error) = client.close() {
                errors.push(error);
            }
        }
        self.clients.clear();
        self.prepared_clients.borrow_mut().clear();
        self.prepared_seats.borrow_mut().clear();
        self.seats.clear();
        self.published = None;
        if errors.is_empty() {
            Ok(())
        } else {
            Err(errors.join("; "))
        }
    }
}

fn client_incumbent_ok(
    existing: Option<&SessionClient>,
    incumbent: &Option<SessionClient>,
    removals: &[SessionClient],
) -> Result<(), String> {
    if let Some(incumbent) = incumbent {
        let consistent = existing.is_some_and(|current| Rc::ptr_eq(&current.inner, &incumbent.inner))
            && removals
                .iter()
                .any(|removed| Rc::ptr_eq(&removed.inner, &incumbent.inner));
        if !consistent {
            return Err("Prepared client incumbent changed or is not retired".to_string());
        }
    }
    Ok(())
}

fn seat_incumbent_ok(
    existing: Option<&SessionSeat>,
    incumbent: &Option<SessionSeat>,
    removals: &[SessionSeat],
) -> Result<(), String> {
    if let Some(incumbent) = incumbent {
        let consistent = existing.is_some_and(|current| Rc::ptr_eq(&current.inner, &incumbent.inner))
            && removals
                .iter()
                .any(|removed| Rc::ptr_eq(&removed.inner, &incumbent.inner));
        if !consistent {
            return Err("Prepared seat incumbent changed or is not retired".to_string());
        }
    }
    Ok(())
}

/// `SessionMode` in `src/world/session/session.ts`.

#[cfg(test)]
mod tests {
    use super::*;
    use quake_contracts::identity::create_identity_owner;

    #[test]
    fn connection_names_and_kinds() {
        let owner = create_identity_owner("session-test");
        let client = owner.client(3, 1);
        let connection = SessionConnection::new(client.clone(), SessionConnectionKind::Loopback);
        assert_eq!(connection.client(), &client);
        assert_eq!(connection.kind(), SessionConnectionKind::Loopback);
        assert_eq!(SessionConnectionKind::Loopback.as_str(), "loopback");
        assert_eq!(SessionConnectionKind::Remote.as_str(), "remote");
        assert_eq!(SessionConnectionKind::Demo.as_str(), "demo");
        assert!(!connection.is_closed());
    }

    #[test]
    fn connection_close_is_idempotent() {
        let owner = create_identity_owner("session-test");
        let client = owner.client(0, 1);
        let mut connection = SessionConnection::new(client, SessionConnectionKind::Remote);
        let order = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let first = order.clone();
        connection.defer(move || {
            first.borrow_mut().push("first");
            Ok(())
        }).unwrap();
        let second = order.clone();
        connection.defer(move || {
            second.borrow_mut().push("second");
            Ok(())
        }).unwrap();
        connection.close().unwrap();
        assert!(connection.is_closed());
        // Reverse acquisition order.
        assert_eq!(order.borrow().as_slice(), ["second", "first"]);
        // Second close is a no-op.
        connection.close().unwrap();
        assert!(connection.assert_open().is_err());
    }

    #[test]
    fn session_modes() {
        assert_eq!(SessionMode::Headless, SessionMode::Headless);
        assert_ne!(SessionMode::Headless, SessionMode::Local);
    }
}
