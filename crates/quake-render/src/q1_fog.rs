// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 scene fog application (port of `src/render/scene/q1-fog.ts`) and the
//! retained world/actor fog host (port of
//! `src/app/bootstrap/simulation/q1-fog.ts`, `SimulationQ1Fog`).

use crate::fog::{q1_world_fog, Q1Fog, Q1FogState, Q1FogTransition, Vec3f64};
use crate::submissions::{BatchFog, BlendFactor, DrawBatch, RenderOperation};
use quake_contracts::identity::ActorId;
use quake_contracts::math::Vec3 as ContractVec3;
use quake_contracts::session::{
    Q1FogEvent, SavedActorId, SimulationPresentation, SimulationPresentationEvent,
};

/// Q1 scene fog (the `q1` variant of `SceneFog` in `contracts/render.ts`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Q1SceneFog {
    pub density: f64,
    pub color: [f64; 3],
}

/// `fogSceneOperations` in `render/scene/q1-fog.ts`.
pub fn fog_scene_operations(
    operations: &[RenderOperation],
    fog: Option<Q1SceneFog>,
) -> Vec<RenderOperation> {
    let Some(fog) = fog else {
        return operations.to_vec();
    };
    if fog.density <= 0.0 {
        return operations.to_vec();
    }
    operations
        .iter()
        .map(|operation| match operation {
            RenderOperation::Draw { batches } => RenderOperation::Draw {
                batches: batches.iter().map(|batch| apply_fog(batch, &fog)).collect(),
            },
            RenderOperation::ObjectOpacity { opacity, batches } => RenderOperation::ObjectOpacity {
                opacity: *opacity,
                batches: batches.iter().map(|batch| apply_fog(batch, &fog)).collect(),
            },
            other => other.clone(),
        })
        .collect()
}

// ---------------------------------------------------------------------------
// SimulationQ1Fog live host (port of `src/app/bootstrap/simulation/q1-fog.ts`).
//
// Finite world/actor transitions, not an event replay log. The interpolated
// sampler is [`Q1FogState`] (`src/materials/legacy-fog.ts`); capture/restore
// travel as plain data (the `SaveReader` transport lives in the persistence
// layer, which `quake-render` does not depend on) with the same bounds and
// content/alive/duplicate validation the TS reader performs.
// ---------------------------------------------------------------------------

/// `Context` in `src/app/bootstrap/simulation/q1-fog.ts`:
/// `Pick<SimulationPresentationEvent, "content" | "sequence" | "seconds" |
/// "sourceEntity">`. `source_entity` mirrors the `SimulationPresentation`
/// envelope (`Option<Option<f64>>`: undefined / null / number).
#[derive(Clone, Debug, PartialEq)]
pub struct Q1FogContext {
    pub content: String,
    pub sequence: i64,
    pub seconds: f64,
    pub source_entity: Option<Option<f64>>,
}

/// `FogEvent` in `src/app/bootstrap/simulation/q1-fog.ts`:
/// `Extract<Q1AddonEvent, { kind: "fog" }>` (`src/content/q1/addons/context.ts`).
#[derive(Clone, Debug, PartialEq)]
pub struct Q1FogAddonEvent {
    pub player: Option<ActorId>,
    pub density: f64,
    pub color: Vec3f64,
    pub sky_factor: f64,
    pub duration: f64,
}

/// `SimulationQ1FogOptions` in `src/app/bootstrap/simulation/q1-fog.ts`.
/// `entities` is the worldspawn blob `q1WorldFog` parses for the initial
/// transition; the TS `alive` callback is passed per call where needed.
#[derive(Clone, Debug)]
pub struct SimulationQ1FogOptions {
    pub content: String,
    pub accepted_contents: Vec<String>,
    pub entities: String,
}

/// Retained world/actor fog (`RetainedFog` in TS).
#[derive(Clone, Debug)]
struct RetainedFog {
    player: Option<ActorId>,
    state: Q1FogState,
    sky_factor: f64,
    context: Option<Q1FogContext>,
}

/// Capture payload for one retained fog (`capture` entries in TS).
#[derive(Clone, Debug, PartialEq)]
pub struct Q1FogRetainedCapture {
    pub transition: Q1FogTransition,
    pub sky_factor: f64,
    pub context: Option<Q1FogContext>,
}

/// Plain-data capture output (TS `capture`).
#[derive(Clone, Debug, PartialEq)]
pub struct Q1FogCapture {
    pub content: String,
    pub global: Q1FogRetainedCapture,
    pub actors: Vec<(SavedActorId, Q1FogRetainedCapture)>,
}

/// TS `key(actor)`: `${actor.slot}:${actor.generation}`.
fn fog_key(actor: &ActorId) -> String {
    format!("{}:{}", actor.slot(), actor.generation())
}

/// TS `savedActorId(actor)`.
fn saved_actor_id(actor: &ActorId) -> SavedActorId {
    SavedActorId {
        slot: actor.slot(),
        generation: actor.generation(),
    }
}

/// Fog color into the `quake-contracts` presentation envelope (`Vec3` f32).
fn contract_color(color: Vec3f64) -> ContractVec3 {
    ContractVec3 {
        x: color.x as f32,
        y: color.y as f32,
        z: color.z as f32,
    }
}

/// [`Q1FogTransition`] (f64) into the contracts presentation envelope.
fn contract_transition(transition: &Q1FogTransition) -> quake_contracts::session::Q1FogTransition {
    quake_contracts::session::Q1FogTransition {
        previous: quake_contracts::session::Q1Fog {
            density: transition.previous.density,
            color: contract_color(transition.previous.color),
        },
        target: quake_contracts::session::Q1Fog {
            density: transition.target.density,
            color: contract_color(transition.target.color),
        },
        start: transition.start,
        duration: transition.duration,
    }
}

/// TS `resolved(value)`: a retained fog with no source context resolves to
/// nothing; otherwise one `q1-fog` transition event.
fn resolved(value: &RetainedFog) -> Option<SimulationPresentation> {
    let context = value.context.as_ref()?;
    Some(SimulationPresentation {
        sequence: context.sequence,
        content: context.content.clone(),
        seconds: context.seconds,
        owner: None,
        recipient: None,
        source_entity: context.source_entity,
        event: SimulationPresentationEvent::Q1Fog {
            event: Q1FogEvent {
                player: value.player.clone(),
                transition: contract_transition(&value.state.capture()),
                sky_factor: value.sky_factor,
            },
        },
    })
}

/// TS `bounded` bound check (with `finite`): "fog value out of range".
fn bounded(value: f64, minimum: f64, maximum: f64) -> Result<f64, String> {
    if !value.is_finite() || value < minimum || value > maximum {
        Err("fog value out of range".to_string())
    } else {
        Ok(value)
    }
}

/// TS `readFog` bounds: density >= 0, each color channel in [0, 1].
fn validate_fog(fog: &Q1Fog) -> Result<(), String> {
    bounded(fog.density, 0.0, f64::INFINITY)?;
    bounded(fog.color.x, 0.0, 1.0)?;
    bounded(fog.color.y, 0.0, 1.0)?;
    bounded(fog.color.z, 0.0, 1.0)?;
    Ok(())
}

/// TS `readTransition` bounds: fog bounds plus finite `start`, duration >= 0.
fn validate_transition(transition: &Q1FogTransition) -> Result<(), String> {
    validate_fog(&transition.previous)?;
    validate_fog(&transition.target)?;
    if !transition.start.is_finite() {
        return Err("fog value out of range".to_string());
    }
    bounded(transition.duration, 0.0, f64::INFINITY)?;
    Ok(())
}

/// `Number.MAX_SAFE_INTEGER` for TS `integer` bounds.
const MAX_SAFE_INTEGER: f64 = 9_007_199_254_740_991.0;

/// `SimulationQ1Fog` in `src/app/bootstrap/simulation/q1-fog.ts`.
#[derive(Clone, Debug)]
pub struct SimulationQ1Fog {
    content: String,
    accepted_contents: Vec<String>,
    initial: Q1FogTransition,
    global: RetainedFog,
    actors: Vec<(String, RetainedFog)>,
}

impl SimulationQ1Fog {
    /// `new SimulationQ1Fog(options)`: installs the worldspawn `q1WorldFog`
    /// transition with sky factor `0.5` and no source context.
    pub fn new(options: SimulationQ1FogOptions) -> Result<Self, String> {
        let initial = q1_world_fog(&options.entities)?;
        let mut state = Q1FogState::new();
        state.install(&initial);
        Ok(SimulationQ1Fog {
            global: RetainedFog {
                player: None,
                state,
                sky_factor: 0.5,
                context: None,
            },
            actors: Vec::new(),
            content: options.content.clone(),
            accepted_contents: options.accepted_contents.clone(),
            initial,
        })
    }

    /// TS `reset`.
    pub fn reset(&mut self) {
        self.global.state.install(&self.initial.clone());
        self.global.sky_factor = 0.5;
        self.global.context = None;
        self.actors.clear();
    }

    /// TS `retire`.
    pub fn retire(&mut self, actor: &ActorId) {
        let key = fog_key(actor);
        self.actors.retain(|(known, value)| {
            known != &key || !value.player.as_ref().is_some_and(|p| p.equals(actor))
        });
    }

    fn accepts(&self, content: &str) -> bool {
        content == self.content || self.accepted_contents.iter().any(|known| known == content)
    }

    /// TS `update`: applies one addon fog event. A player-less (world) event
    /// re-applies to the global and every alive retained actor, retiring
    /// dead ones; a player event applies to that actor only (ignored while
    /// the actor is not alive) and seeds fresh actor state from the
    /// global capture.
    pub fn update(
        &mut self,
        context: &Q1FogContext,
        event: &Q1FogAddonEvent,
        alive: &dyn Fn(&ActorId) -> bool,
    ) -> Vec<SimulationPresentation> {
        if !self.accepts(&context.content) {
            return Vec::new();
        }
        let apply = |value: &mut RetainedFog| -> Option<SimulationPresentation> {
            value.state.update(
                &Q1Fog {
                    density: event.density,
                    color: event.color,
                },
                context.seconds,
                event.duration,
            );
            value.sky_factor = event.sky_factor.clamp(0.0, 1.0);
            // TS: `sourceEntity: context.sourceEntity ?? null`.
            value.context = Some(Q1FogContext {
                content: context.content.clone(),
                sequence: context.sequence,
                seconds: context.seconds,
                source_entity: Some(context.source_entity.unwrap_or(None)),
            });
            resolved(value)
        };
        match &event.player {
            None => {
                let mut output = apply(&mut self.global).into_iter().collect::<Vec<_>>();
                let mut index = 0;
                while index < self.actors.len() {
                    let dead = match &self.actors[index].1.player {
                        None => true,
                        Some(actor) => !alive(actor),
                    };
                    if dead {
                        self.actors.remove(index);
                    } else {
                        if let Some(resolved_event) = apply(&mut self.actors[index].1) {
                            output.push(resolved_event);
                        }
                        index += 1;
                    }
                }
                output
            }
            Some(actor) => {
                if !alive(actor) {
                    return Vec::new();
                }
                let key = fog_key(actor);
                let fresh = match self.actors.iter().position(|(known, _)| *known == key) {
                    Some(position) => !self.actors[position]
                        .1
                        .player
                        .as_ref()
                        .is_some_and(|player| player.equals(actor)),
                    None => true,
                };
                if fresh {
                    let mut state = Q1FogState::new();
                    state.install(&self.global.state.capture());
                    let retained = RetainedFog {
                        player: Some(actor.clone()),
                        state,
                        sky_factor: self.global.sky_factor,
                        context: None,
                    };
                    match self.actors.iter().position(|(known, _)| *known == key) {
                        Some(position) => self.actors[position] = (key.clone(), retained),
                        None => self.actors.push((key.clone(), retained)),
                    }
                }
                let position = self
                    .actors
                    .iter()
                    .position(|(known, _)| *known == key)
                    .expect("fog actor just retained");
                apply(&mut self.actors[position].1)
                    .into_iter()
                    .collect::<Vec<_>>()
            }
        }
    }

    /// TS `presentation`.
    pub fn presentation(&self) -> Vec<SimulationPresentation> {
        let mut output = resolved(&self.global).into_iter().collect::<Vec<_>>();
        for (_, value) in &self.actors {
            output.extend(resolved(value));
        }
        output
    }

    /// TS `capture`: retained transitions with live actors only.
    pub fn capture(&self, alive: &dyn Fn(&ActorId) -> bool) -> Q1FogCapture {
        let capture = |value: &RetainedFog| -> Q1FogRetainedCapture {
            Q1FogRetainedCapture {
                transition: value.state.capture(),
                sky_factor: value.sky_factor,
                context: value.context.clone(),
            }
        };
        Q1FogCapture {
            content: self.content.clone(),
            global: capture(&self.global),
            actors: self
                .actors
                .iter()
                .filter(|(_, value)| value.player.as_ref().is_some_and(alive))
                .map(|(_, value)| {
                    (
                        saved_actor_id(value.player.as_ref().expect("live fog actor")),
                        capture(value),
                    )
                })
                .collect(),
        }
    }

    /// TS `restore(reader, reference)`: validates content, bounds, actor
    /// liveness and uniqueness, then installs. On failure the retained
    /// state is untouched, mirroring reader failures in TS.
    pub fn restore(
        &mut self,
        capture: &Q1FogCapture,
        reference: &dyn Fn(&SavedActorId) -> ActorId,
        alive: &dyn Fn(&ActorId) -> bool,
    ) -> Result<Vec<SimulationPresentation>, String> {
        if capture.content != self.content {
            return Err("fog state belongs to another map content".to_string());
        }
        let read = |entry: &Q1FogRetainedCapture,
                    player: Option<ActorId>|
         -> Result<RetainedFog, String> {
            validate_transition(&entry.transition)?;
            if let Some(context) = &entry.context {
                if !self.accepts(&context.content) {
                    return Err("fog source content is not selected".to_string());
                }
                if context.sequence < 0 {
                    return Err("expected an integer in range".to_string());
                }
                if !context.seconds.is_finite() {
                    return Err("expected a finite number".to_string());
                }
                if let Some(Some(source_entity)) = context.source_entity {
                    if !source_entity.is_finite()
                        || source_entity.fract() != 0.0
                        || source_entity < 0.0
                        || source_entity > MAX_SAFE_INTEGER
                    {
                        return Err("expected an integer in range".to_string());
                    }
                }
            }
            // TS: `if (player !== null && context === null)`.
            if player.is_some() && entry.context.is_none() {
                return Err("actor fog requires its source context".to_string());
            }
            bounded(entry.sky_factor, 0.0, 1.0)?;
            let mut state = Q1FogState::new();
            state.install(&entry.transition);
            Ok(RetainedFog {
                player,
                state,
                sky_factor: entry.sky_factor,
                context: entry.context.clone(),
            })
        };
        let global = read(&capture.global, None)?;
        let mut actors: Vec<(String, RetainedFog)> = Vec::new();
        for (saved, entry) in &capture.actors {
            let player = reference(saved);
            if !alive(&player) {
                return Err("fog actor is not alive".to_string());
            }
            let key = fog_key(&player);
            if actors.iter().any(|(known, _)| *known == key) {
                return Err("duplicate fog actor".to_string());
            }
            let retained = read(entry, Some(player))?;
            actors.push((key, retained));
        }
        self.global.state.install(&global.state.capture());
        self.global.sky_factor = global.sky_factor;
        self.global.context = global.context;
        self.actors = actors;
        Ok(self.presentation())
    }
}

fn apply_fog(batch: &DrawBatch, fog: &Q1SceneFog) -> DrawBatch {
    if batch.fog.is_some() {
        return batch.clone();
    }
    let additive = batch.state.blend_destination == BlendFactor::One;
    let mut batch = batch.clone();
    use quake_contracts::math::Vec3;
    batch.fog = Some(BatchFog::Exp2 {
        effect: None,
        color: if additive {
            Vec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            }
        } else {
            Vec3 {
                x: fog.color[0] as f32,
                y: fog.color[1] as f32,
                z: fog.color[2] as f32,
            }
        },
        density: fog.density,
    });
    batch
}
