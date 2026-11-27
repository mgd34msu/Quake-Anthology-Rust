// SPDX-License-Identifier: GPL-2.0-or-later
//! Retained simulation event output and presentation fanout.
//! Port of `src/app/bootstrap/simulation/events.ts`: retained
//! authoritative output, sequence accounting, drain behavior, and the
//! presentation-to-simulation fanout (`sound`, `q1`, `q2`, the
//! q2-composition and q2-weapon muzzleflash branches of `emitOwned`).
//! Presentation recording itself remains with its host; [`SimulationEvents::fanout`]
//! mirrors the `SimulationEvents::emitOwned` fanout half over a recorded
//! [`SimulationPresentation`].

use quake_contracts::identity::{ActorId, ClientId};
use quake_contracts::math::{vec3, Vec3, ZERO_VEC3};
use quake_contracts::session::{
    EventAudience, LmctfEvent, NetworkEvent, Q1Event, Q1SoundChannel, Q2CompositionEvent,
    Q2CtfEvent, Q2PresentationEvent, Q2WeaponEvent, SimulationEvent, SimulationEventPayload,
    SimulationPresentation, SimulationPresentationEvent,
};
use quake_contracts::time::SourceTime;
use quake_world::body::BodyState;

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

    /// `SimulationEvents::sound`: admit a sound payload when its resource
    /// is declared, falling back to the `sound/` prefix lookup. The
    /// recipient only narrows the audience; the source actor rides in the
    /// payload. Unknown resources are dropped silently.
    pub fn sound(
        &mut self,
        content: &str,
        path: &str,
        actor: Option<ActorId>,
        origin: Vec3,
        channel: f64,
        volume: f64,
        attenuation: f64,
        recipient: Option<ActorId>,
        resource_for: &dyn Fn(&str, &str) -> Option<String>,
    ) -> Result<(), String> {
        let resource =
            resource_for(content, path).or_else(|| resource_for(content, &format!("sound/{path}")));
        let Some(resource) = resource else {
            return Ok(());
        };
        self.append(
            SimulationEventPayload::Sound {
                resource,
                actor,
                origin,
                channel,
                volume,
                attenuation,
            },
            recipient,
        )
    }

    /// `SimulationEvents::q1`: fan a Q1 presentation event out to sounds
    /// and printed messages. Only `sound`, `ambient`, and `message` admit
    /// simulation output; all other kinds are no-ops.
    pub fn q1(
        &mut self,
        content: &str,
        event: &Q1Event,
        sequence: i64,
        recipient: Option<ActorId>,
        body_for: &dyn Fn(&ActorId) -> Option<BodyState>,
        resource_for: &dyn Fn(&str, &str) -> Option<String>,
    ) -> Result<(), String> {
        match event {
            Q1Event::Sound {
                origin,
                actor,
                path,
                channel,
                attenuation,
                volume,
            } => {
                let channel = q1_channel(channel);
                let origin = match origin {
                    Some(origin) => *origin,
                    None => body_for(actor)
                        .as_ref()
                        .map(sound_center)
                        .unwrap_or(ZERO_VEC3),
                };
                self.sound(
                    content,
                    path,
                    Some(actor.clone()),
                    origin,
                    channel,
                    *volume,
                    *attenuation,
                    recipient,
                    resource_for,
                )
            }
            Q1Event::Ambient {
                origin,
                path,
                volume,
                attenuation,
            } => self.sound(
                content,
                path,
                None,
                *origin,
                0.0,
                *volume,
                *attenuation,
                recipient,
                resource_for,
            ),
            Q1Event::Message {
                player,
                text,
                center,
                ..
            } => {
                let event = if *center {
                    NetworkEvent::CenterPrint { text: text.clone() }
                } else {
                    NetworkEvent::Print {
                        level: 2,
                        text: text.clone(),
                    }
                };
                self.message(event, Some(player.clone()), Some(sequence))
            }
            _ => Ok(()),
        }
    }

    /// `SimulationEvents::q2`: fan a Q2 presentation event out to sounds
    /// and printed messages. Only `sound`, `centerprint`, and `help`
    /// admit simulation output; all other kinds are no-ops.
    pub fn q2(
        &mut self,
        content: &str,
        event: &Q2PresentationEvent,
        sequence: i64,
        resource_for: &dyn Fn(&str, &str) -> Option<String>,
    ) -> Result<(), String> {
        match event {
            Q2PresentationEvent::Sound {
                actor,
                origin,
                path,
                channel,
                volume,
                attenuation,
                ..
            } => self.sound(
                content,
                path,
                actor.clone(),
                *origin,
                *channel,
                *volume,
                *attenuation,
                None,
                resource_for,
            ),
            Q2PresentationEvent::Centerprint { actor, text, .. } => self.message(
                NetworkEvent::CenterPrint { text: text.clone() },
                Some(actor.clone()),
                Some(sequence),
            ),
            Q2PresentationEvent::Help { text, .. } => self.message(
                NetworkEvent::Print {
                    level: 2,
                    text: text.clone(),
                },
                None,
                Some(sequence),
            ),
            _ => Ok(()),
        }
    }

    /// The q2-composition branch of `SimulationEvents::emitOwned`: CTF and
    /// LMCTF scoreboards (plus the LMCTF HUD, which carries a layout)
    /// surface their layout to the viewing actor; a CTF match status is a
    /// world-scoped print.
    pub fn q2_composition(&mut self, event: &Q2CompositionEvent) -> Result<(), String> {
        match event {
            Q2CompositionEvent::Ctf { event } => match event {
                Q2CtfEvent::Scoreboard { actor, layout, .. } => self.message(
                    NetworkEvent::Q2Layout {
                        program: layout.clone(),
                    },
                    Some(actor.clone()),
                    None,
                ),
                Q2CtfEvent::MatchStatus { text } => self.message(
                    NetworkEvent::Print {
                        level: 2,
                        text: text.clone(),
                    },
                    None,
                    None,
                ),
                _ => Ok(()),
            },
            Q2CompositionEvent::Lmctf {
                event:
                    LmctfEvent::Scoreboard { actor, layout, .. } | LmctfEvent::Hud { actor, layout, .. },
            } => self.message(
                NetworkEvent::Q2Layout {
                    program: layout.clone(),
                },
                Some(actor.clone()),
                None,
            ),
            _ => Ok(()),
        }
    }

    /// The q2-weapon branch of `SimulationEvents::emitOwned`: a muzzleflash
    /// becomes a world-scoped weapon flash notice when the actor has a
    /// source slot; actors without a slot are dropped silently.
    pub fn q2_weapon_muzzleflash(
        &mut self,
        actor: &ActorId,
        flash: f64,
        source_slot: &dyn Fn(&ActorId) -> Option<i32>,
    ) -> Result<(), String> {
        let Some(entity_number) = source_slot(actor) else {
            return Ok(());
        };
        self.message(
            NetworkEvent::Q2MuzzleFlash {
                entity_number,
                flash: flash as i32,
                monster: false,
            },
            None,
            None,
        )
    }

    /// The `SimulationEvents::emitOwned` fanout half over a recorded
    /// presentation event: dispatch Q1/Q2/composition/weapon events to
    /// simulation output. Other kinds admit nothing.
    pub fn fanout(
        &mut self,
        presentation: &SimulationPresentation,
        body_for: &dyn Fn(&ActorId) -> Option<BodyState>,
        source_slot: &dyn Fn(&ActorId) -> Option<i32>,
        resource_for: &dyn Fn(&str, &str) -> Option<String>,
    ) -> Result<(), String> {
        match &presentation.event {
            SimulationPresentationEvent::Q1 { event } => self.q1(
                &presentation.content,
                event,
                presentation.sequence,
                presentation.recipient.clone(),
                body_for,
                resource_for,
            ),
            SimulationPresentationEvent::Q2 { event } => self.q2(
                &presentation.content,
                event,
                presentation.sequence,
                resource_for,
            ),
            SimulationPresentationEvent::Q2Weapon {
                event: Q2WeaponEvent::Muzzleflash { actor, flash, .. },
            } => self.q2_weapon_muzzleflash(actor, *flash, source_slot),
            SimulationPresentationEvent::Q2Composition { event } => self.q2_composition(event),
            _ => Ok(()),
        }
    }
}

/// `Math.fround`: round to the nearest binary32, as the TS original stages
/// every compound in `SV_StartSound`'s center capture.
fn fround(value: f64) -> f64 {
    (value as f32) as f64
}

/// `SV_StartSound` center capture: origin plus half the bounds sum, each
/// step rounded to binary32 before the edict can move or disappear.
fn sound_center(body: &BodyState) -> Vec3 {
    vec3(
        fround(
            body.origin.x as f64
                + fround(body.bounds.min.x as f64 + body.bounds.max.x as f64) * 0.5,
        ) as f32,
        fround(
            body.origin.y as f64
                + fround(body.bounds.min.y as f64 + body.bounds.max.y as f64) * 0.5,
        ) as f32,
        fround(
            body.origin.z as f64
                + fround(body.bounds.min.z as f64 + body.bounds.max.z as f64) * 0.5,
        ) as f32,
    )
}

/// Q1 sound channel mapping in `SimulationEvents::q1`: named channels take
/// their fixed slots, numeric channels pass through.
fn q1_channel(channel: &Q1SoundChannel) -> f64 {
    match channel {
        Q1SoundChannel::Auto => 0.0,
        Q1SoundChannel::Weapon => 1.0,
        Q1SoundChannel::Voice => 2.0,
        Q1SoundChannel::Item => 3.0,
        Q1SoundChannel::Body => 4.0,
        Q1SoundChannel::Slot(slot) => *slot as f64,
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
        Self {
            events: Vec::new(),
            seq: 0,
            time,
        }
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
            time: self.time,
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
