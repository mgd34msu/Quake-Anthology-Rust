// SPDX-License-Identifier: GPL-2.0-or-later
//! Unified movement context.
//! Port of `src/movement/q1/common.ts` (`MovementContext`): traced
//! queries over the shared scene, shape/bounds selection, speed
//! multiplier, ladder helpers, contact/effect collection, and the
//! touch host wrapper. The per-frame lifecycle hooks and body-shape
//! updates land with the drivers.

use quake_contracts::identity::OwnedActor;
use quake_contracts::math::{Bounds, Vec3};
use quake_contracts::movement::{
    MovementContinuation, MovementEnvironment, MovementServices, OrderedMovementEffect,
    MovementEffect, MovementTouchContact, MovementState,
};
use quake_contracts::scene_trace::{
    PointContentsQuery, PointContentsResult, QueryTarget, TraceHit, TracePolicy, TraceQuery,
    TraceResult, TraceShape, Q1MoveKind,
};
use quake_contracts::time::SourceTime;

/// `Q1MovementOptions` (host lifecycle hooks omitted until the drivers land).
pub struct MovementOptions<'a> {
    pub source_punch_angles: Option<Vec3>,
    pub view_height: Option<f32>,
    pub max_velocity: Option<f32>,
    pub no_step: bool,
    pub ideal_pitch_scale: Option<f32>,
    pub roll_speed: Option<f32>,
    pub roll_angle: Option<f32>,
    pub jump_authority: JumpAuthority,
    pub fix_angle_roll: FixAngleRoll,
    pub source_water_drag: bool,
    pub shape_override: Option<TraceShape>,
    pub is_bsp: Option<&'a (dyn Fn(&TraceHit) -> bool + 'a)>,
    pub link: Option<&'a dyn Fn(LinkInput) -> MovementContinuation>,
    pub before_physics: Option<&'a dyn Fn(MovementState) -> MovementContinuation>,
    pub think: Option<&'a dyn Fn(MovementState) -> MovementContinuation>,
    pub after_physics: Option<&'a dyn Fn(MovementState) -> MovementContinuation>,
}

/// Nested source link input.
pub struct LinkInput {
    pub actor: OwnedActor,
    pub state: MovementState,
    pub touch_triggers: bool,
}

/// Lifecycle phase.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LifecyclePhase {
    BeforePhysics,
    Think,
    AfterPhysics,
}

impl Default for MovementOptions<'_> {
    fn default() -> Self {
        Self {
            source_punch_angles: None,
            view_height: None,
            max_velocity: None,
            no_step: false,
            ideal_pitch_scale: None,
            roll_speed: None,
            roll_angle: None,
            jump_authority: JumpAuthority::SelectedMovement,
            fix_angle_roll: FixAngleRoll::Source,
            source_water_drag: false,
            shape_override: None,
            is_bsp: None,
            link: None,
            before_physics: None,
            think: None,
            after_physics: None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JumpAuthority {
    SelectedMovement,
    SourceGamecode,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FixAngleRoll {
    Source,
    Preserve,
}

pub use quake_contracts::movement::MovementContact;

/// `MovementContext` in `src/movement/q1/common.ts`.
pub struct MovementContext<'a> {
    services: &'a dyn MovementServices,
    actor: OwnedActor,
    environment: MovementEnvironment,
    shape: TraceShape,
    current_bounds: Option<Bounds>,
    options: MovementOptions<'a>,
    source_mode: i32,
    mode_projected: bool,
    owned_bounds: Option<Bounds>,
    pub removed: bool,
    pub substep: i32,
    pub contacts: Vec<MovementContact>,
    pub effects: Vec<OrderedMovementEffect>,
}

impl<'a> MovementContext<'a> {
    pub fn new(
        services: &'a dyn MovementServices,
        actor: OwnedActor,
        environment: MovementEnvironment,
        shape: TraceShape,
        current_bounds: Option<Bounds>,
        source_mode: i32,
        options: MovementOptions<'a>,
    ) -> Self {
        Self {
            services,
            actor,
            environment,
            shape,
            current_bounds,
            options,
            source_mode,
            mode_projected: false,
            owned_bounds: None,
            removed: false,
            substep: 0,
            contacts: Vec::new(),
            effects: Vec::new(),
        }
    }

    pub fn project_client_mode(&mut self) {
        self.mode_projected = true;
    }

    pub fn source_mode(&self) -> i32 {
        self.source_mode
    }

    /// `sourceState`: restore the source move type once the client
    /// mode has been projected by the callbacks.
    pub fn source_state(&self, state: MovementState) -> MovementState {
        if !self.mode_projected {
            return state;
        }
        match state {
            MovementState::Q1Netquake(mut netquake) => {
                netquake.move_type = self.source_mode;
                MovementState::Q1Netquake(netquake)
            }
            MovementState::Q1Quakeworld(mut quakeworld) => {
                quakeworld.spectator = self.source_mode;
                MovementState::Q1Quakeworld(quakeworld)
            }
            other => other,
        }
    }

    fn resumed(&mut self, state: MovementState) -> MovementState {
        match &state {
            MovementState::Q1Netquake(netquake) => self.source_mode = netquake.move_type,
            MovementState::Q1Quakeworld(quakeworld) => self.source_mode = quakeworld.spectator,
            _ => {}
        }
        state
    }

    pub fn gravity_multiplier(&self) -> f32 {
        self.environment.gravity_multiplier
    }

    pub fn services(&self) -> &dyn MovementServices {
        self.services
    }

    pub fn speed(&self, value: f32) -> f32 {
        match self.environment.speed_multiplier {
            None | Some(1.0) => value,
            Some(multiplier) => value * multiplier,
        }
    }

    pub fn shape(&self) -> TraceShape {
        if let Some(pose) = &self.environment.pose {
            return TraceShape::Box { bounds: pose.bounds };
        }
        let source = match &self.options.shape_override {
            Some(shape) => shape.clone(),
            None => self.shape.clone(),
        };
        match (self.owned_bounds.clone(), &source) {
            (Some(owned), TraceShape::Box { .. }) => TraceShape::Box { bounds: owned },
            (Some(owned), TraceShape::Capsule { .. }) => TraceShape::Capsule { bounds: owned },
            _ => source,
        }
    }

    pub fn bounds(&self) -> Bounds {
        crate::q1_context_decisions::shape_bounds(&self.shape())
    }

    pub fn trace(&self, start: Vec3, end: Vec3, shape: TraceShape, movement: Q1MoveKind) -> TraceResult {
        self.services.scene().trace(&TraceQuery {
            start,
            end,
            shape,
            target: QueryTarget::World,
            policy: TracePolicy::Q1 { movement, hull: None, derived: false },
            pass_actor: Some(self.actor.id().clone()),
        })
    }

    pub fn trace_selected(&self, start: Vec3, end: Vec3) -> TraceResult {
        let shape = self.shape();
        self.trace(start, end, shape, Q1MoveKind::Normal)
    }

    pub fn contents(&self, point: Vec3) -> Result<i32, String> {
        let result = self.services.scene().point_contents(&PointContentsQuery {
            point,
            target: QueryTarget::World,
            policy: TracePolicy::Q1 { movement: Q1MoveKind::Normal, hull: None, derived: false },
            pass_actor: Some(self.actor.id().clone()),
        });
        let PointContentsResult::Q1 { contents } = result else {
            return Err("Q1 movement requires collision contents translated to its selected policy".to_string());
        };
        // SV_PointContents/PM_PointContents collapse source currents to water.
        Ok(if (-14..=-9).contains(&contents) { -3 } else { contents })
    }

    pub fn position_free(&self, origin: Vec3) -> bool {
        let trace = self.trace_selected(origin, origin);
        !trace.fields().start_solid && !trace.fields().all_solid
    }

    /// Foreign ladder surfaces use Quake II's model.
    pub fn ladder_ahead(&self, origin: Vec3, forward: Vec3) -> bool {
        let flat = quake_core::math::normalize3_or_zero(Vec3 { x: forward.x, y: forward.y, z: 0.0 });
        if quake_core::math::dot3(flat, flat) == 0.0 {
            return false;
        }
        let end = quake_core::math::add3(origin, flat);
        let trace = self.trace_selected(origin, end);
        if trace.fields().fraction >= 1.0 {
            return false;
        }
        let TraceResult::Q1 { surface_flags, .. } = trace else {
            return false;
        };
        surface_flags.unwrap_or(0) & 8 != 0
    }

    /// Vertical ladder wish velocity per Q2's `PM_AddCurrents`.
    pub fn ladder_wish_z(wish_z: f32, forward_move: f32, up_move: f32, velocity_z: f32) -> f32 {
        if velocity_z.abs() > 200.0 {
            return wish_z;
        }
        if forward_move > 0.0 && wish_z > 0.0 {
            return 200.0;
        }
        if forward_move > 0.0 && wish_z < 0.0 {
            return -200.0;
        }
        if up_move > 0.0 {
            return 200.0;
        }
        if up_move < 0.0 {
            return -200.0;
        }
        wish_z
    }

    pub fn view_height(&self, default: f32) -> f32 {
        self.options.view_height.unwrap_or(default)
    }

    pub fn effect(&mut self, effect: MovementEffect, time: SourceTime) {
        self.effects.push(OrderedMovementEffect {
            substep: self.substep,
            sequence: self.effects.len() as u32,
            time,
            effect,
        });
    }

    pub fn is_bsp(&self, hit: &TraceHit) -> bool {
        matches!(hit, TraceHit::World { .. }) || self.options.is_bsp.as_ref().map_or(false, |is_bsp| is_bsp(hit))
    }

    /// Nested source link; the returned state includes teleports
    /// and velocity changes.
    pub fn link(&mut self, state: MovementState, touch_triggers: bool) -> MovementState {
        if self.removed {
            return state;
        }
        let Some(link) = self.options.link.as_ref() else {
            return state;
        };
        let continuation = link(crate::context::LinkInput { actor: self.actor.clone(), state: self.source_state(state.clone()), touch_triggers });
        match continuation {
            MovementContinuation::ActorRemoved => {
                self.removed = true;
                state
            }
            MovementContinuation::Continue { state: next } => self.resumed(next),
        }
    }

    /// Per-frame lifecycle hook (`beforePhysics`/`think`/`afterPhysics`);
    /// body-shape updates land with the drivers.
    pub fn lifecycle(&mut self, state: MovementState, phase: LifecyclePhase) -> MovementState {
        if self.removed {
            return state;
        }
        let hook = match phase {
            LifecyclePhase::BeforePhysics => self.options.before_physics.as_ref(),
            LifecyclePhase::Think => self.options.think.as_ref(),
            LifecyclePhase::AfterPhysics => self.options.after_physics.as_ref(),
        };
        let Some(hook) = hook else {
            return state;
        };
        let continuation = hook(state.clone());
        match continuation {
            MovementContinuation::ActorRemoved => {
                self.removed = true;
                state
            }
            MovementContinuation::Continue { state: next } => self.resumed(next),
        }
    }

    /// Nested source touch; the returned state includes teleports
    /// and velocity changes.
    pub fn touch(&mut self, trace: &TraceResult, time: SourceTime, state: MovementState, record: bool) -> MovementState {
        if record {
            self.contacts.push(MovementContact { target: trace.fields().hit.clone(), trace: trace.clone(), substep: self.substep });
        }
        if matches!(trace.fields().hit, TraceHit::None) || self.removed {
            return state;
        }
        let hit = trace.fields().hit.clone();
        self.effects.push(OrderedMovementEffect {
            substep: self.substep,
            sequence: self.effects.len() as u32,
            time,
            effect: MovementEffect::Touch { target: hit.clone(), substep: self.substep },
        });
        let continuation = self.services.touch(
            &MovementTouchContact {
                self_actor: self.actor.clone(),
                other: hit,
                plane: match &trace.fields().contact {
                    quake_contracts::scene_trace::TraceContact::Plane { plane } => Some(*plane),
                    _ => None,
                },
                surface: match trace {
                    TraceResult::Q2 { surface: Some(surface), .. } => Some(quake_contracts::world::TouchSurface {
                        name: surface.name.clone(),
                        native_flags: surface.flags,
                        native_value: surface.value,
                    }),
                    _ => None,
                },
                source_trace: Some(quake_contracts::movement::MovementSourceTrace { trace: trace.clone(), inverted: false }),
            },
            &self.source_state(state.clone()),
        );
        match continuation {
            MovementContinuation::ActorRemoved => {
                self.removed = true;
                state
            }
            MovementContinuation::Continue { state: next } => self.resumed(next),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use quake_contracts::movement::{
        AnimationStepInput, AnimationStepResult, MovementContinuation, WeaponStepInput, WeaponStepResult,
    };
    use quake_contracts::scene_trace::{LeafQueryResult, TraceContact, TraceFields};

    struct FakeScene {
        contents: i32,
    }

    impl quake_contracts::scene_trace::SceneQueries for FakeScene {
        fn trace(&self, _query: &TraceQuery) -> TraceResult {
            TraceResult::Q1 {
                fields: TraceFields {
                    fraction: 1.0,
                    end: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
                    start_solid: false,
                    all_solid: false,
                    contact: TraceContact::None,
                    hit: TraceHit::None,
                },
                in_open: true,
                in_water: false,
                source_plane: quake_contracts::math::Plane { normal: Vec3 { x: 0.0, y: 0.0, z: 1.0 }, distance: 0.0 },
                surface_flags: None,
                contents: None,
            }
        }

        fn point_contents(&self, _query: &PointContentsQuery) -> PointContentsResult {
            PointContentsResult::Q1 { contents: self.contents }
        }

        fn box_leaves(&self, _bounds: &Bounds, _limit: usize) -> LeafQueryResult {
            LeafQueryResult { leaves: Vec::new(), topnode: None, overflow: false }
        }

        fn areas_connected(&self, _first: i32, _second: i32) -> bool {
            true
        }

        fn cluster_visible(&self, _from: i32, _to: i32, _phs: bool) -> bool {
            true
        }
    }

    struct FakeServices {
        scene: FakeScene,
    }

    impl MovementServices for FakeServices {
        fn input_application(&self) -> Option<&quake_contracts::movement::MovementInputApplication> {
            None
        }

        fn scene(&self) -> &dyn quake_contracts::scene_trace::SceneQueries {
            &self.scene
        }

        fn numeric(&self) -> &dyn quake_contracts::numeric::NumericOperations {
            panic!("unused")
        }

        fn touch(&self, _contact: &MovementTouchContact, state: &MovementState) -> MovementContinuation {
            MovementContinuation::Continue { state: state.clone() }
        }

        fn weapon_step(&self, _input: &WeaponStepInput, _state: &MovementState) -> WeaponStepResult {
            panic!("unused")
        }

        fn animation_step(&self, _input: &AnimationStepInput) -> AnimationStepResult {
            panic!("unused")
        }
    }

    fn environment() -> MovementEnvironment {
        MovementEnvironment {
            client_outputs: None,
            speed_multiplier: Some(2.0),
            pose: None,
            health: 100,
            flight: false,
            haste: false,
            invulnerable: false,
            gravity_multiplier: 1.0,
        }
    }

    #[test]
    fn speed_and_contents() {
        let services = FakeServices { scene: FakeScene { contents: -10 } };
        let owner = quake_contracts::identity::create_identity_owner("test");
        let context = MovementContext::new(
            &services,
            owner.owned_actor(owner.actor(0, 0), "p".to_string()),
            environment(),
            TraceShape::Point,
            None,
            3,
            MovementOptions::default(),
        );
        assert_eq!(context.speed(100.0), 200.0);
        assert_eq!(context.contents(Vec3 { x: 0.0, y: 0.0, z: 0.0 }).unwrap(), -3);
        let services = FakeServices { scene: FakeScene { contents: 1 } };
        let context = MovementContext::new(
            &services,
            owner.owned_actor(owner.actor(0, 0), "p".to_string()),
            environment(),
            TraceShape::Point,
            None,
            3,
            MovementOptions::default(),
        );
        assert_eq!(context.contents(Vec3 { x: 0.0, y: 0.0, z: 0.0 }).unwrap(), 1);
        assert_eq!(MovementContext::ladder_wish_z(50.0, 1.0, 0.0, 0.0), 200.0);
        assert_eq!(MovementContext::ladder_wish_z(50.0, 0.0, 0.0, 201.0), 50.0);
    }
}
