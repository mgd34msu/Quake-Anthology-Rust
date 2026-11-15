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
/// (Quakespasm `Fog_Update` / `Fog_GetColor`).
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vmath::Vec3f64;

    fn test_owner() -> quake_contracts::identity::IdentityOwner {
        quake_contracts::identity::create_identity_owner("q1-fog-test")
    }

    fn transition(
        prev_density: f64,
        target_density: f64,
        start: f64,
        duration: f64,
    ) -> Q1FogTransition {
        Q1FogTransition {
            previous: crate::fog::Q1Fog {
                density: prev_density,
                color: Vec3f64 {
                    x: 0.3,
                    y: 0.3,
                    z: 0.3,
                },
            },
            target: crate::fog::Q1Fog {
                density: target_density,
                color: Vec3f64 {
                    x: 0.9,
                    y: 0.9,
                    z: 0.9,
                },
            },
            start,
            duration,
        }
    }

    #[test]
    fn interpolates_between_transitions_per_ts() {
        let seat = Q1FogSeat::new(
            "",
            vec!["map-start".to_string()],
            test_owner().actor(1, 1),
            true,
        )
        .expect("seat");
        let mut seat = seat;
        seat.receive(&[Q1FogSeatEvent::Transition {
            owner: None,
            content: "map-start".to_string(),
            player: None,
            transition: transition(0.0, 0.8, 0.0, 2.0),
            sky_factor: 0.5,
        }]);
        assert!(seat.is_active());
        let early = seat.current(0.0);
        assert_eq!(early.density, 0.0);
        let mid = seat.current(1.0);
        assert!((mid.density - 0.4).abs() < 1e-12, "density {}", mid.density);
        let late = seat.current(2.0);
        assert!(
            (late.density - 0.8).abs() < 1e-12,
            "density {}",
            late.density
        );
        let past = seat.current(99.0);
        assert!(
            (past.density - 0.8).abs() < 1e-12,
            "density {}",
            past.density
        );
        // Color lerps from 0.3 to 0.9; mid ~0.6 -> byte 153/255.
        let byte = (0.6f64 * 255.0).round() / 255.0;
        assert!((mid.color[0] - byte).abs() < 1e-12, "color {:?}", mid.color);
        assert_eq!(mid.sky_factor, 0.5);
    }

    #[test]
    fn owner_retirement_restores_initial() {
        let mut seat = Q1FogSeat::new(
            "",
            vec!["map-start".to_string()],
            test_owner().actor(1, 1),
            true,
        )
        .expect("seat");
        let owner = PresentationOwner {
            provider: "ext".to_string(),
            generation: 7,
        };
        seat.receive(&[Q1FogSeatEvent::Transition {
            owner: Some(owner.clone()),
            content: "map-start".to_string(),
            player: None,
            transition: transition(0.0, 0.8, 0.0, 0.0),
            sky_factor: 0.25,
        }]);
        assert!((seat.current(0.0).density - 0.8).abs() < 1e-12);
        assert_eq!(seat.current(0.0).sky_factor, 0.25);
        seat.receive(&[Q1FogSeatEvent::OwnerRetired { owner }]);
        let reset = seat.current(0.0);
        assert!(reset.density < 1e-12, "density {}", reset.density);
        assert_eq!(reset.sky_factor, 0.5);
        assert!(seat.is_active());
    }

    #[test]
    fn player_and_content_gates_filter_events() {
        let owner = test_owner();
        let seat_actor = owner.actor(1, 1);
        let foreign = quake_contracts::identity::create_identity_owner("other").actor(1, 1);
        let mut seat = Q1FogSeat::new("", vec!["map-start".to_string()], seat_actor.clone(), false)
            .expect("seat");
        assert!(!seat.is_active());
        // Foreign player: ignored, stays inactive.
        seat.receive(&[Q1FogSeatEvent::Transition {
            owner: None,
            content: "map-start".to_string(),
            player: Some(foreign),
            transition: transition(0.0, 0.8, 0.0, 0.0),
            sky_factor: 0.5,
        }]);
        assert!(!seat.is_active());
        // Foreign content with no owner: ignored.
        seat.receive(&[Q1FogSeatEvent::Transition {
            owner: None,
            content: "map-other".to_string(),
            player: None,
            transition: transition(0.0, 0.8, 0.0, 0.0),
            sky_factor: 0.5,
        }]);
        assert!(!seat.is_active());
        // Matching player installs and enables.
        seat.receive(&[Q1FogSeatEvent::Transition {
            owner: None,
            content: "map-start".to_string(),
            player: Some(seat_actor),
            transition: transition(0.0, 0.8, 0.0, 0.0),
            sky_factor: 0.5,
        }]);
        assert!(seat.is_active());
        assert!((seat.current(0.0).density - 0.8).abs() < 1e-12);
    }
}
