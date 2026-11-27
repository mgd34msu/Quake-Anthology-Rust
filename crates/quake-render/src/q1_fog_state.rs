// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 map fog seat sampler (port of `src/app/bootstrap/q1-fog.ts`).
//!
//! `Q1FogSeat` wraps the interpolated [`Q1FogState`] sampler from
//! [`crate::fog`]: construction installs the worldspawn `q1WorldFog`
//! transition, `receive` installs fog events per the TS ``contents`` /
//! actor / owner gates, and `current` samples the state between
//! transitions with byte-rounded colors. `sky_factor` defaults to
//! `0.5` per `Q1MapFog`.

use crate::fog::{q1_world_fog, Q1FogState, Q1FogTransition};
use quake_contracts::identity::ActorId;
use quake_contracts::presentation::{same_presentation_owner, PresentationOwner};

/// Sampled fog (`Extract<SceneFog, { kind: "q1" }>` in
/// `contracts/render.ts`); colors are byte-rounded to `/255` per TS
/// `Q1MapFog.current`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Q1SampledFog {
    pub density: f64,
    pub color: [f64; 3],
    pub sky_factor: f64,
}

/// One inbound seat event: owner retirement, or a fog transition
/// (`q1-fog` / `presentation-owner` envelopes in
/// `src/app/bootstrap/q1-fog.ts`).
#[derive(Clone, Debug, PartialEq)]
pub enum Q1FogSeatEvent {
    OwnerRetired {
        owner: PresentationOwner,
    },
    Transition {
        owner: Option<PresentationOwner>,
        content: String,
        player: Option<ActorId>,
        transition: Q1FogTransition,
        sky_factor: f64,
    },
}

/// TS `byte`: `Math.round(min(1, max(0, v)) * 255) / 255`.
fn fog_byte(value: f64) -> f64 {
    (value.clamp(0.0, 1.0) * 255.0).round() / 255.0
}

/// `Q1MapFog` in `src/app/bootstrap/q1-fog.ts`
/// (vkQuake `gl_fog.c` `Fog_Update` / `Fog_GetColor`).
#[derive(Clone, Debug)]
pub struct Q1FogSeat {
    state: Q1FogState,
    sky_factor: f64,
    owner: Option<PresentationOwner>,
    initial: Q1FogTransition,
    initial_enabled: bool,
    enabled: bool,
    contents: Vec<String>,
    actor: ActorId,
}

impl Q1FogSeat {
    /// `new Q1MapFog(entities, contents, actor, enabled)`: parses the
    /// worldspawn initial transition; construction resets fades on
    /// world travel.
    pub fn new(
        entities: &str,
        contents: Vec<String>,
        actor: ActorId,
        enabled: bool,
    ) -> Result<Q1FogSeat, String> {
        let initial = q1_world_fog(entities)?;
        let mut state = Q1FogState::new();
        state.install(&initial);
        Ok(Q1FogSeat {
            state,
            sky_factor: 0.5,
            owner: None,
            initial,
            initial_enabled: enabled,
            enabled,
            contents,
            actor,
        })
    }

    /// `Q1MapFog.receive`.
    pub fn receive(&mut self, events: &[Q1FogSeatEvent]) {
        for event in events {
            match event {
                Q1FogSeatEvent::OwnerRetired { owner } => {
                    if same_presentation_owner(self.owner.as_ref(), Some(owner)) {
                        self.state.install(&self.initial.clone());
                        self.enabled = self.initial_enabled;
                        self.sky_factor = 0.5;
                        self.owner = None;
                    }
                }
                Q1FogSeatEvent::Transition {
                    owner,
                    content,
                    player,
                    transition,
                    sky_factor,
                } => {
                    if owner.is_none() && !self.contents.iter().any(|known| known == content) {
                        continue;
                    }
                    if let Some(player) = player {
                        if !player.equals(&self.actor) {
                            continue;
                        }
                    }
                    self.enabled = true;
                    self.owner = owner.clone();
                    self.state.install(transition);
                    self.sky_factor = *sky_factor;
                }
            }
        }
    }

    /// `Q1MapFog.active`.
    pub fn is_active(&self) -> bool {
        self.enabled
    }

    /// `Q1MapFog.current`: sample between transitions with
    /// byte-rounded fog colors.
    pub fn current(&self, seconds: f64) -> Q1SampledFog {
        let value = self.state.sample(seconds);
        Q1SampledFog {
            density: value.density,
            color: [
                fog_byte(value.color.x),
                fog_byte(value.color.y),
                fog_byte(value.color.z),
            ],
            sky_factor: self.sky_factor,
        }
    }
}
