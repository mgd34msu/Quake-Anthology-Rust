// SPDX-License-Identifier: GPL-2.0-or-later
//! Retained simulation event output.
//! Partial port of `src/app/bootstrap/simulation/events.ts`:
//! retained authoritative output, sequence accounting, and drain behavior.
//! The presentation-owner emission path remains with its host.

use quake_contracts::identity::{ActorId, ClientId};
use quake_contracts::session::{
    EventAudience, NetworkEvent, SimulationEvent, SimulationEventPayload,
};
use quake_contracts::time::SourceTime;

pub const SIMULATION_EVENT_CAPACITY: usize = 16384;

/// Retained simulation output queue.
pub struct SimulationEvents<'a> {
    emitted: Vec<SimulationEvent>,
    sequence: i64,
    now: &'a dyn Fn() -> SourceTime,
    client_for: &'a dyn Fn(&ActorId) -> Option<ClientId>,
}

impl<'a> SimulationEvents<'a> {
    pub fn new(
        now: &'a dyn Fn() -> SourceTime,
        client_for: &'a dyn Fn(&ActorId) -> Option<ClientId>,
    ) -> Self {
        SimulationEvents {
            emitted: Vec::new(),
            sequence: 0,
            now,
            client_for,
        }
    }

    pub fn next_sequence(&self) -> i64 {
        self.sequence
    }

    pub fn pending(&self) -> usize {
        self.emitted.len()
    }

    fn is_transient(payload: &SimulationEventPayload) -> bool {
        match payload {
            SimulationEventPayload::Sound { .. } => true,
            SimulationEventPayload::Message { event, .. } => matches!(
                event,
                NetworkEvent::Sound { .. }
                | NetworkEvent::Q1Particle { .. }
                | NetworkEvent::Q2MuzzleFlash { .. }
            ),
            _ => false,
        }
    }

    pub fn append(
        &mut self,
        payload: SimulationEventPayload,
        actor: Option<ActorId>,
    ) -> Result<(), String> {
        let client = match &actor {
            Some(actor) => match (self.client_for)(actor) {
                Some(client) => Some(client),
                None => return Ok(()),
            },
            None => None,
        };
        if self.emitted.len() >= SIMULATION_EVENT_CAPACITY {
            if Self::is_transient(&payload) {
                return Ok(());
            }
            return Err(format!(
                "Simulation event capacity exhausted ({SIMULATION_EVENT_CAPACITY} undrained events); publish output before admitting more"
            ));
        }
        let event = SimulationEvent {
            sequence: self.sequence,
            time: (self.now)(),
            payload,
            audience: match client {
                Some(client) => EventAudience::Client { client },
                None => EventAudience::World,
            },
        };
        self.emitted.push(event);
        self.sequence += 1;
        Ok(())
    }

    pub fn message(
        &mut self,
        event: NetworkEvent,
        actor: Option<ActorId>,
        source_presentation_sequence: Option<i64>,
    ) -> Result<(), String> {
        self.append(
            SimulationEventPayload::Message {
                event,
                source_presentation_sequence,
            },
            actor,
        )
    }

    pub fn take(&mut self) -> Vec<SimulationEvent> {
        std::mem::take(&mut self.emitted)
    }

    pub fn drain_events(&mut self, visit: &mut dyn FnMut(&SimulationEvent)) -> usize {
        let mut count = 0;
        self.emitted.retain(|event| {
            visit(event);
            count += 1;
            false
        });
        count
    }

    pub fn assert_output_consumed(&self) -> Result<(), String> {
        if !self.emitted.is_empty() {
            return Err("Save requires consumed source output".to_string());
        }
        Ok(())
    }

    pub fn capture_sequence(&self) -> i64 {
        self.sequence
    }

    pub fn restore_sequence(&mut self, sequence: i64) {
        self.sequence = sequence;
        self.emitted.clear();
    }
}

/// Owned counterpart for the live `SharedSimulation` loop. The borrowed
/// `SimulationEvents` above needs a `now` closure that closes over the
/// simulation clock (self-referential), so the composition shell keeps
/// its own queue that stores the sequence and time inline and emits a
/// `Print` owned event every stepped frame. `SharedSimulation::tick`
/// is the host that drives `set_time` + `push_print`.
pub struct OwnedEvents {
    events: Vec<SimulationEvent>,
    seq: i64,
    time: SourceTime,
}

impl OwnedEvents {
    pub fn new(time: SourceTime) -> Self {
        Self { events: Vec::new(), seq: 0, time }
    }

    pub fn set_time(&mut self, time: SourceTime) {
        self.time = time;
    }

    pub fn pending(&self) -> usize {
        self.events.len()
    }

    pub fn sequence(&self) -> i64 {
        self.seq
    }

    pub fn push_print(&mut self, text: String) {
        let event = SimulationEvent {
            sequence: self.seq,
            time: self.time.clone(),
            payload: SimulationEventPayload::Message {
                event: NetworkEvent::Print { level: 2, text },
                source_presentation_sequence: None,
            },
            audience: EventAudience::World,
        };
        self.events.push(event);
        self.seq += 1;
    }

    pub fn take(&mut self) -> Vec<SimulationEvent> {
        std::mem::take(&mut self.events)
    }

    pub fn drain_events(&mut self, visit: &mut dyn FnMut(&SimulationEvent)) -> usize {
        let mut count = 0;
        self.events.retain(|event| {
            visit(event);
            count += 1;
            false
        });
        count
    }

    pub fn assert_output_consumed(&self) -> Result<(), String> {
        if !self.events.is_empty() {
            return Err("Save requires consumed source output".to_string());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use quake_contracts::identity::create_identity_owner;

    #[test]
    fn sequence_and_audience() {
        let owner = create_identity_owner("events");
        let actor = owner.actor(1, 0);
        let client = owner.client(1, 0);
        let now = || SourceTime::Seconds(1.0);
        let binding = |resolved: &ActorId| {
            if resolved.equals(&actor) {
                Some(client.clone())
            } else {
                None
            }
        };
        let mut events = SimulationEvents::new(&now, &binding);
        events
            .append(
                SimulationEventPayload::Message {
                    event: NetworkEvent::Print { level: 2, text: "ready".to_string() },
                    source_presentation_sequence: None,
                },
                Some(actor.clone()),
            )
            .unwrap();
        assert_eq!(events.next_sequence(), 1);
        let taken = events.take();
        assert_eq!(taken.len(), 1);
        let EventAudience::Client { client: audience_client } = &taken[0].audience else { panic!() };
        assert_eq!(audience_client, &client);
    }

    #[test]
    fn unadmitted_actor_is_silently_ignored() {
        let owner = create_identity_owner("events");
        let actor = owner.actor(4, 0);
        let now = || SourceTime::Seconds(0.0);
        let mut events = SimulationEvents::new(&now, &|_| None);
        events
            .append(SimulationEventPayload::Message { event: NetworkEvent::Print { level: 2, text: "x".to_string() }, source_presentation_sequence: None }, Some(actor))
            .unwrap();
        assert_eq!(events.pending(), 0);
    }
}
