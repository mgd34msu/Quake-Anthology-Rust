// NEEDS-LIB-REGISTRATION: pub mod remote_seats; in crates/quake-app/src/lib.rs
// SPDX-License-Identifier: GPL-2.0-or-later
//! Remote seat channel validation.
//!
//! Ports the validation of `prepareRemoteSeatChannels` from
//! `src/app/bootstrap/remote-seats.ts`: one to four distinct live
//! seats and clients. The channel class itself stays behind the
//! unified client network; the seat-count / active kernels are in
//! `scores.rs`.

/// One seat presented to [`remote_channels_valid`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RemoteSeatEntry {
    pub seat: i64,
    pub client: i64,
    pub closed: bool,
    pub client_closed: bool,
}

/// `prepareRemoteSeatChannels` seat validation: 1..=4 distinct
/// live seats and clients. Error strings match the TS throws.
pub fn remote_channels_valid(count: i64, seats: &[RemoteSeatEntry]) -> Result<(), String> {
    if !(1..=4).contains(&count) {
        return Err("Remote play requires one to four local seats".to_string());
    }
    let mut seen_seats: Vec<i64> = Vec::new();
    let mut seen_clients: Vec<i64> = Vec::new();
    for entry in seats {
        if entry.closed
            || entry.client_closed
            || seen_seats.contains(&entry.seat)
            || seen_clients.contains(&entry.client)
        {
            return Err("Remote channels require distinct live seats and clients".to_string());
        }
        seen_seats.push(entry.seat);
        seen_clients.push(entry.client);
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Live remote seat channel (`RemoteSeatServices` / `RemoteSeatChannel` /
// `prepareRemoteSeatChannels` in `src/app/bootstrap/remote-seats.ts`).
//
// One native channel per admitted local player; no authority or
// platform input owner. The network and presentation unions stay
// host-owned behind the `RemoteSeatNetwork` /
// `RemoteSeatPresentation` traits (which carry the `phase`,
// `poll`/`submit`+`submit_timed`/`close`, `client` and `player`
// seams the TS channel uses); this module owns the channel
// lifecycle: source frame clocking, connection publication,
// command admission, snapshot fan-out and cleanup aggregation.
// ---------------------------------------------------------------------------

use quake_contracts::identity::{ActorId, ClientId};
use quake_contracts::session::{
    ActorCommand, CommandSource, EventAudience, SimulationEvent, SimulationOutput,
};
use quake_core::cvars::CvarRegistry;
use quake_world::session::{
    event_targets_seat, SessionConnection, SessionConnectionKind, SessionSeat,
};

use crate::frame_clock::PresentationTime;
use crate::frame_time::{read_frame_time_controls, source_frame_milliseconds, FrameCvars};

impl FrameCvars for CvarRegistry {
    fn find(&self, name: &str) -> Option<f64> {
        self.find(name).map(|read| read.numeric_value as f64)
    }

    fn dialect(&self) -> &str {
        quake_core::command_buffer::dialect_name(self.dialect)
    }

    fn variable_value(&self, name: &str) -> f64 {
        self.variable_value(name) as f64
    }
}

/// Native network behind one remote seat channel
/// (`RemoteSeatNetwork` in `remote-seat-source.ts`).
///
/// `submit_timed` is the `UnifiedClientNetwork::submitTimed` leg;
/// `is_unified` selects it. `phase` uses the TS
/// `ApplicationNetworkPhase` spellings (`challenging`,
/// `connecting`, `loading`, `active`, `closed`, `rejected`).
pub trait RemoteSeatNetwork {
    fn phase(&self) -> &str;
    fn poll(&mut self, now_milliseconds: f64) -> Result<(), String>;
    fn submit(&mut self, commands: &[ActorCommand], now_milliseconds: f64) -> Result<(), String>;
    fn submit_timed(
        &mut self,
        commands: &[ActorCommand],
        now_milliseconds: f64,
        elapsed_milliseconds: f64,
    ) -> Result<(), String> {
        let _ = elapsed_milliseconds;
        self.submit(commands, now_milliseconds)
    }
    fn is_unified(&self) -> bool {
        false
    }
    fn close(&mut self) -> Result<(), String>;
}

/// Presentation behind one remote seat channel
/// (`RemoteSeatPresentation` in `remote-seat-source.ts`).
pub trait RemoteSeatPresentation {
    fn client_id(&self) -> ClientId;
    fn player_actor(&self) -> Option<ActorId>;
}

/// Per-seat services (`RemoteSeatServices` in `remote-seats.ts`).
pub struct RemoteSeatServices {
    pub network: Box<dyn RemoteSeatNetwork>,
    pub remote: Box<dyn RemoteSeatPresentation>,
    pub cvars: CvarRegistry,
}

impl RemoteSeatServices {
    pub fn new(
        network: Box<dyn RemoteSeatNetwork>,
        remote: Box<dyn RemoteSeatPresentation>,
        cvars: CvarRegistry,
    ) -> Self {
        Self {
            network,
            remote,
            cvars,
        }
    }
}

/// Check the presentation/session client binding
/// (`RemoteSeatChannel` constructor guard).
pub fn validate_remote_channel_client(
    seat: &SessionSeat,
    services: &RemoteSeatServices,
) -> Result<(), String> {
    if services.remote.client_id() != seat.client().id() {
        return Err("Remote channel belongs to another session client".to_string());
    }
    Ok(())
}

/// Live seat validation for `prepareRemoteSeatChannels`: 1..=4
/// distinct live seats and clients. Error strings match the TS
/// throws.
pub fn validate_remote_seat_channels(seats: &[SessionSeat]) -> Result<(), String> {
    if seats.is_empty() || seats.len() > 4 {
        return Err("Remote play requires one to four local seats".to_string());
    }
    for (index, seat) in seats.iter().enumerate() {
        let seat_id = seat.id();
        let client_id = seat.client().id();
        let duplicate = seats[..index]
            .iter()
            .any(|previous| previous.id().equals(&seat_id) || previous.client().id() == client_id);
        if seat.is_closed() || seat.client().is_closed() || duplicate {
            return Err("Remote channels require distinct live seats and clients".to_string());
        }
    }
    Ok(())
}

/// One native channel per admitted local player
/// (`RemoteSeatChannel` in `remote-seats.ts`).
pub struct RemoteSeatChannel {
    seat: SessionSeat,
    clock: PresentationTime,
    services: RemoteSeatServices,
    closed: bool,
    connection: Option<SessionConnectionKind>,
    source_elapsed: f64,
    source_frame_elapsed: f64,
    frame_number: u64,
    source_cvars: Option<CvarRegistry>,
}

impl RemoteSeatChannel {
    pub fn new(
        seat: SessionSeat,
        clock: PresentationTime,
        services: RemoteSeatServices,
    ) -> Result<Self, String> {
        validate_remote_channel_client(&seat, &services)?;
        Ok(Self {
            seat,
            clock,
            services,
            closed: false,
            connection: None,
            source_elapsed: 0.0,
            source_frame_elapsed: 0.0,
            frame_number: 0,
            source_cvars: None,
        })
    }

    /// `adoptCvars` in `remote-seats.ts`.
    pub fn adopt_cvars(&mut self, cvars: CvarRegistry) -> Result<(), String> {
        if cvars.context.session.token() != self.seat.id().token() {
            return Err("Remote clock registry belongs to another session".to_string());
        }
        self.source_cvars = Some(cvars);
        Ok(())
    }

    pub fn elapsed_milliseconds(&self) -> f64 {
        self.source_elapsed
    }

    pub fn frame_milliseconds(&self) -> f64 {
        self.source_frame_elapsed
    }

    pub fn frames(&self) -> u64 {
        self.frame_number
    }

    pub fn is_closed(&self) -> bool {
        self.closed
    }

    pub fn seat(&self) -> &SessionSeat {
        &self.seat
    }

    pub fn services(&self) -> &RemoteSeatServices {
        &self.services
    }

    pub fn clock(&self) -> &PresentationTime {
        &self.clock
    }

    /// `active` in `remote-seats.ts`.
    pub fn active(&self) -> bool {
        !self.closed && !self.seat.is_closed() && self.services.network.phase() == "active"
    }

    /// `publishConnection` in `remote-seats.ts`: replaces the
    /// client connection with a fresh `"remote"` one and returns
    /// the retired connection for the caller to close.
    pub fn publish_connection(&mut self) -> Result<Option<SessionConnection>, String> {
        if self.closed || self.seat.is_closed() || self.seat.client().is_closed() {
            return Err("Remote seat has retired".to_string());
        }
        if self.connection.is_some() {
            return Err("Remote seat connection is already published".to_string());
        }
        let (kind, retired) = self
            .seat
            .client()
            .replace_connection(SessionConnectionKind::Remote)?;
        self.connection = Some(kind);
        Ok(retired)
    }

    /// `beginFrame` in `remote-seats.ts`.
    pub fn begin_frame(&mut self, wall_now: f64, wall_elapsed: f64) -> Result<(), String> {
        if self.closed {
            return Err("Remote channel is closed".to_string());
        }
        let (dialect, controls) = {
            let cvars = self.source_cvars.as_ref().unwrap_or(&self.services.cvars);
            (cvars.dialect(), read_frame_time_controls(cvars))
        };
        let frame = source_frame_milliseconds(dialect, wall_elapsed, &controls, false, false)?;
        self.source_frame_elapsed = frame;
        self.source_elapsed += frame;
        self.clock.advance(wall_now, wall_elapsed, frame);
        self.frame_number += 1;
        Ok(())
    }

    /// `poll` in `remote-seats.ts`.
    pub fn poll(&mut self, wall_now: f64) -> Result<(), String> {
        if self.closed {
            return Ok(());
        }
        self.services.network.poll(wall_now)
    }

    /// `submit` in `remote-seats.ts`.
    pub fn submit(&mut self, command: &ActorCommand, wall_now: f64) -> Result<(), String> {
        let seat_id = self.seat.id();
        let client_id = self.seat.client().id();
        match &command.source {
            CommandSource::LocalSeat { seat, client }
                if seat.equals(&seat_id) && *client == client_id => {}
            _ => return Err("Remote command belongs to another seat".to_string()),
        }
        let player = self.services.remote.player_actor();
        match player {
            Some(actor) if actor.equals(&command.actor) => {}
            _ => {
                return Err("Remote command belongs to another admitted actor".to_string());
            }
        }
        if !self.active() {
            return Err("Remote command has no active connection".to_string());
        }
        if self.services.network.is_unified() {
            self.services.network.submit_timed(
                std::slice::from_ref(command),
                wall_now,
                self.source_frame_elapsed,
            )
        } else {
            self.services
                .network
                .submit(std::slice::from_ref(command), wall_now)
        }
    }

    /// `receive` in `remote-seats.ts`: filters the batch to the
    /// seat, rewrites the audience to the seat and delivers to the
    /// seat presentation.
    pub fn receive(&mut self, output: &SimulationOutput) -> Result<SimulationOutput, String> {
        if output.snapshot.session.token() != self.seat.id().token() {
            return Err("Remote snapshot belongs to another session".to_string());
        }
        let seat_id = self.seat.id();
        let client_id = self.seat.client().id();
        let events: Vec<SimulationEvent> = output
            .events
            .iter()
            .filter(|event| event_targets_seat(event, &seat_id, &client_id))
            .map(|event| SimulationEvent {
                sequence: event.sequence,
                time: event.time,
                audience: EventAudience::Seat {
                    seat: seat_id.clone(),
                },
                payload: event.payload.clone(),
            })
            .collect();
        self.seat.receive(&events)?;
        Ok(SimulationOutput {
            snapshot: output.snapshot.clone(),
            events,
        })
    }

    /// `close` in `remote-seats.ts`: closes the network, then
    /// disconnects the client when the published connection is
    /// still live, collecting failures.
    pub fn close(&mut self) -> Result<(), String> {
        if self.closed {
            return Ok(());
        }
        self.closed = true;
        let mut errors: Vec<String> = Vec::new();
        if let Err(error) = self.services.network.close() {
            errors.push(error);
        }
        if let Some(kind) = self.connection {
            let client = self.seat.client();
            if client.connection_kind() == Some(kind) {
                if let Err(error) = client.disconnect() {
                    errors.push(error);
                }
            }
        }
        self.connection = None;
        if errors.is_empty() {
            Ok(())
        } else {
            Err(format!(
                "Remote seat channel cleanup failed: {}",
                errors.join("; ")
            ))
        }
    }
}

/// `prepareRemoteSeatChannels` in `remote-seats.ts`.
///
/// Candidate network resources retire without closing retained
/// frontend seats: per-seat construction failures close their
/// services, and any outer failure closes already-built channels
/// in reverse.
pub fn prepare_remote_seat_channels<F>(
    seats: &[SessionSeat],
    create: F,
) -> Result<Vec<RemoteSeatChannel>, String>
where
    F: FnMut(&SessionSeat, &mut PresentationTime) -> Result<RemoteSeatServices, String>,
{
    validate_remote_seat_channels(seats)?;
    let mut create = create;
    let mut channels: Vec<RemoteSeatChannel> = Vec::new();

    fn fail(channels: &mut [RemoteSeatChannel], error: String) -> String {
        let mut errors: Vec<String> = vec![error];
        for channel in channels.iter_mut().rev() {
            if let Err(cleanup) = channel.close() {
                errors.push(cleanup);
            }
        }
        if errors.len() > 1 {
            format!("Remote channel preparation failed: {}", errors.join("; "))
        } else {
            errors.into_iter().next().expect("one error queued")
        }
    }

    for seat in seats {
        let mut clock = PresentationTime::new();
        let services = match create(seat, &mut clock) {
            Ok(services) => services,
            Err(error) => return Err(fail(&mut channels, error)),
        };
        if let Err(error) = validate_remote_channel_client(seat, &services) {
            let mut services = services;
            let error = match services.network.close() {
                Ok(()) => error,
                Err(cleanup) => {
                    format!("Remote seat construction cleanup failed: {error}; {cleanup}")
                }
            };
            return Err(fail(&mut channels, error));
        }
        match RemoteSeatChannel::new(seat.clone(), clock, services) {
            Ok(channel) => channels.push(channel),
            Err(error) => return Err(fail(&mut channels, error)),
        }
    }
    Ok(channels)
}
