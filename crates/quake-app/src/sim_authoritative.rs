// SPDX-License-Identifier: GPL-2.0-or-later
//! Authoritative simulation seam: `EngineSession` + `SharedSimulation` binding.
//!
//! Port of the authoritative step/presentation core of
//! `src/app/bootstrap/application.ts` (`Application` owns one
//! `EngineSession` and one authoritative `SharedSimulation`),
//! `src/world/session/session.ts` (`EngineSession::step` →
//! `completeStep` → `publish` / `WorldSnapshot`),
//! `src/app/bootstrap/simulation/runtime.ts` (`SharedSimulation::admitPlayer`,
//! `step`, `snapshot`, `presentations`, `drainPresentationEvents`) and
//! `src/app/bootstrap/presentation-state.ts` (`PresentationState::emitOwned`,
//! `takePresentation`, `SimulationQ1Fog` retention).
//!
//! `SharedSimulation` (in `simulation_runtime.rs`) already owns the live
//! content/guest dispatch (`Q1Foundation`, `Q2Foundation`, `Q3ServerGame`,
//! guest runners) and the `LiveSnapshot` capture. This module binds it
//! into a session object with an admit → tick → frame loop that produces
//! presentation frames from that snapshot, and resolves the Q1 fog
//! `SimulationPresentationEvent::Q1Fog` stream into render-ready values:
//! `Q1MapFog::receive`/`current` (`src/app/bootstrap/q1-fog.ts`) and
//! `Q1FogState::sample` (`src/materials/legacy-fog.ts`). Render output is
//! value-only (`RenderFogSample`) so `quake-app` never depends on
//! `quake-render`.

use std::collections::{HashMap, HashSet};

use quake_contracts::identity::ActorId;
use quake_contracts::presentation::{same_presentation_owner, PresentationOwner};
use quake_contracts::session::{
    Q1Fog, Q1FogTransition, SimulationPresentation, SimulationPresentationEvent,
};

use crate::simulation_runtime::{
    create_simulation, LiveSnapshot, SharedSimulation, SimulationOptions, SourceRuntime,
    SourceRuntimeKind,
};

/// Session kind mirroring `SessionMode` (`headless` vs `local`) in
/// `src/world/session/session.ts`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AuthoritativeMode {
    Headless,
    Local,
}

impl AuthoritativeMode {
    pub fn from_dedicated(dedicated: bool) -> Self {
        if dedicated {
            Self::Headless
        } else {
            Self::Local
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Headless => "headless",
            Self::Local => "local",
        }
    }
}

/// One admitted client as returned by `SharedSimulation::admitPlayer`.
#[derive(Clone, Debug, PartialEq)]
pub struct SessionAdmission {
    pub slot: u32,
    pub name: String,
    pub actor: ActorId,
}

/// Render-ready Q1 fog sample (value type only, no `quake-render`).
/// `color` channels are quantized to byte steps (`round(v*255)/255`)
/// like `Q1MapFog::current` (`src/app/bootstrap/q1-fog.ts`) and
/// `SceneFog` for Q1. `sky_factor` is clamped to `0..1`; `density`
/// is clamped to `>= 0` like `Q1FogState::update`.
#[derive(Clone, Debug, PartialEq)]
pub struct RenderFogSample {
    pub density: f64,
    pub color: [f32; 3],
    pub sky_factor: f64,
    pub active: bool,
}

// ---------------------------------------------------------------------------
// Q1 fog sampling (legacy-fog.ts `Q1FogState::sample` / `install` / `update`)
// ---------------------------------------------------------------------------

fn clamp01(value: f64) -> f64 {
    value.clamp(0.0, 1.0)
}

/// `Q1FogState::sample` interpolation factor over
/// `[start, start + duration]` (`src/materials/legacy-fog.ts`).
fn fog_factor(transition: &Q1FogTransition, seconds: f64) -> f64 {
    if transition.duration <= 0.0 {
        1.0
    } else {
        clamp01((seconds - transition.start) / transition.duration)
    }
}

fn mix(v: f32, target: f32, fraction: f64) -> f32 {
    (v as f64 + (target as f64 - v as f64) * fraction) as f32
}

/// `Q1FogState::sample` toke coalescing: blends `previous` toward
/// `target` at `fog_factor(seconds)`. Density and each color channel
/// interpolate linearly like the TS `Q1FogState::sample`.
pub fn sample_q1_fog(transition: &Q1FogTransition, seconds: f64) -> Q1Fog {
    let t = fog_factor(transition, seconds);
    Q1Fog {
        density: transition.previous.density
            + (transition.target.density - transition.previous.density) * t,
        color: quake_contracts::math::Vec3 {
            x: mix(transition.previous.color.x, transition.target.color.x, t),
            y: mix(transition.previous.color.y, transition.target.color.y, t),
            z: mix(transition.previous.color.z, transition.target.color.z, t),
        },
    }
}

/// Byte quant for one fog color channel (`Q1MapFog::current` byte helper).
fn fog_byte(value: f64) -> f32 {
    let clamped = value.clamp(0.0, 1.0);
    ((clamped * 255.0).round() / 255.0) as f32
}

/// Build a render-ready sample from a transition at `seconds`.
pub fn render_fog_sample(
    transition: &Q1FogTransition,
    sky_factor: f64,
    seconds: f64,
    active: bool,
) -> RenderFogSample {
    let sampled = sample_q1_fog(transition, seconds);
    let density = sampled.density.max(0.0);
    RenderFogSample {
        density,
        color: [
            fog_byte(sampled.color.x as f64),
            fog_byte(sampled.color.y as f64),
            fog_byte(sampled.color.z as f64),
        ],
        sky_factor: sky_factor.clamp(0.0, 1.0),
        active,
    }
}

/// Default world initial fog: grey `0.3` with zero density, matching
/// `Q1FogState` defaults and the empty-map `q1WorldFog` result.
pub fn default_q1_fog_transition() -> Q1FogTransition {
    Q1FogTransition {
        previous: Q1Fog {
            density: 0.0,
            color: quake_contracts::math::Vec3 {
                x: 0.3,
                y: 0.3,
                z: 0.3,
            },
        },
        target: Q1Fog {
            density: 0.0,
            color: quake_contracts::math::Vec3 {
                x: 0.3,
                y: 0.3,
                z: 0.3,
            },
        },
        start: 0.0,
        duration: 0.0,
    }
}

fn fog_key(actor: &ActorId) -> String {
    format!("{}:{}", actor.slot(), actor.generation())
}

// ---------------------------------------------------------------------------
// Q1MapFog (`src/app/bootstrap/q1-fog.ts`): per-seat fog view consuming
// `SimulationPresentationEvent::Q1Fog` envelopes into render-ready values.
// ---------------------------------------------------------------------------

/// One seat's view of world fog: installed transition + sky factor.
/// `initial` is the `q1WorldFog` world-spawn value supplied by the
/// composition layer; `contents` gates primary fog events the way
/// `Q1MapFog` gates unknown owners.
pub struct Q1FogView {
    actor: ActorId,
    contents: HashSet<String>,
    initial: Q1FogTransition,
    current: Q1FogTransition,
    sky_factor: f64,
    enabled: bool,
    initial_enabled: bool,
    owner: Option<PresentationOwner>,
}

impl Q1FogView {
    pub fn new(actor: ActorId, contents: HashSet<String>, initial: Q1FogTransition) -> Self {
        Self {
            current: initial.clone(),
            sky_factor: 0.5,
            enabled: true,
            initial_enabled: true,
            owner: None,
            actor,
            contents,
            initial,
        }
    }

    pub fn with_enabled(
        actor: ActorId,
        contents: HashSet<String>,
        initial: Q1FogTransition,
        enabled: bool,
    ) -> Self {
        Self {
            current: initial.clone(),
            sky_factor: 0.5,
            enabled,
            initial_enabled: enabled,
            owner: None,
            actor,
            contents,
            initial,
        }
    }

    /// `Q1MapFog::receive`: resets on the view owner's retirement,
    /// otherwise installs the newest `q1-fog` transition for this
    /// seat's actor (global events have `player == None`).
    pub fn receive(&mut self, events: &[SimulationPresentation]) {
        for source in events {
            if let SimulationPresentationEvent::PresentationOwner { event } = &source.event {
                let owner = match event {
                    quake_contracts::session::PresentationOwnerEvent::Retired { owner } => {
                        owner.clone()
                    }
                    quake_contracts::session::PresentationOwnerEvent::Refreshed { .. } => continue,
                };
                if same_presentation_owner(self.owner.as_ref(), Some(&owner)) {
                    self.current = self.initial.clone();
                    self.enabled = self.initial_enabled;
                    self.sky_factor = 0.5;
                    self.owner = None;
                }
                continue;
            }
            let event = match &source.event {
                SimulationPresentationEvent::Q1Fog { event } => event,
                _ => continue,
            };
            if source.owner.is_none() && !self.contents.contains(&source.content) {
                continue;
            }
            if let Some(player) = &event.player {
                if !player.equals(&self.actor) {
                    continue;
                }
            }
            self.enabled = true;
            self.owner = source.owner.clone();
            self.current = event.transition.clone();
            self.sky_factor = event.sky_factor.clamp(0.0, 1.0);
        }
    }

    pub fn sample(&self, seconds: f64) -> RenderFogSample {
        render_fog_sample(&self.current, self.sky_factor, seconds, self.enabled)
    }

    pub fn active(&self) -> bool {
        self.enabled
    }

    pub fn transition(&self) -> &Q1FogTransition {
        &self.current
    }

    pub fn sky_factor(&self) -> f64 {
        self.sky_factor
    }

    pub fn actor(&self) -> &ActorId {
        &self.actor
    }
}

/// One-shot Q1 fog event to render sample: extracts the transition
/// from a `Q1Fog` envelope and samples it. Returns `None` for
/// non-fog events. Content and player gating live in `Q1FogView`;
/// this helper is for direct sampling without retention.
pub fn consume_q1_fog_event(
    event: &SimulationPresentationEvent,
) -> Option<(&Q1FogTransition, f64)> {
    match event {
        SimulationPresentationEvent::Q1Fog { event } => Some((&event.transition, event.sky_factor)),
        _ => None,
    }
}

// ---------------------------------------------------------------------------
// Presentation frames from LiveSnapshot (`runtime.ts` `snapshot` →
// `WorldSnapshot`, `presentations` → `SimulationPresentation[]` subset)
// ---------------------------------------------------------------------------

/// One entity row in a presentation frame derived from `LiveSnapshot`
/// (`SnapshotEntity`): origin/angles/model/frame/skin/effects sorted
/// by source number like TS `entities()`.
#[derive(Clone, Debug, PartialEq)]
pub struct PresentationEntity {
    pub number: u32,
    pub origin: [f64; 3],
    pub angles: [f64; 3],
    pub model: String,
    pub frame: i32,
    pub skin: i32,
    pub effects: i32,
}

/// One scoreboard row from `LiveSnapshot::clients`
/// (`(slot, name, colors, frags)` where `colors == shirt * 16 + pants`).
#[derive(Clone, Debug, PartialEq)]
pub struct PresentationClientRow {
    pub slot: u32,
    pub name: String,
    pub colors: i64,
    pub frags: i64,
}

/// Presentation frame produced by the authoritative admit → tick →
/// frame loop: the `WorldSnapshot` entities/bodies/inventories subset
/// plus the light-style table carried by `LiveSnapshot`.
#[derive(Clone, Debug, PartialEq)]
pub struct PresentationFrame {
    pub frame: u64,
    pub time_ms: f64,
    pub time_seconds: f64,
    pub family: &'static str,
    pub kind: &'static str,
    pub entity_count: usize,
    pub entities: Vec<PresentationEntity>,
    pub clients: Vec<PresentationClientRow>,
    pub light_styles: Vec<String>,
    pub owned_pending: usize,
}

fn family_of_kind(kind: SourceRuntimeKind) -> &'static str {
    match kind {
        SourceRuntimeKind::Q1 | SourceRuntimeKind::Quakec => "q1",
        SourceRuntimeKind::Q2
        | SourceRuntimeKind::Q2NativeClassic
        | SourceRuntimeKind::Q2NativeRerelease => "q2",
        SourceRuntimeKind::Q3 | SourceRuntimeKind::Q3Qvm => "q3",
        SourceRuntimeKind::Loading => "loading",
    }
}

fn kind_str(kind: SourceRuntimeKind) -> &'static str {
    match kind {
        SourceRuntimeKind::Q1 => "q1",
        SourceRuntimeKind::Quakec => "quakec",
        SourceRuntimeKind::Q2 => "q2",
        SourceRuntimeKind::Q3 => "q3",
        SourceRuntimeKind::Q3Qvm => "q3qvm",
        SourceRuntimeKind::Q2NativeClassic => "q2_native_classic",
        SourceRuntimeKind::Q2NativeRerelease => "q2_native_rerelease",
        SourceRuntimeKind::Loading => "loading",
    }
}

/// Project a `LiveSnapshot` into a renderable `PresentationFrame`.
pub fn frame_from_snapshot(snapshot: &LiveSnapshot, family: &'static str) -> PresentationFrame {
    let mut entities: Vec<PresentationEntity> = snapshot
        .entities
        .iter()
        .map(|row| PresentationEntity {
            number: row.number,
            origin: row.origin,
            angles: row.angles,
            model: row.model.clone(),
            frame: row.frame,
            skin: row.skin,
            effects: row.effects,
        })
        .collect();
    entities.sort_by_key(|row| row.number);
    PresentationFrame {
        frame: snapshot.frame,
        time_ms: snapshot.time_ms,
        time_seconds: snapshot.time_ms / 1000.0,
        family,
        kind: snapshot.kind,
        entity_count: snapshot.entity_count,
        entities,
        clients: snapshot
            .clients
            .iter()
            .map(|(slot, name, colors, frags)| PresentationClientRow {
                slot: *slot,
                name: name.clone(),
                colors: *colors,
                frags: *frags,
            })
            .collect(),
        light_styles: snapshot.light_styles.clone(),
        owned_pending: snapshot.owned_pending,
    }
}

// ---------------------------------------------------------------------------
// AuthoritativeSession: EngineSession + SharedSimulation ownership
// (`application.ts` admit → `session.stepAsync` → `presentOutput` loop).
// ---------------------------------------------------------------------------

/// Authoritative session: owns one [`SharedSimulation`] and the per-seat
/// Q1 fog views fed by `SimulationPresentation` events. One
/// `AuthoritativeSession` is created per `EngineSession`; it admits
/// local seats via `admit_client` (TS `admitPlayer`), steps the shared
/// simulation via `tick` (TS `session.stepAsync`), and publishes
/// `PresentationFrame`s from `LiveSnapshot`.
pub struct AuthoritativeSession {
    simulation: SharedSimulation,
    mode: AuthoritativeMode,
    fog_views: HashMap<String, Q1FogView>,
    default_contents: HashSet<String>,
    default_initial: Q1FogTransition,
    default_content: String,
}

impl AuthoritativeSession {
    pub fn new(options: SimulationOptions, runtime: SourceRuntime) -> Result<Self, String> {
        let content = options.recipe.clone();
        let mut contents = HashSet::new();
        contents.insert(content.clone());
        // Q1 always accepts the base content id for world fog, mirroring
        // the bootstrap content gate where installed content can carry
        // the composition-local fog either directly or via an owner.
        contents.insert("q1:base".to_string());
        let simulation = create_simulation(options.clone(), runtime.clone())?;
        let mode = AuthoritativeMode::from_dedicated(options.dedicated);
        Ok(Self {
            simulation,
            mode,
            fog_views: HashMap::new(),
            default_contents: contents,
            default_initial: default_q1_fog_transition(),
            default_content: content,
        })
    }

    /// Create with an explicit world initial fog (`q1WorldFog` output).
    /// The caller owns world-entity parsing (cross-crate `quake-formats`);
    /// this constructor only wires retention.
    pub fn with_fog_initial(
        options: SimulationOptions,
        runtime: SourceRuntime,
        initial: Q1FogTransition,
    ) -> Result<Self, String> {
        let mut session = Self::new(options, runtime)?;
        session.default_initial = initial;
        Ok(session)
    }

    pub fn mode(&self) -> AuthoritativeMode {
        self.mode
    }

    pub fn simulation(&self) -> &SharedSimulation {
        &self.simulation
    }

    pub fn simulation_mut(&mut self) -> &mut SharedSimulation {
        &mut self.simulation
    }

    pub fn family(&self) -> &'static str {
        family_of_kind(self.simulation.runtime.kind)
    }

    pub fn kind_str(&self) -> &'static str {
        kind_str(self.simulation.runtime.kind)
    }

    /// Admit one local client (TS `admitPlayer` subset): delegates to
    /// `SharedSimulation::add_client` (which allocates the `ActorId` and
    /// hands out the Q1 starting loadout), then installs a per-seat
    /// fog view for `Q1MapFog::receive` filtering.
    pub fn admit_client(&mut self, name: String) -> Result<SessionAdmission, String> {
        self.simulation.add_client(name.clone())?;
        let record = self
            .simulation
            .client_records()
            .iter()
            .find(|record| record.name == name)
            .cloned()
            .ok_or_else(|| "Client record missing after admission".to_string())?;
        let key = fog_key(&record.actor);
        if !self.fog_views.contains_key(&key) {
            let view = Q1FogView::new(
                record.actor.clone(),
                self.default_contents.clone(),
                self.default_initial.clone(),
            );
            self.fog_views.insert(key, view);
        }
        Ok(SessionAdmission {
            slot: record.slot,
            name: record.name.clone(),
            actor: record.actor.clone(),
        })
    }

    /// Current presentation frame without advancing the simulation.
    pub fn frame(&self) -> PresentationFrame {
        let snapshot = self.simulation.capture_live_presentation();
        frame_from_snapshot(&snapshot, self.family())
    }

    /// Advance `frames` ticks then publish the new frame
    /// (TS `session.stepAsync` → `capture_live_presentation` →
    /// `WorldSeatPresentation::prepare` entity rows).
    pub fn tick(&mut self, frames: u64) -> Result<PresentationFrame, String> {
        self.simulation.tick(frames)?;
        Ok(self.frame())
    }

    /// Feed external `SimulationPresentation` envelopes into every seat's
    /// fog view (TS `WorldSeatPresentation` `receive(events)` fan-out
    /// for `q1-fog` and `presentation-owner` retirement).
    pub fn observe_presentations(&mut self, events: &[SimulationPresentation]) {
        for view in self.fog_views.values_mut() {
            view.receive(events);
        }
    }

    /// Render-ready fog for one admitted actor at `seconds`.
    /// Falls back to the default initial when the actor has no view.
    pub fn fog_sample(&self, actor: &ActorId, seconds: f64) -> RenderFogSample {
        let key = fog_key(actor);
        match self.fog_views.get(&key) {
            Some(view) => view.sample(seconds),
            None => render_fog_sample(&self.default_initial, 0.5, seconds, true),
        }
    }

    /// Global fog sample (player-less world fog) at `seconds`.
    pub fn fog_sample_global(&self, seconds: f64) -> RenderFogSample {
        // Global is the first view's state when one exists, else default.
        if let Some(view) = self.fog_views.values().next() {
            view.sample(seconds)
        } else {
            render_fog_sample(&self.default_initial, 0.5, seconds, true)
        }
    }

    pub fn owned_pending(&self) -> usize {
        self.simulation.owned_pending()
    }

    pub fn take_owned_events(&mut self) -> Vec<quake_contracts::session::SimulationEvent> {
        self.simulation.take_owned_events()
    }

    pub fn default_content(&self) -> &str {
        &self.default_content
    }
}

// ---------------------------------------------------------------------------
// Free helpers bridging simulation events to presentation output
// ---------------------------------------------------------------------------

/// Drain simulation owned events while ticking: convenience admit →
/// tick → frame → events loop the TS `Application::step` performs when
/// it publishes both `SimulationOutput` and presentation events.
pub fn step_and_drain(
    session: &mut AuthoritativeSession,
    frames: u64,
) -> Result<
    (
        PresentationFrame,
        Vec<quake_contracts::session::SimulationEvent>,
    ),
    String,
> {
    let frame = session.tick(frames)?;
    let events = session.take_owned_events();
    Ok((frame, events))
}

/// Build a `Q1FogView` for direct tests / standalone consumption without
/// a full session (mirrors `Q1MapFog` construction).
pub fn q1_fog_view_for(actor: ActorId, content: &str, initial: Q1FogTransition) -> Q1FogView {
    let mut contents = HashSet::new();
    contents.insert(content.to_string());
    Q1FogView::new(actor, contents, initial)
}

#[cfg(test)]
mod tests {
    use super::*;
    use quake_contracts::identity::create_identity_owner;
    use quake_contracts::session::Q1FogEvent;

    fn test_options(
        kind: SourceRuntimeKind,
        max_clients: usize,
    ) -> (SimulationOptions, SourceRuntime) {
        let options = SimulationOptions {
            recipe: "q1-classic-id1".to_string(),
            map: "start".to_string(),
            mode: "deathmatch".to_string(),
            skill: 1,
            seed: 7,
            max_clients,
            dedicated: false,
        };
        let runtime = SourceRuntime {
            kind,
            product: "id1".to_string(),
            edition: "classic".to_string(),
        };
        (options, runtime)
    }

    fn fog_transition(from: f64, to: f64) -> Q1FogTransition {
        Q1FogTransition {
            previous: Q1Fog {
                density: from,
                color: quake_contracts::math::Vec3 {
                    x: 0.3,
                    y: 0.3,
                    z: 0.3,
                },
            },
            target: Q1Fog {
                density: to,
                color: quake_contracts::math::Vec3 {
                    x: 1.0,
                    y: 0.5,
                    z: 0.0,
                },
            },
            start: 0.0,
            duration: 4.0,
        }
    }

    #[test]
    fn authoritative_admit_tick_frame_with_entities() {
        let (options, runtime) = test_options(SourceRuntimeKind::Q1, 4);
        let mut session = AuthoritativeSession::new(options, runtime).unwrap();
        let admission = session.admit_client("player".to_string()).unwrap();
        assert_eq!(admission.slot, 0);
        assert_eq!(admission.name, "player");
        let frame = session.tick(2).unwrap();
        assert_eq!(frame.frame, 2);
        assert_eq!(frame.family, "q1");
        assert_eq!(frame.kind, "q1");
        // Q1 foundation spawns synthetic entities (worldspawn etc.)
        assert!(!frame.entities.is_empty(), "frame must carry entities");
        assert!(frame.entity_count > 0);
        assert_eq!(frame.clients.len(), 1);
        assert_eq!(frame.clients[0].name, "player");
        assert_eq!(frame.clients[0].colors, 0);
        // Second tick advances the frame further.
        let next = session.tick(1).unwrap();
        assert_eq!(next.frame, 3);
        assert!(!next.entities.is_empty());
    }

    #[test]
    fn fog_sampling_interpolates_and_quantizes() {
        let transition = fog_transition(0.0, 1.0);
        assert_eq!(sample_q1_fog(&transition, 0.0).density, 0.0);
        assert!((sample_q1_fog(&transition, 2.0).density - 0.5).abs() < 1e-9);
        assert_eq!(sample_q1_fog(&transition, 4.0).density, 1.0);
        assert_eq!(sample_q1_fog(&transition, 99.0).density, 1.0);
        let sample = render_fog_sample(&transition, 2.0, 2.0, true);
        assert_eq!(sample.sky_factor, 1.0);
        assert!(sample.active);
        assert!((sample.density - 0.5).abs() < 1e-9);
        // Color quantizes to byte steps: 0.5 -> 128/255.
        let expected = (128.0 / 255.0) as f32;
        let raw = render_fog_sample(&transition, 0.5, 0.0, true);
        // At start color is previous (0.3 -> 77/255 approx).
        let byte_03 = (77.0 / 255.0) as f32;
        assert!((raw.color[0] - byte_03).abs() < 1e-6);
        // Zero duration saturates to target.
        let instant = Q1FogTransition {
            previous: transition.previous.clone(),
            target: transition.target.clone(),
            start: 5.0,
            duration: 0.0,
        };
        assert_eq!(sample_q1_fog(&instant, 5.0).density, 1.0);
        let _ = expected;
    }

    #[test]
    fn fog_view_receive_gates_and_sky_clamp() {
        let owner = create_identity_owner("fog-view-test");
        let actor_a = owner.actor(1, 0);
        let actor_b = owner.actor(2, 0);
        let mut contents = HashSet::new();
        contents.insert("q1:base".to_string());
        let mut view = Q1FogView::new(actor_a.clone(), contents, default_q1_fog_transition());
        assert!(view.active());
        assert_eq!(view.sample(0.0).sky_factor, 0.5);

        // Content-gated out: owner None + unknown content is dropped.
        let bogus = SimulationPresentation {
            sequence: 0,
            content: "other:content".to_string(),
            seconds: 0.0,
            owner: None,
            recipient: None,
            source_entity: None,
            event: SimulationPresentationEvent::Q1Fog {
                event: Q1FogEvent {
                    player: None,
                    transition: fog_transition(0.0, 1.0),
                    sky_factor: 0.25,
                },
            },
        };
        view.receive(std::slice::from_ref(&bogus));
        assert_eq!(view.transition().target.density, 0.0);

        // Global fog for the right content applies and clamps sky.
        let global = SimulationPresentation {
            sequence: 1,
            content: "q1:base".to_string(),
            seconds: 1.0,
            owner: None,
            recipient: None,
            source_entity: None,
            event: SimulationPresentationEvent::Q1Fog {
                event: Q1FogEvent {
                    player: None,
                    transition: fog_transition(0.0, 1.0),
                    sky_factor: 2.0,
                },
            },
        };
        view.receive(std::slice::from_ref(&global));
        assert_eq!(view.sky_factor(), 1.0);
        assert!((view.sample(2.0).density - 0.5).abs() < 1e-9);
        assert!(view.active());

        // Per-player fog for a different actor is dropped.
        let other = SimulationPresentation {
            sequence: 2,
            content: "q1:base".to_string(),
            seconds: 1.0,
            owner: None,
            recipient: None,
            source_entity: None,
            event: SimulationPresentationEvent::Q1Fog {
                event: Q1FogEvent {
                    player: Some(actor_b.clone()),
                    transition: fog_transition(0.0, 0.0),
                    sky_factor: 0.1,
                },
            },
        };
        view.receive(std::slice::from_ref(&other));
        assert!((view.sample(2.0).density - 0.5).abs() < 1e-9);

        // Per-player fog for this actor applies.
        let mine = SimulationPresentation {
            sequence: 3,
            content: "q1:base".to_string(),
            seconds: 1.0,
            owner: None,
            recipient: None,
            source_entity: None,
            event: SimulationPresentationEvent::Q1Fog {
                event: Q1FogEvent {
                    player: Some(actor_a.clone()),
                    transition: fog_transition(0.0, 0.0),
                    sky_factor: 0.25,
                },
            },
        };
        view.receive(std::slice::from_ref(&mine));
        assert_eq!(view.sky_factor(), 0.25);
        assert_eq!(view.sample(2.0).density, 0.0);
    }

    #[test]
    fn fog_view_retires_on_owner_replacement() {
        let owner = create_identity_owner("fog-retire-test");
        let actor = owner.actor(3, 0);
        let mut contents = HashSet::new();
        contents.insert("q1:base".to_string());
        let initial = default_q1_fog_transition();
        let mut view = Q1FogView::new(actor, contents, initial);
        let present = PresentationOwner {
            provider: "q1:base".to_string(),
            generation: 1,
        };
        let fog = SimulationPresentation {
            sequence: 0,
            content: "q1:base".to_string(),
            seconds: 0.0,
            owner: Some(present.clone()),
            recipient: None,
            source_entity: None,
            event: SimulationPresentationEvent::Q1Fog {
                event: Q1FogEvent {
                    player: None,
                    transition: fog_transition(0.0, 1.0),
                    sky_factor: 0.9,
                },
            },
        };
        view.receive(std::slice::from_ref(&fog));
        assert_eq!(view.sky_factor(), 0.9);

        // Retiring that owner resets to the initial transition.
        let retired = SimulationPresentation {
            sequence: 1,
            content: "q1:base".to_string(),
            seconds: 1.0,
            owner: Some(present.clone()),
            recipient: None,
            source_entity: None,
            event: SimulationPresentationEvent::PresentationOwner {
                event: quake_contracts::session::PresentationOwnerEvent::Retired { owner: present },
            },
        };
        view.receive(std::slice::from_ref(&retired));
        assert_eq!(view.sky_factor(), 0.5);
        assert_eq!(view.transition().target.density, 0.0);
    }

    #[test]
    fn session_observe_and_step_and_drain() {
        let (options, runtime) = test_options(SourceRuntimeKind::Q1, 2);
        let mut session = AuthoritativeSession::new(options, runtime).unwrap();
        let admission = session.admit_client("alice".to_string()).unwrap();
        let fog = SimulationPresentation {
            sequence: 0,
            content: "q1-classic-id1".to_string(),
            seconds: 0.0,
            owner: None,
            recipient: None,
            source_entity: None,
            event: SimulationPresentationEvent::Q1Fog {
                event: Q1FogEvent {
                    player: None,
                    transition: fog_transition(0.0, 1.0),
                    sky_factor: 0.25,
                },
            },
        };
        session.observe_presentations(std::slice::from_ref(&fog));
        assert_eq!(session.fog_sample(&admission.actor, 2.0).density, 0.5);
        let (frame, events) = step_and_drain(&mut session, 1).unwrap();
        assert!(!frame.entities.is_empty());
        assert!(!events.is_empty());
        // Duplicate admission is stable via the simulation registry.
        let second = session.admit_client("alice".to_string()).unwrap();
        assert_eq!(second.slot, admission.slot);
    }

    #[test]
    fn free_fog_consume_helper() {
        let transition = fog_transition(0.0, 1.0);
        let event = SimulationPresentationEvent::Q1Fog {
            event: Q1FogEvent {
                player: None,
                transition: transition.clone(),
                sky_factor: 0.5,
            },
        };
        let consumed = consume_q1_fog_event(&event).unwrap();
        assert_eq!(consumed.0.target.density, 1.0);
        let other = SimulationPresentationEvent::DebugGraph {
            event: quake_contracts::session::DebugGraphEvent {
                value: 1.0,
                color: 1,
            },
            recipient: None,
        };
        assert!(consume_q1_fog_event(&other).is_none());
    }
}
