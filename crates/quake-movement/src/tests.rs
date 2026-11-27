// SPDX-License-Identifier: GPL-2.0-or-later
//! Focused parity tests for Q1/QW/Q2/Q3 movement fixes.

use std::cell::RefCell;
use std::rc::Rc;

use quake_contracts::identity::{create_identity_owner, ActorId, OwnedActor};
use quake_contracts::math::{Bounds, Plane, Vec3};
use quake_contracts::movement::{
    AnimationStepInput, AnimationStepResult, MovementContinuation, MovementEnvironment,
    MovementInputApplication, MovementServices, MovementState, MovementTouchContact,
    Q1MovementParameters, Q1MovementState, QwMovementState, WeaponStepInput, WeaponStepResult,
};
use quake_contracts::numeric::{Binary32Numeric, NumericOperations};
use quake_contracts::protocol::QwUserCommand;
use quake_contracts::scene::BspPlane;
use quake_contracts::scene_trace::{
    LeafQueryResult, PointContentsQuery, PointContentsResult, TraceContact, TraceFields, TraceHit,
    TraceQuery, TraceResult, TraceShape,
};
use quake_contracts::time::SourceTime;

use crate::constants::{Q1_CONTENTS_EMPTY, Q1_FLAG_ONGROUND, Q1_MOVE_WALK};
use crate::context::{MovementContext, MovementOptions};
use crate::netquake::NetQuakeStep;
use crate::player_actions::q1_check_water_jump;
use crate::providers::q3_swept_step;
use crate::q1_pusher::{
    move_q1_pusher, MoveInput as PusherMoveInput, MoveKind as PusherMoveKind, PusherEntity,
    PusherServices, PusherStatus,
};
use crate::q2_classic::ClassicMove;
use crate::q2_masks::{BUTTON_CROUCH, CONTENTS_LADDER, PMF_DUCKED, PMF_ON_GROUND};
use crate::q2_math::{Edition, MovementMath};
use crate::q2_rerelease_driver::RereleaseMove;
use crate::q2_types::{
    ClassicCommand, ClassicPmove, ClassicPmoveState, CplaneT, KexPmTypeT, KexPmoveCmd,
    KexPmoveState, KexPmoveT, PmConfigT, PmTypeT, TouchListT, TraceT,
};
use crate::q3_move::{
    clip_velocity as q3_clip, move_player, Q3MotionHooks, Q3MotionOptions, PM_NORMAL,
};
use crate::q3_slide_kernels::{
    step_event_for_delta, EV_STEP_12, EV_STEP_16, EV_STEP_4, EV_STEP_8, Q3_OVERBOUNCE,
};
use crate::q3_types::{Posture, Q3Command, Q3Motion, Q3Postures};
use crate::q3_weapon::{step_holdable_decision, HoldableOutcome, HI_MEDKIT, USE_ITEM_HELD};
use crate::quakeworld::QuakeWorldStep;
use crate::sweep_body::BodyTrace;

struct MockScene {
    trace_fn: Box<dyn Fn(&TraceQuery) -> TraceResult>,
    contents_fn: Box<dyn Fn(&PointContentsQuery) -> PointContentsResult>,
}

impl quake_contracts::scene_trace::SceneQueries for MockScene {
    fn trace(&self, query: &TraceQuery) -> TraceResult {
        (self.trace_fn)(query)
    }

    fn point_contents(&self, query: &PointContentsQuery) -> PointContentsResult {
        (self.contents_fn)(query)
    }

    fn box_leaves(&self, _bounds: &Bounds, _limit: usize) -> LeafQueryResult {
        LeafQueryResult {
            leaves: Vec::new(),
            topnode: None,
            overflow: false,
        }
    }

    fn areas_connected(&self, _first: i32, _second: i32) -> bool {
        true
    }

    fn cluster_visible(&self, _from: i32, _to: i32, _phs: bool) -> bool {
        true
    }
}

struct MockServices {
    scene: MockScene,
    numeric: Binary32Numeric,
}

impl MovementServices for MockServices {
    fn input_application(&self) -> Option<&MovementInputApplication> {
        None
    }

    fn scene(&self) -> &dyn quake_contracts::scene_trace::SceneQueries {
        &self.scene
    }

    fn numeric(&self) -> &dyn NumericOperations {
        &self.numeric
    }

    fn touch(
        &self,
        _contact: &MovementTouchContact,
        state: &MovementState,
    ) -> MovementContinuation {
        MovementContinuation::Continue {
            state: state.clone(),
        }
    }

    fn weapon_step(&self, input: &WeaponStepInput, _state: &MovementState) -> WeaponStepResult {
        WeaponStepResult {
            continuation: None,
            arsenal: input.arsenal.clone(),
            animation: input.animation.clone(),
            effects: Vec::new(),
        }
    }

    fn animation_step(&self, input: &AnimationStepInput) -> AnimationStepResult {
        AnimationStepResult {
            animation: input.animation.clone(),
            effects: Vec::new(),
        }
    }
}

fn q1_clear_trace(end: Vec3) -> TraceResult {
    TraceResult::Q1 {
        fields: TraceFields {
            fraction: 1.0,
            end,
            start_solid: false,
            all_solid: false,
            hit: TraceHit::None,
            contact: TraceContact::None,
        },
        in_open: true,
        in_water: false,
        source_plane: Plane {
            normal: Vec3::default(),
            distance: 0.0,
        },
        surface_flags: None,
        contents: Some(Q1_CONTENTS_EMPTY),
    }
}

fn q1_hit_trace(fraction: f32, end: Vec3, normal: Vec3) -> TraceResult {
    let plane = Plane {
        normal,
        distance: 0.0,
    };
    TraceResult::Q1 {
        fields: TraceFields {
            fraction,
            end,
            start_solid: false,
            all_solid: false,
            hit: TraceHit::World { model: 0 },
            contact: TraceContact::Plane { plane },
        },
        in_open: true,
        in_water: false,
        source_plane: plane,
        surface_flags: None,
        contents: Some(Q1_CONTENTS_EMPTY),
    }
}

fn test_actor() -> OwnedActor {
    let owner = create_identity_owner("test");
    let id = owner.actor(1, 0);
    owner.owned_actor(id, "test".to_string())
}

fn test_actor_id() -> ActorId {
    let owner = create_identity_owner("test");
    owner.actor(1, 0)
}

fn test_environment() -> MovementEnvironment {
    MovementEnvironment {
        client_outputs: None,
        pose: None,
        gravity_multiplier: 1.0,
        speed_multiplier: None,
        flight: false,
        haste: false,
        health: 100,
        invulnerable: false,
    }
}

fn q1_params() -> Q1MovementParameters {
    Q1MovementParameters {
        gravity: 800.0,
        entity_gravity: 1.0,
        stop_speed: 100.0,
        max_speed: 320.0,
        spectator_max_speed: 500.0,
        accelerate: 10.0,
        air_accelerate: 10.0,
        water_accelerate: 10.0,
        friction: 4.0,
        water_friction: 4.0,
    }
}

fn player_bounds_q1() -> Bounds {
    Bounds {
        min: Vec3 {
            x: -16.0,
            y: -16.0,
            z: -24.0,
        },
        max: Vec3 {
            x: 16.0,
            y: 16.0,
            z: 32.0,
        },
    }
}

fn dummy_q2_source_trace() -> TraceResult {
    TraceResult::Q2 {
        fields: TraceFields {
            fraction: 1.0,
            end: Vec3::default(),
            start_solid: false,
            all_solid: false,
            hit: TraceHit::None,
            contact: TraceContact::None,
        },
        contents: 0,
        surface: None,
        source_plane: BspPlane {
            plane: Plane {
                normal: Vec3::default(),
                distance: 0.0,
            },
            plane_type: 0,
            signbits: 0,
        },
        secondary: None,
    }
}

fn q2_trace_clear(end: [f64; 3]) -> TraceT {
    TraceT {
        all_solid: false,
        start_solid: false,
        fraction: 1.0,
        end_pos: end,
        plane: CplaneT::default(),
        surface: None,
        contents: 0,
        ent: None,
        plane2: CplaneT::default(),
        surface2: None,
        source: dummy_q2_source_trace(),
    }
}

fn q2_trace_hit(fraction: f64, end: [f64; 3], normal: [f64; 3], contents: i32) -> TraceT {
    TraceT {
        all_solid: false,
        start_solid: false,
        fraction,
        end_pos: end,
        plane: CplaneT {
            normal,
            dist: 0.0,
            kind: 0,
            signbits: 0,
        },
        surface: None,
        contents,
        ent: Some(TraceHit::World { model: 0 }),
        plane2: CplaneT::default(),
        surface2: None,
        source: dummy_q2_source_trace(),
    }
}

fn q3_clear_trace(end: Vec3) -> TraceResult {
    TraceResult::Q3 {
        fields: TraceFields {
            fraction: 1.0,
            end,
            start_solid: false,
            all_solid: false,
            hit: TraceHit::None,
            contact: TraceContact::None,
        },
        contents: 0,
        surface_flags: 0,
        source_plane: BspPlane {
            plane: Plane {
                normal: Vec3::default(),
                distance: 0.0,
            },
            plane_type: 0,
            signbits: 0,
        },
    }
}

fn q3_hit_trace(fraction: f32, end: Vec3, normal: Vec3) -> TraceResult {
    let plane = Plane {
        normal,
        distance: 0.0,
    };
    TraceResult::Q3 {
        fields: TraceFields {
            fraction,
            end,
            start_solid: false,
            all_solid: false,
            hit: TraceHit::World { model: 0 },
            contact: TraceContact::Plane { plane },
        },
        contents: 1,
        surface_flags: 0,
        source_plane: BspPlane {
            plane,
            plane_type: 0,
            signbits: 0,
        },
    }
}

fn default_q3_postures() -> Q3Postures {
    Q3Postures {
        standing_view_height: 26,
        crouched: Posture {
            bounds: Bounds {
                min: Vec3 {
                    x: -15.0,
                    y: -15.0,
                    z: -24.0,
                },
                max: Vec3 {
                    x: 15.0,
                    y: 15.0,
                    z: 16.0,
                },
            },
            view_height: 12,
        },
        dead: Posture {
            bounds: Bounds {
                min: Vec3 {
                    x: -15.0,
                    y: -15.0,
                    z: -24.0,
                },
                max: Vec3 {
                    x: 15.0,
                    y: 15.0,
                    z: -8.0,
                },
            },
            view_height: -16,
        },
        invulnerability_expanded: Bounds {
            min: Vec3 {
                x: -42.0,
                y: -42.0,
                z: -42.0,
            },
            max: Vec3 {
                x: 42.0,
                y: 42.0,
                z: 42.0,
            },
        },
    }
}

fn default_q3_motion() -> Q3Motion {
    Q3Motion {
        command_time: 0,
        pm_type: PM_NORMAL,
        bob_cycle: 0,
        pm_flags: 0,
        pm_time: 0,
        origin: Vec3 {
            x: 0.0,
            y: 0.0,
            z: 24.0,
        },
        velocity: Vec3::default(),
        gravity: 800,
        speed: 320,
        delta_angles: Vec3::default(),
        ground: TraceHit::None,
        movement_dir: 0,
        grapple_point: Vec3::default(),
        e_flags: 0,
        view_angles: Vec3::default(),
        view_height: 26,
        pmove_frame_count: 0,
        event_sequence: 0,
        actor: test_actor_id(),
        health: 100,
        flight: false,
        invulnerable: false,
        missionpack: false,
    }
}

#[test]
fn qw_air_move_reaches_320_speed_on_ground_and_accelerates_in_air() {
    let services = MockServices {
        scene: MockScene {
            trace_fn: Box::new(|q| q1_clear_trace(q.end)),
            contents_fn: Box::new(|_| PointContentsResult::Q1 {
                contents: Q1_CONTENTS_EMPTY,
            }),
        },
        numeric: Binary32Numeric,
    };
    let context = MovementContext::new(
        &services,
        test_actor(),
        test_environment(),
        TraceShape::Box {
            bounds: player_bounds_q1(),
        },
        None,
        0,
        MovementOptions::default(),
    );
    let mut step = QuakeWorldStep {
        context,
        state: QwMovementState {
            origin: Vec3::default(),
            velocity: Vec3::default(),
            angles: Vec3::default(),
            old_buttons: 0,
            water_jump_time_seconds: 0.0,
            dead: false,
            spectator: 0,
            ground: TraceHit::World { model: 0 },
        },
        command: QwUserCommand {
            milliseconds: 100.0,
            angles: Vec3::default(),
            forward_move: 400.0,
            side_move: 0.0,
            up_move: 0.0,
            buttons: 0.0,
            impulse: 0.0,
        },
        time: SourceTime::Seconds(1.0),
        frame_seconds: 0.1,
        forward: Vec3 {
            x: 1.0,
            y: 0.0,
            z: 0.0,
        },
        right: Vec3 {
            x: 0.0,
            y: 1.0,
            z: 0.0,
        },
        water_level: 0,
        water_type: Q1_CONTENTS_EMPTY,
        ladder: false,
        touched: Vec::new(),
    };
    let params = q1_params();
    step.air_move(&params);
    assert!(
        (step.state.velocity.x - 320.0).abs() < 0.01,
        "QW ground air_move must accelerate to 320 u/s, got {}",
        step.state.velocity.x
    );

    // Airborne: wish_speed capped at 30 u/s, accelerated at 10 * 320 * 0.01 = 32 -> reaches 30 u/s.
    step.state.ground = TraceHit::None;
    step.state.velocity = Vec3::default();
    step.frame_seconds = 0.01;
    step.air_move(&params);
    assert!(
        (step.state.velocity.x - 30.0).abs() < 0.01,
        "QW airborne air_move must accelerate to 30 u/s cap (not 1 u/s), got {}",
        step.state.velocity.x
    );
}

#[test]
fn nq_edge_friction_at_z500_uses_origin_z() {
    // Solid floor at z = 476 (player at z = 500 with min.z = -24 has feet at z = 476).
    let trace_starts: Rc<RefCell<Vec<Vec3>>> = Rc::new(RefCell::new(Vec::new()));
    let trace_starts_clone = Rc::clone(&trace_starts);
    let services = MockServices {
        scene: MockScene {
            trace_fn: Box::new(move |q| {
                trace_starts_clone.borrow_mut().push(q.start);
                if q.start.z >= 475.0 && q.end.z <= 476.0 {
                    q1_hit_trace(
                        0.05,
                        Vec3 {
                            x: q.start.x,
                            y: q.start.y,
                            z: 476.0,
                        },
                        Vec3 {
                            x: 0.0,
                            y: 0.0,
                            z: 1.0,
                        },
                    )
                } else {
                    q1_clear_trace(q.end)
                }
            }),
            contents_fn: Box::new(|_| PointContentsResult::Q1 {
                contents: Q1_CONTENTS_EMPTY,
            }),
        },
        numeric: Binary32Numeric,
    };
    let context = MovementContext::new(
        &services,
        test_actor(),
        test_environment(),
        TraceShape::Box {
            bounds: player_bounds_q1(),
        },
        None,
        Q1_MOVE_WALK as i32,
        MovementOptions::default(),
    );
    let mut step = NetQuakeStep {
        context,
        state: Q1MovementState {
            origin: Vec3 {
                x: 0.0,
                y: 0.0,
                z: 500.0,
            },
            velocity: Vec3 {
                x: 200.0,
                y: 0.0,
                z: 0.0,
            },
            angles: Vec3::default(),
            old_origin: Vec3::default(),
            angular_velocity: Vec3::default(),
            view_angles: Vec3::default(),
            punch_angles: Vec3::default(),
            move_type: Q1_MOVE_WALK as i32,
            flags: Q1_FLAG_ONGROUND as i32,
            ground: TraceHit::World { model: 0 },
            water_level: 0,
            water_type: Q1_CONTENTS_EMPTY,
            teleport_time_seconds: 0.0,
            water_jump_direction: Vec3::default(),
            ideal_pitch: 0.0,
            fix_angle: false,
            health: 100,
        },
        frame_seconds: 0.05,
        solid: "slidebox",
        time: SourceTime::Seconds(1.0),
        ladder: false,
        time_seconds: 1.0,
        max_velocity: None,
        no_step: false,
    };
    let params = q1_params();
    step.friction(&params, 2.0);
    let starts = trace_starts.borrow();
    assert_eq!(starts.len(), 1);
    assert!(
        (starts[0].z - 476.0).abs() < 0.01,
        "edge friction trace start.z must be origin.z + min.z = 476, got {}",
        starts[0].z
    );
    // Normal 1x friction: 200 - 200 * 4 * 0.05 = 160 (NOT 2x edge friction = 120).
    assert!(
        (step.state.velocity.x - 160.0).abs() < 0.05,
        "expected 1x friction speed 160 at Z=500 above floor, got {}",
        step.state.velocity.x
    );
}

#[test]
fn nq_water_jump_does_not_clobber_active_teleport_time() {
    let result = q1_check_water_jump(0, [10.0, 0.0, 0.0], 0.5, [-1.0, 0.0, 0.0], 0.5, 32.0, 10.0)
        .expect("waist hit should return movedir update");
    assert_eq!(
        result.3, None,
        "high_fraction != 1.0 must not overwrite teleport_time"
    );
    let jump = q1_check_water_jump(0, [10.0, 0.0, 0.0], 0.5, [-1.0, 0.0, 0.0], 1.0, 32.0, 10.0)
        .expect("clear eye trace should trigger water jump");
    assert_eq!(jump.3, Some(12.0));
    assert_eq!(jump.1[2], 225.0);
}

#[test]
fn q1_pusher_blocked_rollback_preserves_unrotated_blocker_angles() {
    struct MockPusherServices {
        entities: std::collections::HashMap<String, PusherEntity>,
        blocker_name: String,
    }
    impl PusherServices for MockPusherServices {
        fn candidates(&self) -> Vec<String> {
            vec![self.blocker_name.clone()]
        }
        fn read(&self, actor: &str) -> Option<PusherEntity> {
            self.entities.get(actor).cloned()
        }
        fn write(&mut self, entity: PusherEntity) {
            self.entities.insert(entity.actor.clone(), entity);
        }
        fn link(&mut self, _actor: &str, _touch_triggers: bool) {}
        fn collision_enabled(&mut self, _actor: &str, _enabled: bool) {}
        fn test_position(&self, entity: &PusherEntity) -> bool {
            entity.actor == self.blocker_name
        }
        fn push(&mut self, mut entity: PusherEntity, displacement: Vec3) -> Option<PusherEntity> {
            entity.origin.x += displacement.x;
            entity.origin.y += displacement.y;
            entity.origin.z += displacement.z;
            self.write(entity.clone());
            Some(entity)
        }
        fn blocked(&mut self, _pusher: &str, _other: &str) {}
        fn think(&mut self, _actor: &str) {}
    }

    let bounds = Bounds {
        min: Vec3 {
            x: -16.0,
            y: -16.0,
            z: -16.0,
        },
        max: Vec3 {
            x: 16.0,
            y: 16.0,
            z: 16.0,
        },
    };
    let mut entities = std::collections::HashMap::new();
    entities.insert(
        "door".to_string(),
        PusherEntity {
            actor: "door".to_string(),
            move_type: 7,
            solid: "bsp".to_string(),
            flags: 0,
            origin: Vec3::default(),
            angles: Vec3::default(),
            velocity: Vec3::default(),
            angular_velocity: Vec3 {
                x: 0.0,
                y: 90.0,
                z: 0.0,
            },
            bounds,
            absolute_bounds: bounds,
            ground_actor: None,
            local_time: 0.0,
            next_think: 1.0,
        },
    );
    entities.insert(
        "player".to_string(),
        PusherEntity {
            actor: "player".to_string(),
            move_type: Q1_MOVE_WALK as i32,
            solid: "slidebox".to_string(),
            flags: Q1_FLAG_ONGROUND as i32,
            origin: Vec3 {
                x: 8.0,
                y: 0.0,
                z: 0.0,
            },
            angles: Vec3 {
                x: 0.0,
                y: 45.0,
                z: 0.0,
            },
            velocity: Vec3::default(),
            angular_velocity: Vec3::default(),
            bounds,
            absolute_bounds: bounds,
            ground_actor: Some("door".to_string()),
            local_time: 0.0,
            next_think: 0.0,
        },
    );
    let mut services = MockPusherServices {
        entities,
        blocker_name: "player".to_string(),
    };
    let res = move_q1_pusher(
        &mut services,
        &PusherMoveInput {
            actor: "door".to_string(),
            elapsed_seconds: 0.1,
            movement: PusherMoveKind::Rotate,
        },
    );
    assert_eq!(res.status, PusherStatus::Blocked);
    let player = services.read("player").expect("player exists");
    assert!(
        (player.angles.y - 45.0).abs() < 0.001,
        "blocked unrotated entity must keep original yaw 45, got {}",
        player.angles.y
    );
}

#[test]
fn q2_classic_air_water_level_zero_grounding_and_ladder() {
    let numeric = Binary32Numeric;
    let pm = ClassicPmove {
        state: ClassicPmoveState {
            pm_type: PmTypeT::Normal,
            origin: [0.0, 0.0, 24.0 * 8.0],
            velocity: [0.0, 0.0, 0.0],
            pm_flags: 0,
            pm_time: 0,
            gravity: 800.0,
            delta_angles: [0.0, 0.0, 0.0],
        },
        cmd: ClassicCommand {
            msec: 50,
            // Pitch -30 degrees (looking up) in Q2 shorts: -30 * 65536 / 360 = -5461
            angles: [-5461.0, 0.0, 0.0],
            forward_move: 300.0,
            side_move: 0.0,
            up_move: 0.0,
            buttons: 0,
            impulse: 0,
            light_level: 0,
        },
        snapinitial: false,
        num_touch: 0,
        touch_ents: Vec::new(),
        touch_traces: Vec::new(),
        viewangles: [0.0, 0.0, 0.0],
        viewheight: 22.0,
        mins: [-16.0, -16.0, -24.0],
        maxs: [16.0, 16.0, 32.0],
        ground_entity: None,
        water_type: 0,
        water_level: 0,
        character_bounds: player_bounds_q1(),
        body_bounds: None,
        previous_bounds: None,
        trace: Box::new(|start, _mins, _maxs, end| {
            if end[2] < start[2] && start[2] <= 24.5 {
                return q2_trace_hit(0.0, start, [0.0, 0.0, 1.0], 1);
            }
            if end[0] > start[0] {
                return q2_trace_hit(0.5, start, [-1.0, 0.0, 0.0], CONTENTS_LADDER);
            }
            q2_trace_clear(end)
        }),
        pointcontents: Box::new(|_| 0),
    };
    let out = ClassicMove::run(
        pm,
        MovementMath::new(&numeric, Edition::Classic),
        0.0,
        false,
        false,
        1.0,
    );
    assert_eq!(
        out.water_level, 0,
        "Q2 classic air (contents == 0) must have water_level == 0"
    );
    assert!(
        out.state.velocity[2] > 0.0,
        "Q2 classic looking up into a ladder must climb upward (vel.z > 0), got {}",
        out.state.velocity[2]
    );

    // Pure grounding test without ladder:
    let pm_ground = ClassicPmove {
        state: ClassicPmoveState {
            pm_type: PmTypeT::Normal,
            origin: [0.0, 0.0, 24.0 * 8.0],
            velocity: [0.0, 0.0, 0.0],
            pm_flags: 0,
            pm_time: 0,
            gravity: 800.0,
            delta_angles: [0.0, 0.0, 0.0],
        },
        cmd: ClassicCommand {
            msec: 50,
            angles: [0.0, 0.0, 0.0],
            forward_move: 0.0,
            side_move: 0.0,
            up_move: 0.0,
            buttons: 0,
            impulse: 0,
            light_level: 0,
        },
        snapinitial: false,
        num_touch: 0,
        touch_ents: Vec::new(),
        touch_traces: Vec::new(),
        viewangles: [0.0, 0.0, 0.0],
        viewheight: 22.0,
        mins: [-16.0, -16.0, -24.0],
        maxs: [16.0, 16.0, 32.0],
        ground_entity: None,
        water_type: 0,
        water_level: 0,
        character_bounds: player_bounds_q1(),
        body_bounds: None,
        previous_bounds: None,
        trace: Box::new(|start, _mins, _maxs, end| {
            if end[2] < start[2] && start[2] <= 24.5 {
                return q2_trace_hit(0.0, start, [0.0, 0.0, 1.0], 1);
            }
            q2_trace_clear(end)
        }),
        pointcontents: Box::new(|_| 0),
    };
    let out_ground = ClassicMove::run(
        pm_ground,
        MovementMath::new(&numeric, Edition::Classic),
        0.0,
        false,
        false,
        1.0,
    );
    assert_eq!(out_ground.water_level, 0);
    assert!(out_ground.ground_entity.is_some());
    assert_ne!(out_ground.state.pm_flags & PMF_ON_GROUND, 0);
}

#[test]
fn q2_rerelease_duck_viewheight_is_minus_2() {
    let numeric = Binary32Numeric;
    let math = MovementMath::new(&numeric, Edition::Rerelease);
    let ctx = crate::q2_rerelease::RereleaseMovementContext::default();
    let pm = KexPmoveT {
        state: KexPmoveState {
            pm_type: KexPmTypeT::Normal,
            origin: [0.0, 0.0, 24.0],
            velocity: [0.0, 0.0, 0.0],
            pm_flags: PMF_ON_GROUND,
            pm_time: 0,
            gravity: 800.0,
            delta_angles: [0.0, 90.0, 0.0],
            viewheight: 22.0,
        },
        cmd: KexPmoveCmd {
            msec: 50,
            angles: [0.0, 0.0, 0.0],
            forwardmove: 0.0,
            sidemove: 0.0,
            buttons: BUTTON_CROUCH,
            server_frame: 1,
        },
        snapinitial: false,
        touch: TouchListT::default(),
        viewangles: [0.0, 0.0, 0.0],
        mins: [-16.0, -16.0, -24.0],
        maxs: [16.0, 16.0, 32.0],
        groundentity: Some(TraceHit::World { model: 0 }),
        groundplane: CplaneT {
            normal: [0.0, 0.0, 1.0],
            dist: 0.0,
            kind: 0,
            signbits: 0,
        },
        watertype: 0,
        waterlevel: 0,
        player: None,
        viewoffset: [0.0, 0.0, 0.0],
        screen_blend: [0.0; 4],
        rdflags: 0,
        jump_sound: false,
        step_clip: false,
        impact_delta: 0.0,
        character_bounds: player_bounds_q1(),
        body_bounds: None,
        previous_bounds: None,
        trace: Box::new(|start, _mins, _maxs, end, _pass, _mask| {
            if end[2] < start[2] {
                return q2_trace_hit(0.0, start, [0.0, 0.0, 1.0], 1);
            }
            q2_trace_clear(end)
        }),
        clip: Box::new(|_start, _mins, _maxs, end, _mask| q2_trace_clear(end)),
        pointcontents: Box::new(|_| 0),
    };
    let (out, _ctx) = RereleaseMove::run(
        pm,
        math,
        PmConfigT {
            airaccel: 0.0,
            n64_physics: false,
        },
        ctx,
        false,
        1.0,
    );
    assert_ne!(out.state.pm_flags & PMF_DUCKED, 0, "player must be ducked");
    assert!(
        (out.state.viewheight - (-2.0)).abs() < 0.001,
        "Q2 rerelease ducked viewheight must be -2.0, got {}",
        out.state.viewheight
    );
    assert!(
        (out.maxs[2] - 4.0).abs() < 0.001,
        "Q2 rerelease ducked maxs.z must be 4.0, got {}",
        out.maxs[2]
    );
    assert!(
        (out.viewangles[1] - 90.0).abs() < 0.001,
        "Q2 rerelease clamp_angles must preserve degree delta_angles (90.0), got {}",
        out.viewangles[1]
    );
}

#[test]
fn q3_grapple_pull_preserved_in_check_duck() {
    const PMF_GRAPPLE_PULL: i32 = 2048;
    const PMF_INVULEXPAND: i32 = 16384;
    let mut motion = default_q3_motion();
    motion.pm_flags = PMF_GRAPPLE_PULL | PMF_INVULEXPAND;
    motion.grapple_point = Vec3 {
        x: 500.0,
        y: 0.0,
        z: 24.0,
    };
    let cmd = Q3Command {
        server_time: 16,
        angles: Vec3::default(),
        buttons: 0,
        weapon: 1,
        forward_move: 0.0,
        right_move: 0.0,
        up_move: 0.0,
    };
    let options = Q3MotionOptions::new_hooks(
        Box::new(|_start, end, _bounds, _actor, _mask| q3_clear_trace(end)),
        Box::new(|_pt, _actor| 0),
        player_bounds_q1(),
        default_q3_postures(),
        1,
        Q3MotionHooks {
            event: Box::new(|_, _| {}),
            animation: Box::new(|_, _| {}),
            weapon: Box::new(|_| true),
            torso: Box::new(|_| {}),
            firing: Box::new(|_| false),
            contact: Box::new(|_, _| {}),
        },
    );
    move_player(&mut motion, cmd, options).expect("move_player succeeds");
    assert_ne!(
        motion.pm_flags & PMF_GRAPPLE_PULL,
        0,
        "check_duck must preserve PMF_GRAPPLE_PULL (2048)"
    );
    assert_eq!(
        motion.pm_flags & PMF_INVULEXPAND,
        0,
        "check_duck must clear PMF_INVULEXPAND (16384) when not invulnerable"
    );
}

#[test]
fn q3_bob_cycle_220_does_not_overflow() {
    let mut motion = default_q3_motion();
    motion.bob_cycle = 220;
    motion.velocity = Vec3 {
        x: 320.0,
        y: 0.0,
        z: 0.0,
    };
    let cmd = Q3Command {
        server_time: 50,
        angles: Vec3::default(),
        buttons: 0,
        weapon: 1,
        forward_move: 127.0,
        right_move: 0.0,
        up_move: 0.0,
    };
    let options = Q3MotionOptions::new_hooks(
        Box::new(|start, end, _bounds, _actor, _mask| {
            if end.z < start.z {
                q3_hit_trace(
                    0.0,
                    start,
                    Vec3 {
                        x: 0.0,
                        y: 0.0,
                        z: 1.0,
                    },
                )
            } else {
                q3_clear_trace(end)
            }
        }),
        Box::new(|_pt, _actor| 0),
        player_bounds_q1(),
        default_q3_postures(),
        1,
        Q3MotionHooks {
            event: Box::new(|_, _| {}),
            animation: Box::new(|_, _| {}),
            weapon: Box::new(|_| true),
            torso: Box::new(|_| {}),
            firing: Box::new(|_| false),
            contact: Box::new(|_, _| {}),
        },
    );
    move_player(&mut motion, cmd, options).expect("bob_cycle = 220 must not overflow u8");
    assert_eq!(motion.bob_cycle, ((220.0 + 0.4 * 50.0) as i32 & 255) as u8);
}

#[test]
fn q3_ev_step_events_are_6_to_9() {
    assert_eq!(step_event_for_delta(2.0), None);
    assert_eq!(step_event_for_delta(4.0), Some(EV_STEP_4));
    assert_eq!(EV_STEP_4, 6);
    assert_eq!(step_event_for_delta(8.0), Some(EV_STEP_8));
    assert_eq!(EV_STEP_8, 7);
    assert_eq!(step_event_for_delta(12.0), Some(EV_STEP_12));
    assert_eq!(EV_STEP_12, 8);
    assert_eq!(step_event_for_delta(16.0), Some(EV_STEP_16));
    assert_eq!(EV_STEP_16, 9);

    let events: Rc<RefCell<Vec<i32>>> = Rc::new(RefCell::new(Vec::new()));
    let events_clone = Rc::clone(&events);
    let mut motion = default_q3_motion();
    motion.origin = Vec3 {
        x: 0.0,
        y: 0.0,
        z: 24.0,
    };
    motion.velocity = Vec3 {
        x: 320.0,
        y: 0.0,
        z: 0.0,
    };
    let cmd = Q3Command {
        server_time: 50,
        angles: Vec3::default(),
        buttons: 0,
        weapon: 1,
        forward_move: 127.0,
        right_move: 0.0,
        up_move: 0.0,
    };
    let options = Q3MotionOptions::new_hooks(
        Box::new(|start, end, _bounds, _actor, _mask| {
            if end.z < start.z {
                let floor_z = if start.x >= 2.0 { 40.0 } else { 24.0 };
                if start.z >= floor_z && end.z <= floor_z {
                    let frac = ((start.z - floor_z) / (start.z - end.z)).clamp(0.0, 1.0);
                    return q3_hit_trace(
                        frac,
                        Vec3 {
                            x: start.x,
                            y: start.y,
                            z: floor_z,
                        },
                        Vec3 {
                            x: 0.0,
                            y: 0.0,
                            z: 1.0,
                        },
                    );
                }
            }
            if end.x > 2.0 && start.z < 40.0 {
                let frac = ((2.0 - start.x) / (end.x - start.x)).clamp(0.0, 1.0);
                return q3_hit_trace(
                    frac,
                    Vec3 {
                        x: 2.0,
                        y: start.y,
                        z: start.z,
                    },
                    Vec3 {
                        x: -1.0,
                        y: 0.0,
                        z: 0.0,
                    },
                );
            }
            q3_clear_trace(end)
        }),
        Box::new(|_pt, _actor| 0),
        player_bounds_q1(),
        default_q3_postures(),
        1,
        Q3MotionHooks {
            event: Box::new(move |_, ev| events_clone.borrow_mut().push(ev)),
            animation: Box::new(|_, _| {}),
            weapon: Box::new(|_| true),
            torso: Box::new(|_| {}),
            firing: Box::new(|_| false),
            contact: Box::new(|_, _| {}),
        },
    );
    move_player(&mut motion, cmd, options).expect("step move succeeds");
    let emitted = events.borrow();
    assert!(
        emitted.contains(&EV_STEP_16),
        "stepping up 16u must emit EV_STEP_16 (9), got {:?}",
        *emitted
    );
    assert!(
        !emitted.iter().any(|&e| (223..=226).contains(&e)),
        "must never emit wrong step codes 223..=226: {:?}",
        *emitted
    );
}

#[test]
fn q3_overclip_1_001_sign_aware_and_no_zeroing() {
    assert!((Q3_OVERBOUNCE - 1.001).abs() < 1e-6);
    let neg = q3_clip(
        Vec3 {
            x: 0.05,
            y: 0.0,
            z: -100.0,
        },
        Vec3 {
            x: 0.0,
            y: 0.0,
            z: 1.0,
        },
    );
    assert!(
        (neg.z - 0.1).abs() < 1e-4,
        "negative dot -100 * 1.001 must leave z = +0.1, got {}",
        neg.z
    );
    assert!(
        (neg.x - 0.05).abs() < 1e-6,
        "Q3 clip must NOT zero small components (< 0.1), got {}",
        neg.x
    );

    let pos = q3_clip(
        Vec3 {
            x: 0.0,
            y: 0.0,
            z: 100.0,
        },
        Vec3 {
            x: 0.0,
            y: 0.0,
            z: 1.0,
        },
    );
    let expected_z = 100.0f32 - (100.0f32 / 1.001f32);
    assert!(
        (pos.z - expected_z).abs() < 1e-4,
        "positive dot must divide by 1.001 -> expected {}, got {}",
        expected_z,
        pos.z
    );
}

#[test]
fn q3_holdable_allows_weapon_when_already_held() {
    assert_eq!(
        step_holdable_decision(USE_ITEM_HELD, true, HI_MEDKIT, 50, 100),
        HoldableOutcome::NotConsumed,
        "already-held USE_ITEM must not block weapon processing"
    );
    assert_eq!(
        step_holdable_decision(0, true, HI_MEDKIT, 125, 100),
        HoldableOutcome::ConsumedWhileHeld,
        "initial press on medkit at overheal cap still early-returns"
    );
}

#[test]
fn q3_swept_step_reports_bumped_and_gates_gravity() {
    let mut origin = Vec3::default();
    let mut velocity = Vec3 {
        x: 100.0,
        y: 0.0,
        z: 50.0,
    };
    let (_stop, _impact, bumped) = q3_swept_step(
        &mut origin,
        &mut velocity,
        0.0,
        0.1,
        Some(Vec3 {
            x: 0.0,
            y: 0.0,
            z: 1.0,
        }),
        &mut |_s, end| BodyTrace {
            fraction: 1.0,
            end,
            normal: Vec3::default(),
            all_solid: false,
            start_solid: false,
        },
    );
    assert!(!bumped, "clear trace must report bumped == false");
    assert!(
        (velocity.z - 50.0).abs() < 1e-5,
        "gravity == 0.0 must not clip velocity against ground_normal, got {}",
        velocity.z
    );

    let mut origin2 = Vec3::default();
    let mut velocity2 = Vec3 {
        x: 100.0,
        y: 0.0,
        z: 0.0,
    };
    let (_stop2, _impact2, bumped2) = q3_swept_step(
        &mut origin2,
        &mut velocity2,
        0.0,
        0.1,
        None,
        &mut |start, end| {
            if end.x > 5.0 {
                BodyTrace {
                    fraction: 0.5,
                    end: Vec3 {
                        x: 5.0,
                        y: start.y,
                        z: start.z,
                    },
                    normal: Vec3 {
                        x: -1.0,
                        y: 0.0,
                        z: 0.0,
                    },
                    all_solid: false,
                    start_solid: false,
                }
            } else {
                BodyTrace {
                    fraction: 1.0,
                    end,
                    normal: Vec3::default(),
                    all_solid: false,
                    start_solid: false,
                }
            }
        },
    );
    assert!(bumped2, "wall collision must report bumped == true");
}

#[test]
fn audited_physics_presets_and_walk_kernels_match_qsrc() {
    use crate::constants::PhysicsPreset;
    use crate::walk::{accelerate, friction};

    let q1 = PhysicsPreset::q1();
    assert_eq!(q1.air_accelerate, 10.0);
    assert_eq!(q1.air_wish_speed_cap, Some(30.0));

    let qw = PhysicsPreset::quakeworld();
    assert_eq!(qw.air_accelerate, 10.0);
    assert_eq!(qw.air_wish_speed_cap, Some(30.0));
    assert_eq!(qw.friction, 4.0);

    let q3 = PhysicsPreset::q3();
    assert_eq!(q3.friction, 6.0);
    assert_eq!(q3.air_accelerate, 1.0);
    assert_eq!(q3.air_wish_speed_cap, None);

    // Friction snaps XY to zero when speed < 1.0 while preserving Z.
    let snapped = friction(
        Vec3 {
            x: 0.4,
            y: -0.3,
            z: -0.2,
        },
        &q3,
        0.05,
        1.0,
    );
    assert_eq!(snapped.x, 0.0);
    assert_eq!(snapped.y, 0.0);
    assert!((snapped.z - (-0.2)).abs() < 1e-6);

    // Air accelerate with Q1/QW preset caps wishspeed at 30.0 while using accel=10.0.
    let v_air = accelerate(
        Vec3::default(),
        Vec3 {
            x: 1.0,
            y: 0.0,
            z: 0.0,
        },
        320.0,
        &qw,
        0.05,
        true,
    );
    assert!(
        (v_air.x - 30.0).abs() < 1e-5,
        "QW air accel must cap wishspd at 30.0, got {}",
        v_air.x
    );
}

#[test]
fn q3_motion_options_default_ladders_false() {
    let options = Q3MotionOptions::new_hooks(
        Box::new(|_start, end, _bounds, _actor, _mask| q3_clear_trace(end)),
        Box::new(|_pt, _actor| 0),
        player_bounds_q1(),
        default_q3_postures(),
        1,
        Q3MotionHooks {
            event: Box::new(|_, _| {}),
            animation: Box::new(|_, _| {}),
            weapon: Box::new(|_| true),
            torso: Box::new(|_| {}),
            firing: Box::new(|_| false),
            contact: Box::new(|_, _| {}),
        },
    );
    assert!(!options.ladders, "vanilla Q3 bg_pmove.c has no ladders");
}

#[test]
fn netquake_walk_move_sets_onground_for_slidebox_stepping_onto_bsp_stair() {
    let scene = MockScene {
        trace_fn: Box::new(|q| {
            // Vertical step wall at x = 4 when z < 36; stair top at z = 36 when x >= 4.
            if q.end.z < q.start.z {
                // Step-down trace hits BSP world floor at z = 36.
                q1_hit_trace(
                    0.5,
                    Vec3 {
                        x: q.start.x,
                        y: q.start.y,
                        z: 36.0,
                    },
                    Vec3 {
                        x: 0.0,
                        y: 0.0,
                        z: 1.0,
                    },
                )
            } else if q.start.z < 36.0 && q.end.x > 4.0 {
                // Horizontal blocked by vertical stair riser (normal.z == 0 -> clip & 2).
                q1_hit_trace(
                    0.2,
                    Vec3 {
                        x: 4.0,
                        y: q.start.y,
                        z: q.start.z,
                    },
                    Vec3 {
                        x: -1.0,
                        y: 0.0,
                        z: 0.0,
                    },
                )
            } else {
                q1_clear_trace(q.end)
            }
        }),
        contents_fn: Box::new(|_| PointContentsResult::Q1 {
            contents: Q1_CONTENTS_EMPTY,
        }),
    };
    let services = MockServices {
        scene,
        numeric: Binary32Numeric,
    };
    let context = MovementContext::new(
        &services,
        test_actor(),
        test_environment(),
        TraceShape::Box {
            bounds: player_bounds_q1(),
        },
        None,
        Q1_MOVE_WALK as i32,
        MovementOptions::default(),
    );
    let mut step = NetQuakeStep {
        context,
        state: Q1MovementState {
            origin: Vec3 {
                x: 0.0,
                y: 0.0,
                z: 24.0,
            },
            velocity: Vec3 {
                x: 200.0,
                y: 0.0,
                z: 0.0,
            },
            angles: Vec3::default(),
            old_origin: Vec3 {
                x: 0.0,
                y: 0.0,
                z: 24.0,
            },
            angular_velocity: Vec3::default(),
            view_angles: Vec3::default(),
            punch_angles: Vec3::default(),
            move_type: Q1_MOVE_WALK as i32,
            flags: Q1_FLAG_ONGROUND as i32,
            ground: TraceHit::World { model: 0 },
            water_level: 0,
            water_type: Q1_CONTENTS_EMPTY,
            teleport_time_seconds: 0.0,
            water_jump_direction: Vec3::default(),
            ideal_pitch: 0.0,
            fix_angle: false,
            health: 100,
        },
        frame_seconds: 0.1,
        solid: "slidebox",
        time: SourceTime::Seconds(1.0),
        ladder: false,
        time_seconds: 1.0,
        max_velocity: None,
        no_step: false,
    };
    step.walk_move(false);
    assert_ne!(
        step.state.flags & (Q1_FLAG_ONGROUND as i32),
        0,
        "slidebox player stepping onto BSP stair must set FL_ONGROUND"
    );
    assert_eq!(step.state.ground, TraceHit::World { model: 0 });
}
