// SPDX-License-Identifier: GPL-2.0-or-later
//! Bot movement projection. Port of `bots/behavior/prediction.ts`
//! (`projectBotMovement`): a detached replay of selected movement
//! over input frames, classifying source stop requests from actual
//! movement output. The observation scene mirrors the TS
//! trace-capture wrappers (the last executed query is reported).

use std::cell::RefCell;

use quake_contracts::math::{Bounds, Vec3};
use quake_contracts::movement::{
    AnimationStepInput, AnimationStepResult, MovementContinuation, MovementOutcome,
    MovementProvider, MovementResult, MovementServices, MovementState, MovementTouchContact,
    WeaponStepInput, WeaponStepResult,
};
use quake_contracts::numeric::NumericOperations;
use quake_contracts::scene_trace::{
    LeafQueryResult, PointContentsQuery, PointContentsResult, SceneQueries, TraceHit, TraceQuery,
    TraceResult,
};
use quake_contracts::time::SourceTime;

use crate::behavior::q3::navigation::BotMovementPrediction;

/// Full replay output (`BotTravelPredictionResult` from
/// `behavior/q3/travel/types.ts`; named distinctly because the
/// travel controller keeps a reduced shape under that name).
pub struct BotMovementProjectionResult {
    pub end: Vec3,
    pub end_area: Option<i32>,
    pub velocity: Vec3,
    pub frames: i32,
    pub stop_event: i32,
    pub trajectory: Vec<Vec3>,
    pub seconds: f64,
    pub grounded: bool,
    pub water_level: i32,
    pub trace: Option<(TraceQuery, TraceResult)>,
    pub bounds: Option<Bounds>,
}

/// Projection-boundary classify output (`BotMovementStop`).
pub struct BotMovementStop {
    pub events: i32,
    pub origin: Vec3,
    pub area: Option<i32>,
}

pub trait BotMovementProjection {
    fn provider(&self) -> &dyn MovementProvider;
    fn services(&self) -> &dyn MovementServices;
    fn input(
        &self,
        previous: Option<&MovementResult>,
        frame: i32,
        command_move: Vec3,
    ) -> quake_contracts::movement::MovementInput;
    fn stop(
        &self,
        previous: Option<&MovementResult>,
        result: &MovementResult,
        frame: i32,
    ) -> BotMovementStop;
}

fn dispatch_move(
    provider: &dyn MovementProvider,
    services: &dyn MovementServices,
    input: &quake_contracts::movement::MovementInput,
) -> MovementResult {
    match input {
        quake_contracts::movement::MovementInput::Q1Netquake(input) => {
            MovementResult::Q1Netquake(provider.move_q1(input, services))
        }
        quake_contracts::movement::MovementInput::Q1Quakeworld(input) => {
            MovementResult::Q1Quakeworld(provider.move_qw(input, services))
        }
        quake_contracts::movement::MovementInput::Q2Classic(input) => {
            MovementResult::Q2Classic(provider.move_q2(input, services))
        }
        quake_contracts::movement::MovementInput::Q2Rerelease(input) => {
            MovementResult::Q2Rerelease(provider.move_q2_rerelease(input, services))
        }
        quake_contracts::movement::MovementInput::Q3(input) => {
            MovementResult::Q3(provider.move_q3(input, services))
        }
    }
}

fn input_frame(input: &quake_contracts::movement::MovementInput) -> SourceTime {
    match input {
        quake_contracts::movement::MovementInput::Q1Netquake(input) => input.fields.frame.elapsed,
        quake_contracts::movement::MovementInput::Q1Quakeworld(input) => input.fields.frame.elapsed,
        quake_contracts::movement::MovementInput::Q2Classic(input) => input.fields.frame.elapsed,
        quake_contracts::movement::MovementInput::Q2Rerelease(input) => input.fields.frame.elapsed,
        quake_contracts::movement::MovementInput::Q3(input) => input.fields.frame.elapsed,
    }
}

/// Scene wrapper capturing the last executed collision query.
struct ObservingScene<'a> {
    inner: &'a dyn SceneQueries,
    last_trace: RefCell<Option<(TraceQuery, TraceResult)>>,
}

impl SceneQueries for ObservingScene<'_> {
    fn trace(&self, query: &TraceQuery) -> TraceResult {
        let result = self.inner.trace(query);
        *self.last_trace.borrow_mut() = Some((query.clone(), result.clone()));
        result
    }

    fn point_contents(&self, query: &PointContentsQuery) -> PointContentsResult {
        self.inner.point_contents(query)
    }

    fn box_leaves(&self, bounds: &Bounds, limit: usize) -> LeafQueryResult {
        self.inner.box_leaves(bounds, limit)
    }

    fn areas_connected(&self, first: i32, second: i32) -> bool {
        self.inner.areas_connected(first, second)
    }

    fn cluster_visible(&self, from: i32, to: i32, phs: bool) -> bool {
        self.inner.cluster_visible(from, to, phs)
    }
}

struct ObservingServices<'a> {
    inner: &'a dyn MovementServices,
    scene: ObservingScene<'a>,
}

impl MovementServices for ObservingServices<'_> {
    fn input_application(&self) -> Option<&quake_contracts::movement::MovementInputApplication> {
        self.inner.input_application()
    }

    fn scene(&self) -> &dyn SceneQueries {
        &self.scene
    }

    fn numeric(&self) -> &dyn NumericOperations {
        self.inner.numeric()
    }

    fn touch(&self, contact: &MovementTouchContact, state: &MovementState) -> MovementContinuation {
        self.inner.touch(contact, state)
    }

    fn weapon_step(&self, input: &WeaponStepInput, state: &MovementState) -> WeaponStepResult {
        self.inner.weapon_step(input, state)
    }

    fn animation_step(&self, input: &AnimationStepInput) -> AnimationStepResult {
        self.inner.animation_step(input)
    }
}

/// Source prediction requests replay selected movement over
/// detached input; no actor writes or source frame loop.
pub fn project_bot_movement(
    query: &BotMovementPrediction,
    projection: &dyn BotMovementProjection,
) -> BotMovementProjectionResult {
    let provider = projection.provider();
    let services = ObservingServices {
        inner: projection.services(),
        scene: ObservingScene {
            inner: projection.services().scene(),
            last_trace: RefCell::new(None),
        },
    };
    let mut previous: Option<MovementResult> = None;
    let mut end = query.origin;
    let mut velocity = query.velocity;
    let mut seconds = 0.0_f64;
    let mut frames: i32 = 0;
    let mut stop_event: i32 = 0;
    let mut grounded = query.on_ground;
    let mut water_level: i32 = 0;
    let mut end_area: Option<i32> = None;
    let mut bounds: Option<Bounds> = None;
    let mut trajectory: Vec<Vec3> = vec![query.origin];
    let no_command = Vec3 {
        x: 0.0,
        y: 0.0,
        z: 0.0,
    };
    for frame in 0..query.max_frames {
        let command_move = if frame < query.command_frames {
            query.command_move
        } else {
            no_command
        };
        let input = projection.input(previous.as_ref(), frame, command_move);
        let (prediction_mode, profile_id) = match &input {
            quake_contracts::movement::MovementInput::Q1Netquake(input) => {
                (input.fields.prediction, input.profile.fields.id.clone())
            }
            quake_contracts::movement::MovementInput::Q1Quakeworld(input) => {
                (input.fields.prediction, input.profile.fields.id.clone())
            }
            quake_contracts::movement::MovementInput::Q2Classic(input) => {
                (input.fields.prediction, input.profile.fields.id.clone())
            }
            quake_contracts::movement::MovementInput::Q2Rerelease(input) => {
                (input.fields.prediction, input.profile.fields.id.clone())
            }
            quake_contracts::movement::MovementInput::Q3(input) => {
                (input.fields.prediction, input.profile.fields.id.clone())
            }
        };
        if !prediction_mode || provider.id() != &profile_id {
            panic!("Bot projection requires the selected provider in prediction mode");
        }
        let elapsed = match input_frame(&input) {
            SourceTime::Milliseconds(value) => value / 1000.0,
            SourceTime::Seconds(value) => value,
        };
        if !(elapsed > 0.0) {
            panic!("Bot movement projection must advance detached source time");
        }
        let result = dispatch_move(provider, &services, &input);
        if matches!(
            result,
            MovementResult::Q1Netquake(MovementOutcome::ActorRemoved { .. })
                | MovementResult::Q1Quakeworld(MovementOutcome::ActorRemoved { .. })
                | MovementResult::Q2Classic(MovementOutcome::ActorRemoved { .. })
                | MovementResult::Q2Rerelease(
                    quake_contracts::movement::Q2RereleaseMovementResult::ActorRemoved { .. }
                )
                | MovementResult::Q3(MovementOutcome::ActorRemoved { .. })
        ) {
            panic!("Movement projection attempted to remove the authoritative actor");
        }
        macro_rules! collect {
            ($fields:expr, $origin:expr, $velocity:expr) => {{
                let fields = $fields;
                end = $origin;
                velocity = $velocity;
                grounded = !matches!(fields.ground, TraceHit::None);
                water_level = fields.water_level;
                bounds = Some(fields.bounds.clone());
            }};
        }
        match &result {
            MovementResult::Q1Netquake(MovementOutcome::Active { fields, state }) => {
                collect!(fields, state.origin, state.velocity)
            }
            MovementResult::Q1Quakeworld(MovementOutcome::Active { fields, state }) => {
                collect!(fields, state.origin, state.velocity)
            }
            MovementResult::Q2Classic(MovementOutcome::Active { fields, state }) => collect!(
                fields,
                Vec3 {
                    x: (state.origin_eighths[0] as f32) / 8.0,
                    y: (state.origin_eighths[1] as f32) / 8.0,
                    z: (state.origin_eighths[2] as f32) / 8.0,
                },
                Vec3 {
                    x: (state.velocity_eighths[0] as f32) / 8.0,
                    y: (state.velocity_eighths[1] as f32) / 8.0,
                    z: (state.velocity_eighths[2] as f32) / 8.0,
                }
            ),
            MovementResult::Q2Rerelease(
                quake_contracts::movement::Q2RereleaseMovementResult::Active {
                    fields, state, ..
                },
            ) => collect!(fields, state.origin, state.velocity),
            MovementResult::Q3(MovementOutcome::Active { fields, state }) => {
                collect!(fields, state.origin, state.velocity)
            }
            _ => unreachable!("actor-removed is rejected above"),
        }
        let stop = projection.stop(previous.as_ref(), &result, frame);
        end_area = stop.area;
        stop_event = stop.events & query.stop_events;
        if stop_event != 0 {
            end = stop.origin;
        }
        seconds += elapsed;
        frames += 1;
        trajectory.push(end);
        previous = Some(result);
        if stop_event != 0 {
            break;
        }
    }
    let trace = services.scene.last_trace.into_inner();
    BotMovementProjectionResult {
        end,
        end_area,
        velocity,
        frames,
        stop_event,
        trajectory,
        seconds,
        grounded,
        water_level,
        trace,
        bounds,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use quake_contracts::identity::{create_identity_owner, OwnedActor};
    use quake_contracts::movement::{
        ActorAnimationState, AnimationState, ArsenalState, WeaponState,
    };
    use quake_contracts::movement::{
        MovementProfileFields, MovementState, Q1MovementInput, Q1MovementParameters,
        Q1MovementProfile, Q1MovementResult, Q1MovementState, Q2MovementInput, Q2MovementProfile,
        Q2RereleaseMovementInput, Q2RereleaseMovementProfile, QwMovementInput, QwMovementProfile,
    };
    use quake_contracts::protocol::Q1UserCommand;
    use quake_contracts::time::{ClockProfile, FrameContext, FramePhase, SourceTime};
    use std::cell::Cell;

    fn actor() -> OwnedActor {
        let owner = create_identity_owner("test");
        owner.owned_actor(owner.actor(1, 1), "prov".to_string())
    }

    fn profile_fields() -> MovementProfileFields {
        MovementProfileFields {
            id: "prov".to_string(),
            clock: ClockProfile::default(),
            numeric: quake_contracts::numeric::NumericProfile {
                id: "binary64".to_string(),
                arithmetic: quake_contracts::numeric::ArithmeticProfile::DonorBinary64 {
                    source: "binary64".to_string(),
                },
                float_to_int: quake_contracts::numeric::FloatToIntProfile::CheckedCTruncation,
            },
        }
    }

    fn q1_input(frame: i32) -> quake_contracts::movement::MovementInput {
        let _ = frame;
        let fields = quake_contracts::movement::MovementInputFields {
            actor: actor(),
            command_sequence: 0,
            frame: FrameContext {
                frame: 0,
                time: SourceTime::Milliseconds(0.0),
                elapsed: SourceTime::Milliseconds(16.0),
                phase: FramePhase::EntityPhysics,
            },
            shape: quake_contracts::scene_trace::TraceShape::Point,
            current_bounds: None,
            environment: quake_contracts::movement::MovementEnvironment {
                client_outputs: None,
                speed_multiplier: None,
                pose: None,
                health: 100,
                flight: false,
                haste: false,
                invulnerable: false,
                gravity_multiplier: 1.0,
            },
            arsenal: ArsenalState {
                provider: "prov".to_string(),
                active_weapon: None,
                state: WeaponState::Q1 {
                    frame: 0,
                    attack_finished_seconds: 0.0,
                    source_weapon: 0,
                },
                ammo: vec![],
            },
            animation: ActorAnimationState {
                provider: "prov".to_string(),
                state: AnimationState::Q1 {
                    frame: 0,
                    next_frame_seconds: 0.0,
                },
            },
            prediction: true,
        };
        let profile = Q1MovementProfile {
            fields: profile_fields(),
            edition: quake_contracts::movement::Q1MovementEdition::Classic,
            parameters: Q1MovementParameters {
                gravity: 800.0,
                stop_speed: 100.0,
                max_speed: 320.0,
                spectator_max_speed: 500.0,
                accelerate: 10.0,
                air_accelerate: 1.0,
                water_accelerate: 4.0,
                friction: 5.2,
                water_friction: 4.0,
                entity_gravity: 1.0,
            },
            edge_friction: 2.2,
            no_clip_angle_hack: false,
        };
        let zero = Vec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        };
        quake_contracts::movement::MovementInput::Q1Netquake(Q1MovementInput {
            fields,
            command: Q1UserCommand {
                acknowledged_server_time_seconds: 0.0,
                view_angles: zero,
                forward_move: 0.0,
                side_move: 0.0,
                up_move: 0.0,
                buttons: 0.0,
                impulse: 0.0,
            },
            state: Q1MovementState {
                origin: zero,
                velocity: zero,
                angles: zero,
                old_origin: zero,
                angular_velocity: zero,
                view_angles: zero,
                punch_angles: zero,
                move_type: 0,
                flags: 0,
                ground: TraceHit::None,
                water_level: 0,
                water_type: 0,
                teleport_time_seconds: 0.0,
                water_jump_direction: zero,
                ideal_pitch: 0.0,
                fix_angle: false,
                health: 100,
            },
            profile,
        })
    }

    struct ScriptProvider {
        x: Cell<f32>,
    }

    impl MovementProvider for ScriptProvider {
        fn kind(&self) -> &'static str {
            "q1-netquake"
        }

        fn id(&self) -> &quake_contracts::identity::ProviderId {
            static ID: std::sync::OnceLock<String> = std::sync::OnceLock::new();
            ID.get_or_init(|| "prov".to_string())
        }

        fn move_q1(
            &self,
            _input: &Q1MovementInput,
            _services: &dyn MovementServices,
        ) -> Q1MovementResult {
            let x = self.x.get() + 10.0;
            self.x.set(x);
            let zero = Vec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            };
            let origin = Vec3 { x, y: 0.0, z: 0.0 };
            MovementOutcome::Active {
                fields: quake_contracts::movement::MovementResultFields {
                    actor: actor().id().clone(),
                    command_sequence: 0,
                    bounds: Bounds {
                        min: Vec3 {
                            x: x - 1.0,
                            y: -1.0,
                            z: -1.0,
                        },
                        max: Vec3 {
                            x: x + 1.0,
                            y: 1.0,
                            z: 1.0,
                        },
                    },
                    view_angles: zero,
                    view_height: 0.0,
                    ground: if x >= 30.0 {
                        TraceHit::World { model: 1 }
                    } else {
                        TraceHit::None
                    },
                    water_level: 0,
                    water_type: 0,
                    horizontal_speed: 10.0,
                    contacts: vec![],
                    effects: vec![],
                    arsenal: ArsenalState {
                        provider: "prov".to_string(),
                        active_weapon: None,
                        state: WeaponState::Q1 {
                            frame: 0,
                            attack_finished_seconds: 0.0,
                            source_weapon: 0,
                        },
                        ammo: vec![],
                    },
                    animation: ActorAnimationState {
                        provider: "prov".to_string(),
                        state: AnimationState::Q1 {
                            frame: 0,
                            next_frame_seconds: 0.0,
                        },
                    },
                },
                state: Q1MovementState {
                    origin,
                    velocity: Vec3 {
                        x: 10.0,
                        y: 0.0,
                        z: 0.0,
                    },
                    angles: zero,
                    old_origin: zero,
                    angular_velocity: zero,
                    view_angles: zero,
                    punch_angles: zero,
                    move_type: 0,
                    flags: 0,
                    ground: TraceHit::None,
                    water_level: 0,
                    water_type: 0,
                    teleport_time_seconds: 0.0,
                    water_jump_direction: zero,
                    ideal_pitch: 0.0,
                    fix_angle: false,
                    health: 100,
                },
            }
        }
    }

    struct NullScene;

    impl SceneQueries for NullScene {
        fn trace(&self, _query: &TraceQuery) -> TraceResult {
            panic!("unused");
        }

        fn point_contents(&self, _query: &PointContentsQuery) -> PointContentsResult {
            panic!("unused");
        }

        fn box_leaves(&self, _bounds: &Bounds, _limit: usize) -> LeafQueryResult {
            LeafQueryResult {
                leaves: vec![],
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

    struct NullServices {
        scene: NullScene,
        numeric: quake_contracts::numeric::Binary64Numeric,
    }

    impl MovementServices for NullServices {
        fn input_application(
            &self,
        ) -> Option<&quake_contracts::movement::MovementInputApplication> {
            None
        }

        fn scene(&self) -> &dyn SceneQueries {
            &self.scene
        }

        fn numeric(&self) -> &dyn NumericOperations {
            &self.numeric
        }

        fn touch(
            &self,
            _contact: &MovementTouchContact,
            _state: &MovementState,
        ) -> MovementContinuation {
            MovementContinuation::ActorRemoved
        }

        fn weapon_step(
            &self,
            _input: &WeaponStepInput,
            _state: &MovementState,
        ) -> WeaponStepResult {
            panic!("unused");
        }

        fn animation_step(&self, _input: &AnimationStepInput) -> AnimationStepResult {
            panic!("unused");
        }
    }

    struct Projection {
        provider: ScriptProvider,
        services: NullServices,
    }

    impl BotMovementProjection for Projection {
        fn provider(&self) -> &dyn MovementProvider {
            &self.provider
        }

        fn services(&self) -> &dyn MovementServices {
            &self.services
        }

        fn input(
            &self,
            _previous: Option<&MovementResult>,
            frame: i32,
            _command_move: Vec3,
        ) -> quake_contracts::movement::MovementInput {
            q1_input(frame)
        }

        fn stop(
            &self,
            _previous: Option<&MovementResult>,
            result: &MovementResult,
            frame: i32,
        ) -> BotMovementStop {
            if frame == 3 {
                BotMovementStop {
                    events: 1,
                    origin: Vec3 {
                        x: 99.0,
                        y: 0.0,
                        z: 0.0,
                    },
                    area: Some(5),
                }
            } else {
                let origin = match result {
                    MovementResult::Q1Netquake(MovementOutcome::Active { state, .. }) => {
                        state.origin
                    }
                    _ => unreachable!(),
                };
                BotMovementStop {
                    events: 0,
                    origin,
                    area: None,
                }
            }
        }
    }

    #[test]
    fn projection_matches_oracle() {
        let projection = Projection {
            provider: ScriptProvider { x: Cell::new(0.0) },
            services: NullServices {
                scene: NullScene,
                numeric: quake_contracts::numeric::Binary64Numeric,
            },
        };
        let query = BotMovementPrediction {
            entity_num: 0,
            origin: Vec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            presence: 2,
            on_ground: false,
            velocity: Vec3 {
                x: 10.0,
                y: 0.0,
                z: 0.0,
            },
            command_move: Vec3 {
                x: 1.0,
                y: 0.0,
                z: 0.0,
            },
            command_frames: 2,
            max_frames: 10,
            frame_time: 0.016,
            stop_events: 7,
            stop_area: 0,
            hit_box: None,
            visualize: false,
        };
        let result = project_bot_movement(&query, &projection);
        assert_eq!(result.end.x, 99.0);
        assert_eq!(result.end_area, Some(5));
        assert_eq!(result.velocity.x, 10.0);
        assert_eq!(result.frames, 4);
        assert_eq!(result.stop_event, 1);
        assert_eq!(
            result.trajectory.iter().map(|p| p.x).collect::<Vec<_>>(),
            vec![0.0, 10.0, 20.0, 30.0, 99.0]
        );
        assert!((result.seconds - 0.064).abs() < 1e-9);
        assert!(result.grounded);
        assert_eq!(result.water_level, 0);
        assert!(result.trace.is_none());
        assert_eq!(result.bounds.expect("bounds").min.x, 39.0);
    }
}
