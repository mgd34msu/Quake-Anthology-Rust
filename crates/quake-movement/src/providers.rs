// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2/Q3 provider movement steps.
//! Port of `src/movement/q2/classic.ts` + `src/movement/q3/move.ts`
//! walk/jump subsets.

use quake_contracts::identity::{same_actor, ProviderId};
use quake_contracts::math::{Bounds, Plane, Vec3, Vec4};
use quake_contracts::mod_client_outputs::ModClientMovementMode;
use quake_contracts::movement::{
    MovementContact, MovementEffect, MovementInput, MovementOutcome, MovementProvider,
    MovementResult, MovementResultFields, MovementServices, MovementSourceTrace, MovementState,
    MovementTouchContact, OrderedMovementEffect, Q2MovementInput, Q2MovementResult,
    Q2RereleaseMovementInput, Q2RereleaseMovementPresentation, Q2RereleaseMovementResult,
};
use quake_contracts::protocol::{Q2MovementState, Q2RereleaseMovementState, UserCommand};
use quake_contracts::scene::BspPlane;
use quake_contracts::scene_trace::{
    LeafContentsKind, PointContentsQuery, PointContentsResult, Q2SurfaceInfo, QueryTarget,
    TraceContact, TraceFields, TraceHit, TracePolicy, TraceQuery, TraceResult, TraceShape,
};
use quake_contracts::time::SourceTime;
use quake_contracts::world::TouchSurface;
use quake_core::math::normalize3_or_zero;

use crate::constants::PhysicsPreset;
use crate::step::{air_step, apply_gravity, Q1_MOVE_WALK};
use crate::sweep_body::{
    sweep_body, sweep_body_paired, BodyTrace, CollisionPolicy, PairedResponse, SweepStop,
};
use crate::walk::{accelerate, friction, water_move};

use crate::client_outputs::{client_movement_mode, client_movement_type, client_stance_command};
use crate::q2_classic::ClassicMove;
use crate::q2_dimensions::Q2_PLAYER_BOUNDS;
use crate::q2_masks::{MASK_CLASSIC_PLAYERSOLID, MASK_DEADSOLID, PMF_DUCKED};
use crate::q2_math::{Edition, MovementMath};
use crate::q2_rerelease::RereleaseMovementContext;
use crate::q2_rerelease_driver::RereleaseMove;
use crate::q2_types::{
    plane as q2_plane, ClassicCommand, ClassicPmove, ClassicPmoveState, CplaneT, CsurfaceT,
    KexPmTypeT, KexPmoveCmd, KexPmoveState, KexPmoveT, MovementEntity, PmConfigT, PmTypeT, TraceT,
    Vec3 as Q2Vec3,
};

/// Q2 swept step: `sweepQ2Body` with the Q2 collision policy.
pub fn q2_swept_step(
    origin: &mut Vec3,
    velocity: &mut Vec3,
    frame_seconds: f32,
    trace: &mut dyn FnMut(Vec3, Vec3) -> BodyTrace,
) -> SweepStop {
    sweep_body(
        origin,
        velocity,
        frame_seconds,
        &CollisionPolicy::q2(),
        false,
        trace,
    )
}

/// Q3 swept step: `slideMove` gravity branch + paired sweep with the
/// Q3 policy (`q3/slide-move.ts`). When `gravity != 0.0`, sweeps at
/// half gravity with the paired plane response (seeds: ground normal,
/// then normalized velocity), restoring the tracked end velocity on
/// completion. Returns `(stop, max_impact_speed, bumped)`.
pub fn q3_swept_step(
    origin: &mut Vec3,
    velocity: &mut Vec3,
    gravity: f32,
    frame_seconds: f32,
    ground_normal: Option<Vec3>,
    trace: &mut dyn FnMut(Vec3, Vec3) -> BodyTrace,
) -> (SweepStop, f32, bool) {
    let apply_gravity = gravity != 0.0;
    let mut end_velocity = *velocity;
    if apply_gravity {
        let end_vz = velocity.z - gravity * frame_seconds;
        end_velocity.z = end_vz;
        velocity.z = (velocity.z + end_vz) * 0.5;
        if let Some(gn) = ground_normal {
            let clipped = crate::q3_slide_kernels::q3_clip_velocity(
                [velocity.x as f64, velocity.y as f64, velocity.z as f64],
                [gn.x as f64, gn.y as f64, gn.z as f64],
                crate::q3_slide_kernels::Q3_OVERBOUNCE as f64,
            );
            *velocity = Vec3 {
                x: clipped[0] as f32,
                y: clipped[1] as f32,
                z: clipped[2] as f32,
            };
        }
    }
    let mut seeds = Vec::new();
    if let Some(gn) = ground_normal {
        seeds.push(gn);
    }
    seeds.push(normalize3_or_zero(*velocity));
    let paired = PairedResponse {
        seeds,
        enter_threshold: 0.1,
        end_velocity,
        duplicate_threshold: Some(0.99),
    };
    let mut impact = 0.0;
    let (stop, bumped) = sweep_body_paired(
        origin,
        velocity,
        &mut end_velocity,
        frame_seconds,
        &paired,
        &CollisionPolicy::q3(),
        false,
        &mut impact,
        trace,
    );
    if apply_gravity && stop == SweepStop::Complete {
        *velocity = end_velocity;
    }
    (stop, impact, bumped)
}

/// Q3 step-up: `stepSlideMove` in `q3/slide-move.ts`.
/// After a blocking slide, tries to rise up to 18 units and drop back,
/// accepting the result when lower ground exists. Returns
/// `(stepped, delta_z)`; the caller maps `delta_z` to step sounds.
pub fn q3_step_slide(
    origin: &mut Vec3,
    velocity: &mut Vec3,
    gravity: f32,
    frame_seconds: f32,
    trace: &mut dyn FnMut(Vec3, Vec3) -> BodyTrace,
) -> (bool, f32) {
    let start_origin = *origin;
    let start_velocity = *velocity;
    if !q3_swept_step(origin, velocity, gravity, frame_seconds, None, trace).2 {
        return (false, 0.0);
    }
    let down = Vec3 {
        x: start_origin.x,
        y: start_origin.y,
        z: start_origin.z - 18.0,
    };
    let ground = trace(start_origin, down);
    if velocity.z > 0.0 && (ground.fraction == 1.0 || ground.normal.z < 0.7) {
        return (false, 0.0);
    }
    let up = Vec3 {
        x: start_origin.x,
        y: start_origin.y,
        z: start_origin.z + 18.0,
    };
    let raised = trace(start_origin, up);
    if raised.all_solid {
        return (false, 0.0);
    }
    let step_size = raised.end.z - start_origin.z;
    *origin = raised.end;
    *velocity = start_velocity;
    q3_swept_step(origin, velocity, gravity, frame_seconds, None, trace);
    let dropped_target = Vec3 {
        x: origin.x,
        y: origin.y,
        z: origin.z - step_size,
    };
    let dropped = trace(*origin, dropped_target);
    if !dropped.all_solid {
        *origin = dropped.end;
    }
    if dropped.fraction < 1.0 {
        let clipped = crate::q3_slide_kernels::q3_clip_velocity(
            [velocity.x as f64, velocity.y as f64, velocity.z as f64],
            [
                dropped.normal.x as f64,
                dropped.normal.y as f64,
                dropped.normal.z as f64,
            ],
            crate::q3_slide_kernels::Q3_OVERBOUNCE as f64,
        );
        *velocity = Vec3 {
            x: clipped[0] as f32,
            y: clipped[1] as f32,
            z: clipped[2] as f32,
        };
    }
    let delta = origin.z - start_origin.z;
    if delta > 2.0 {
        (true, delta)
    } else {
        (false, 0.0)
    }
}

/// Q2 classic walk: friction + accelerate on ground, air accelerate.
pub fn q2_walk_step(
    velocity: Vec3,
    wish_dir: Vec3,
    wish_speed: f32,
    preset: &PhysicsPreset,
    frame_seconds: f32,
    on_ground: bool,
) -> Vec3 {
    if on_ground {
        let after_friction = friction(velocity, preset, frame_seconds, 1.0);
        accelerate(
            after_friction,
            wish_dir,
            wish_speed,
            preset,
            frame_seconds,
            false,
        )
    } else {
        accelerate(velocity, wish_dir, wish_speed, preset, frame_seconds, true)
    }
}

/// Q3 walk: same kernel with the Q3 preset (higher air accelerate).
pub fn q3_walk_step(
    velocity: Vec3,
    wish_dir: Vec3,
    wish_speed: f32,
    preset: &PhysicsPreset,
    frame_seconds: f32,
    on_ground: bool,
) -> Vec3 {
    if on_ground {
        let after_friction = friction(velocity, preset, frame_seconds, 1.0);
        accelerate(
            after_friction,
            wish_dir,
            wish_speed,
            preset,
            frame_seconds,
            false,
        )
    } else {
        accelerate(velocity, wish_dir, wish_speed, preset, frame_seconds, true)
    }
}

/// Water branch used by all three families.
pub fn water_step(
    velocity: Vec3,
    wish_dir: Vec3,
    wish_speed: f32,
    preset: &PhysicsPreset,
    frame_seconds: f32,
) -> Vec3 {
    water_move(velocity, wish_dir, wish_speed, preset, frame_seconds)
}

/// Full Q1 step: air/water choice + gravity.
pub fn q1_step(
    velocity: Vec3,
    wish: Vec3,
    wish_speed: f32,
    preset: &PhysicsPreset,
    frame_seconds: f32,
    on_ground: bool,
    in_water: bool,
) -> Vec3 {
    let stepped = if in_water {
        let len = (wish.x * wish.x + wish.y * wish.y + wish.z * wish.z).sqrt();
        let dir = if len > 0.0 {
            Vec3 {
                x: wish.x / len,
                y: wish.y / len,
                z: wish.z / len,
            }
        } else {
            Vec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            }
        };
        water_step(velocity, dir, wish_speed, preset, frame_seconds)
    } else {
        air_step(
            velocity,
            wish,
            wish_speed,
            preset,
            frame_seconds,
            on_ground,
            Q1_MOVE_WALK,
        )
    };
    apply_gravity(stepped, preset, frame_seconds)
}

// ---------------------------------------------------------------------------
// Q2 provider layer (src/movement/q2/index.ts provider factories).
// ---------------------------------------------------------------------------

fn q2_command_duration(milliseconds: f64) -> Result<i32, String> {
    if !milliseconds.is_finite()
        || milliseconds != milliseconds.trunc()
        || !(0.0..=255.0).contains(&milliseconds)
    {
        return Err("Quake II usercmd duration must fit its source byte".to_string());
    }
    Ok(milliseconds as i32)
}

fn body_bounds_from_shape(shape: &TraceShape) -> Bounds {
    match shape {
        TraceShape::Point => Bounds {
            min: Vec3::default(),
            max: Vec3::default(),
        },
        TraceShape::Box { bounds } => *bounds,
        TraceShape::Capsule { bounds } => *bounds,
    }
}

fn bounds_to_mins_max(bounds: Bounds) -> (Q2Vec3, Q2Vec3) {
    (
        [
            bounds.min.x as f64,
            bounds.min.y as f64,
            bounds.min.z as f64,
        ],
        [
            bounds.max.x as f64,
            bounds.max.y as f64,
            bounds.max.z as f64,
        ],
    )
}

fn q2vec_to_vec3(value: Q2Vec3) -> Vec3 {
    Vec3 {
        x: value[0] as f32,
        y: value[1] as f32,
        z: value[2] as f32,
    }
}

fn vec3_to_q2vec(value: Vec3) -> Q2Vec3 {
    [value.x as f64, value.y as f64, value.z as f64]
}

fn bsp_to_cplane(value: &BspPlane) -> CplaneT {
    CplaneT {
        normal: [
            value.plane.normal.x as f64,
            value.plane.normal.y as f64,
            value.plane.normal.z as f64,
        ],
        dist: value.plane.distance as f64,
        kind: value.plane_type,
        signbits: value.signbits,
    }
}

fn cplane_to_bsp(value: &CplaneT) -> BspPlane {
    BspPlane {
        plane: Plane {
            normal: Vec3 {
                x: value.normal[0] as f32,
                y: value.normal[1] as f32,
                z: value.normal[2] as f32,
            },
            distance: value.dist as f32,
        },
        plane_type: value.kind,
        signbits: value.signbits,
    }
}

fn csurface_to_q2(value: &CsurfaceT) -> Q2SurfaceInfo {
    Q2SurfaceInfo {
        name: value.name.clone(),
        flags: value.flags,
        value: value.value,
        material: value.material.clone(),
    }
}

fn q2_to_csurface(value: &Q2SurfaceInfo) -> CsurfaceT {
    CsurfaceT {
        name: value.name.clone(),
        flags: value.flags,
        value: value.value,
        material: value.material.clone(),
    }
}

fn mode_str(mode: ModClientMovementMode) -> &'static str {
    match mode {
        ModClientMovementMode::Normal => "normal",
        ModClientMovementMode::Noclip => "noclip",
        ModClientMovementMode::Freeze => "freeze",
    }
}

fn classic_pm_type(value: i32) -> Result<PmTypeT, String> {
    match value {
        0 => Ok(PmTypeT::Normal),
        1 => Ok(PmTypeT::Spectator),
        2 => Ok(PmTypeT::Dead),
        3 => Ok(PmTypeT::Gib),
        4 => Ok(PmTypeT::Freeze),
        _ => Err(format!("unknown Q2 classic pm type: {value}")),
    }
}

fn kex_pm_type(value: i32) -> Result<KexPmTypeT, String> {
    match value {
        0 => Ok(KexPmTypeT::Normal),
        1 => Ok(KexPmTypeT::Grapple),
        2 => Ok(KexPmTypeT::Noclip),
        3 => Ok(KexPmTypeT::Spectator),
        4 => Ok(KexPmTypeT::Dead),
        5 => Ok(KexPmTypeT::Gib),
        6 => Ok(KexPmTypeT::Freeze),
        _ => Err(format!("unknown Q2 rerelease pm type: {value}")),
    }
}

fn q2_trace_shape(input_shape: &TraceShape, mins: Q2Vec3, maxs: Q2Vec3) -> TraceShape {
    let bounds = Bounds {
        min: q2vec_to_vec3(mins),
        max: q2vec_to_vec3(maxs),
    };
    match input_shape {
        TraceShape::Point => TraceShape::Point,
        TraceShape::Box { .. } => TraceShape::Box { bounds },
        TraceShape::Capsule { .. } => TraceShape::Capsule { bounds },
    }
}

fn trace_t_from_result(result: TraceResult) -> TraceT {
    let source = result.clone();
    let TraceResult::Q2 {
        fields,
        contents,
        surface,
        source_plane,
        secondary,
    } = result
    else {
        panic!("SceneQueries must return Q2 trace fields for a Q2 query policy");
    };
    let (plane2, surface2) = match &secondary {
        None => (q2_plane(), None),
        Some((plane, surface)) => (bsp_to_cplane(plane), surface.as_ref().map(q2_to_csurface)),
    };
    let ent = match &fields.hit {
        TraceHit::None => None,
        hit => Some(hit.clone()),
    };
    TraceT {
        all_solid: fields.all_solid,
        start_solid: fields.start_solid,
        fraction: fields.fraction as f64,
        end_pos: vec3_to_q2vec(fields.end),
        plane: bsp_to_cplane(&source_plane),
        surface: surface.as_ref().map(q2_to_csurface),
        contents,
        ent,
        plane2,
        surface2,
        source,
    }
}

fn contact_trace(trace: &TraceT) -> TraceResult {
    let TraceResult::Q2 {
        fields,
        contents,
        secondary,
        ..
    } = &trace.source
    else {
        panic!("Q2 movement received a foreign trace representation");
    };
    let bsp = cplane_to_bsp(&trace.plane);
    let surface = trace.surface.as_ref().map(csurface_to_q2);
    let contact = match &fields.contact {
        TraceContact::None => TraceContact::None,
        TraceContact::Plane { .. } => TraceContact::Plane {
            plane: Plane {
                normal: bsp.plane.normal,
                distance: bsp.plane.distance,
            },
        },
    };
    TraceResult::Q2 {
        fields: TraceFields {
            fraction: fields.fraction,
            end: fields.end,
            start_solid: fields.start_solid,
            all_solid: fields.all_solid,
            contact,
            hit: fields.hit.clone(),
        },
        contents: *contents,
        surface,
        source_plane: bsp,
        secondary: secondary.clone(),
    }
}

fn movement_contacts(traces: &[TraceT]) -> Vec<MovementContact> {
    let mut contacts = Vec::new();
    let mut seen: Vec<TraceHit> = Vec::new();
    for trace in traces {
        let Some(ent) = trace.ent.clone() else {
            continue;
        };
        if matches!(ent, TraceHit::None) {
            continue;
        }
        if seen.contains(&ent) {
            continue;
        }
        seen.push(ent.clone());
        contacts.push(MovementContact {
            target: ent,
            trace: contact_trace(trace),
            substep: 0,
        });
    }
    contacts
}

fn actor_removed_classic(
    input: &Q2MovementInput,
    effects: Vec<OrderedMovementEffect>,
) -> Q2MovementResult {
    MovementOutcome::ActorRemoved {
        actor: input.fields.actor.id().clone(),
        command_sequence: input.fields.command_sequence,
        effects,
    }
}

fn actor_removed_rerelease(
    input: &Q2RereleaseMovementInput,
    effects: Vec<OrderedMovementEffect>,
) -> Q2RereleaseMovementResult {
    Q2RereleaseMovementResult::ActorRemoved {
        actor: input.fields.actor.id().clone(),
        command_sequence: input.fields.command_sequence,
        effects,
    }
}

fn make_classic_trace<'a>(
    services: &'a dyn MovementServices,
    actor: quake_contracts::identity::ActorId,
    input_shape: TraceShape,
    leaf: LeafContentsKind,
    mask: i32,
) -> Box<dyn FnMut(Q2Vec3, Q2Vec3, Q2Vec3, Q2Vec3) -> TraceT + 'a> {
    let scene = services.scene();
    Box::new(
        move |start: Q2Vec3, mins: Q2Vec3, maxs: Q2Vec3, end: Q2Vec3| -> TraceT {
            let query = TraceQuery {
                start: q2vec_to_vec3(start),
                end: q2vec_to_vec3(end),
                shape: q2_trace_shape(&input_shape, mins, maxs),
                target: QueryTarget::World,
                policy: TracePolicy::Q2 {
                    contents_mask: mask,
                    leaf_contents: leaf,
                },
                pass_actor: Some(actor.clone()),
            };
            trace_t_from_result(scene.trace(&query))
        },
    )
}

fn make_classic_pointcontents<'a>(
    services: &'a dyn MovementServices,
    actor: quake_contracts::identity::ActorId,
    leaf: LeafContentsKind,
) -> Box<dyn Fn(Q2Vec3) -> i32 + 'a> {
    let scene = services.scene();
    Box::new(move |point: Q2Vec3| -> i32 {
        let query = PointContentsQuery {
            point: q2vec_to_vec3(point),
            target: QueryTarget::World,
            policy: TracePolicy::Q2 {
                contents_mask: -1,
                leaf_contents: leaf,
            },
            pass_actor: Some(actor.clone()),
        };
        match scene.point_contents(&query) {
            PointContentsResult::Q2 { stored, merged } => {
                if leaf == LeafContentsKind::Stored {
                    stored
                } else {
                    merged
                }
            }
            _ => panic!("SceneQueries must return Q2 contents for a Q2 query policy"),
        }
    })
}

fn move_q2_classic_physics(
    input: &Q2MovementInput,
    services: &dyn MovementServices,
) -> Result<Q2MovementResult, String> {
    let outputs = input.fields.environment.client_outputs.as_ref();
    let health_f64 = input.fields.environment.health as f64;
    let mode = client_movement_mode(outputs, health_f64);
    let stance = outputs.and_then(|output| output.stance);
    let stamped = client_stance_command(&UserCommand::Q2Classic(input.command.clone()), stance)?;
    let UserCommand::Q2Classic(command) = stamped else {
        return Err("Client output changed movement dialect".to_string());
    };
    let msec = q2_command_duration(command.milliseconds)?;
    let numeric = services.numeric();
    let math = MovementMath::new(numeric, Edition::Classic);
    let pose = &input.fields.environment.pose;
    let body = if let Some(pose) = pose {
        pose.bounds
    } else {
        body_bounds_from_shape(&input.fields.shape)
    };
    let (mins, maxs) = bounds_to_mins_max(body);
    let trace_mask = if !input.fields.prediction && input.fields.environment.health <= 0 {
        MASK_DEADSOLID
    } else {
        MASK_CLASSIC_PLAYERSOLID
    };
    let pm_type = if pose.is_some() {
        PmTypeT::Freeze
    } else if let Some(mode) = mode {
        classic_pm_type(client_movement_type("q2-classic", mode_str(mode)))?
    } else {
        classic_pm_type(input.state.state_type)?
    };
    let trace = make_classic_trace(
        services,
        input.fields.actor.id().clone(),
        input.fields.shape.clone(),
        LeafContentsKind::Stored,
        trace_mask,
    );
    let pointcontents = make_classic_pointcontents(
        services,
        input.fields.actor.id().clone(),
        LeafContentsKind::Stored,
    );
    let body_bounds = match (pose, outputs.and_then(|output| output.body_bounds)) {
        (None, Some(bounds)) => Some(bounds),
        _ => None,
    };
    let pm = ClassicPmove {
        state: ClassicPmoveState {
            pm_type,
            origin: [
                input.state.origin_eighths[0] as f64,
                input.state.origin_eighths[1] as f64,
                input.state.origin_eighths[2] as f64,
            ],
            velocity: if pose.is_some() {
                [0.0, 0.0, 0.0]
            } else {
                [
                    input.state.velocity_eighths[0] as f64,
                    input.state.velocity_eighths[1] as f64,
                    input.state.velocity_eighths[2] as f64,
                ]
            },
            pm_flags: input.state.flags,
            pm_time: input.state.time_eight_milliseconds,
            gravity: input.state.gravity,
            delta_angles: [
                input.state.delta_angle_shorts[0] as f64,
                input.state.delta_angle_shorts[1] as f64,
                input.state.delta_angle_shorts[2] as f64,
            ],
        },
        cmd: ClassicCommand {
            msec,
            angles: [
                command.angle_shorts[0] as f64,
                command.angle_shorts[1] as f64,
                command.angle_shorts[2] as f64,
            ],
            forward_move: command.forward_move,
            side_move: command.side_move,
            up_move: command.up_move,
            buttons: command.buttons as i32,
            impulse: command.impulse as i32,
            light_level: command.light_level as i32,
        },
        snapinitial: input.profile.snap_initial,
        num_touch: 0,
        touch_ents: Vec::new(),
        touch_traces: Vec::new(),
        viewangles: math.vec3(0.0, 0.0, 0.0),
        viewheight: 0.0,
        mins,
        maxs,
        ground_entity: None,
        water_type: 0,
        water_level: 0,
        character_bounds: body,
        body_bounds,
        previous_bounds: Some(input.fields.current_bounds.unwrap_or(body)),
        trace,
        pointcontents,
    };
    let flight = input.fields.environment.flight && input.fields.environment.health > 0;
    let multiplier = input.fields.environment.speed_multiplier.unwrap_or(1.0) as f64;
    let mut out = ClassicMove::run(
        pm,
        math,
        input.profile.air_accelerate as f64,
        input.profile.strafejump_hack.unwrap_or(false),
        flight,
        multiplier,
    );
    if let Some(pose) = pose {
        out.state.pm_type = classic_pm_type(input.state.state_type)?;
        out.viewheight = pose.view_height as f64;
        if pose.crouched {
            out.state.pm_flags |= PMF_DUCKED;
        } else {
            out.state.pm_flags &= !PMF_DUCKED;
        }
    }
    let state = Q2MovementState {
        state_type: if mode.is_some() {
            input.state.state_type
        } else {
            out.state.pm_type as i32
        },
        origin_eighths: [
            out.state.origin[0] as i32,
            out.state.origin[1] as i32,
            out.state.origin[2] as i32,
        ],
        velocity_eighths: [
            out.state.velocity[0] as i32,
            out.state.velocity[1] as i32,
            out.state.velocity[2] as i32,
        ],
        flags: out.state.pm_flags,
        time_eight_milliseconds: out.state.pm_time,
        gravity: out.state.gravity,
        delta_angle_shorts: [
            out.state.delta_angles[0] as i32,
            out.state.delta_angles[1] as i32,
            out.state.delta_angles[2] as i32,
        ],
    };
    let touches: Vec<TraceT> = out
        .touch_traces
        .iter()
        .take(out.num_touch)
        .cloned()
        .collect();
    let contacts = movement_contacts(&touches);
    let vx = out.state.velocity[0] / 8.0;
    let vy = out.state.velocity[1] / 8.0;
    let horizontal =
        numeric.square_root(numeric.add(numeric.multiply(vx, vx), numeric.multiply(vy, vy)));
    let fields = MovementResultFields {
        actor: input.fields.actor.id().clone(),
        command_sequence: input.fields.command_sequence,
        bounds: Bounds {
            min: q2vec_to_vec3(out.mins),
            max: q2vec_to_vec3(out.maxs),
        },
        view_angles: q2vec_to_vec3(out.viewangles),
        view_height: out.viewheight as f32,
        ground: out.ground_entity.clone().unwrap_or(TraceHit::None),
        water_level: out.water_level,
        water_type: out.water_type,
        horizontal_speed: horizontal as f32,
        contacts,
        effects: Vec::new(),
        arsenal: input.fields.arsenal.clone(),
        animation: input.fields.animation.clone(),
    };
    Ok(MovementOutcome::Active { fields, state })
}

fn make_rerelease_trace<'a>(
    services: &'a dyn MovementServices,
    actor: quake_contracts::identity::ActorId,
    input_shape: TraceShape,
    leaf: LeafContentsKind,
) -> (
    Box<dyn FnMut(Q2Vec3, Q2Vec3, Q2Vec3, Q2Vec3, Option<MovementEntity>, i32) -> TraceT + 'a>,
    Box<dyn FnMut(Q2Vec3, Q2Vec3, Q2Vec3, Q2Vec3, i32) -> TraceT + 'a>,
) {
    // Host wiring of `src/movement/q2/index.ts`: the trace closure forwards
    // the per-call mask to `scene.trace`; the clip closure adds the
    // world-only flag (model-0 target).
    let scene = services.scene();
    let trace_actor = actor.clone();
    let trace_shape = input_shape.clone();
    let trace = Box::new(
        move |start: Q2Vec3,
              mins: Q2Vec3,
              maxs: Q2Vec3,
              end: Q2Vec3,
              pass: Option<MovementEntity>,
              mask: i32|
              -> TraceT {
            let pass_actor = match &pass {
                Some(TraceHit::Actor { actor: passed }) => passed.clone(),
                _ => trace_actor.clone(),
            };
            let query = TraceQuery {
                start: q2vec_to_vec3(start),
                end: q2vec_to_vec3(end),
                shape: q2_trace_shape(&trace_shape, mins, maxs),
                target: QueryTarget::World,
                policy: TracePolicy::Q2 {
                    contents_mask: mask,
                    leaf_contents: leaf,
                },
                pass_actor: Some(pass_actor),
            };
            trace_t_from_result(scene.trace(&query))
        },
    );
    let clip = Box::new(
        move |start: Q2Vec3, mins: Q2Vec3, maxs: Q2Vec3, end: Q2Vec3, mask: i32| -> TraceT {
            let query = TraceQuery {
                start: q2vec_to_vec3(start),
                end: q2vec_to_vec3(end),
                shape: q2_trace_shape(&input_shape, mins, maxs),
                target: QueryTarget::Model {
                    model: 0,
                    origin: Vec3 {
                        x: 0.0,
                        y: 0.0,
                        z: 0.0,
                    },
                    angles: Vec3 {
                        x: 0.0,
                        y: 0.0,
                        z: 0.0,
                    },
                },
                policy: TracePolicy::Q2 {
                    contents_mask: mask,
                    leaf_contents: leaf,
                },
                pass_actor: Some(actor.clone()),
            };
            trace_t_from_result(scene.trace(&query))
        },
    );
    (trace, clip)
}

fn make_rerelease_pointcontents<'a>(
    services: &'a dyn MovementServices,
    actor: quake_contracts::identity::ActorId,
    leaf: LeafContentsKind,
) -> Box<dyn Fn(Q2Vec3) -> i32 + 'a> {
    let scene = services.scene();
    Box::new(move |point: Q2Vec3| -> i32 {
        let query = PointContentsQuery {
            point: q2vec_to_vec3(point),
            target: QueryTarget::World,
            policy: TracePolicy::Q2 {
                contents_mask: -1,
                leaf_contents: leaf,
            },
            pass_actor: Some(actor.clone()),
        };
        match scene.point_contents(&query) {
            PointContentsResult::Q2 { stored, merged } => {
                if leaf == LeafContentsKind::Stored {
                    stored
                } else {
                    merged
                }
            }
            _ => panic!("SceneQueries must return Q2 contents for a Q2 query policy"),
        }
    })
}

fn move_q2_rerelease_physics(
    input: &Q2RereleaseMovementInput,
    services: &dyn MovementServices,
    context: &mut RereleaseMovementContext,
) -> Result<Q2RereleaseMovementResult, String> {
    let outputs = input.fields.environment.client_outputs.as_ref();
    let health_f64 = input.fields.environment.health as f64;
    let mode = client_movement_mode(outputs, health_f64);
    let stance = outputs.and_then(|output| output.stance);
    let stamped = client_stance_command(&UserCommand::Q2Rerelease(input.command.clone()), stance)?;
    let UserCommand::Q2Rerelease(command) = stamped else {
        return Err("Client output changed movement dialect".to_string());
    };
    let msec = q2_command_duration(command.milliseconds)?;
    let numeric = services.numeric();
    let math = MovementMath::new(numeric, Edition::Rerelease);
    let pose = &input.fields.environment.pose;
    let body = if let Some(pose) = pose {
        pose.bounds
    } else {
        body_bounds_from_shape(&input.fields.shape)
    };
    let (mins, maxs) = bounds_to_mins_max(body);
    let pm_type = if pose.is_some() {
        KexPmTypeT::Freeze
    } else if let Some(mode) = mode {
        kex_pm_type(client_movement_type("q2-rerelease", mode_str(mode)))?
    } else {
        kex_pm_type(input.state.state_type)?
    };
    let (trace, clip) = make_rerelease_trace(
        services,
        input.fields.actor.id().clone(),
        input.fields.shape.clone(),
        LeafContentsKind::Merged,
    );
    let pointcontents = make_rerelease_pointcontents(
        services,
        input.fields.actor.id().clone(),
        LeafContentsKind::Merged,
    );
    let body_bounds = match (pose, outputs.and_then(|output| output.body_bounds)) {
        (None, Some(bounds)) => Some(bounds),
        _ => None,
    };
    let pm = KexPmoveT {
        state: KexPmoveState {
            pm_type,
            origin: vec3_to_q2vec(input.state.origin),
            velocity: if pose.is_some() {
                [0.0, 0.0, 0.0]
            } else {
                vec3_to_q2vec(input.state.velocity)
            },
            pm_flags: input.state.flags,
            pm_time: input.state.time_milliseconds,
            gravity: input.state.gravity,
            delta_angles: vec3_to_q2vec(input.state.delta_angles),
            viewheight: input.state.view_height,
        },
        cmd: KexPmoveCmd {
            msec,
            angles: vec3_to_q2vec(command.angles),
            forwardmove: command.forward_move,
            sidemove: command.side_move,
            buttons: command.buttons as i32,
            server_frame: command.server_frame as i32,
        },
        snapinitial: input.snap_initial,
        touch: crate::q2_types::TouchListT::default(),
        viewangles: math.vec3(0.0, 0.0, 0.0),
        mins,
        maxs,
        groundentity: None,
        groundplane: q2_plane(),
        watertype: 0,
        waterlevel: 0,
        player: Some(TraceHit::Actor {
            actor: input.fields.actor.id().clone(),
        }),
        viewoffset: vec3_to_q2vec(input.view_offset),
        screen_blend: [0.0, 0.0, 0.0, 0.0],
        rdflags: 0,
        jump_sound: false,
        step_clip: false,
        impact_delta: 0.0,
        character_bounds: body,
        body_bounds,
        previous_bounds: Some(input.fields.current_bounds.unwrap_or(body)),
        trace,
        clip,
        pointcontents,
    };
    let flight = input.fields.environment.flight && input.fields.environment.health > 0;
    let multiplier = input.fields.environment.speed_multiplier.unwrap_or(1.0) as f64;
    let config = PmConfigT {
        airaccel: input.profile.air_accelerate as f64,
        n64_physics: input.profile.n64_physics,
    };
    let (mut out, returned) =
        RereleaseMove::run(pm, math, config, context.clone(), flight, multiplier);
    *context = returned;
    if let Some(pose) = pose {
        out.state.pm_type = kex_pm_type(input.state.state_type)?;
        out.state.viewheight = pose.view_height as f64;
        if pose.crouched {
            out.state.pm_flags |= PMF_DUCKED;
        } else {
            out.state.pm_flags &= !PMF_DUCKED;
        }
    }
    let state = Q2RereleaseMovementState {
        state_type: if mode.is_some() {
            input.state.state_type
        } else {
            out.state.pm_type as i32
        },
        origin: q2vec_to_vec3(out.state.origin),
        velocity: q2vec_to_vec3(out.state.velocity),
        flags: out.state.pm_flags,
        time_milliseconds: out.state.pm_time,
        gravity: out.state.gravity,
        delta_angles: q2vec_to_vec3(out.state.delta_angles),
        view_height: out.state.viewheight,
    };
    let presentation = Q2RereleaseMovementPresentation {
        screen_blend: Vec4 {
            x: out.screen_blend[0] as f32,
            y: out.screen_blend[1] as f32,
            z: out.screen_blend[2] as f32,
            w: out.screen_blend[3] as f32,
        },
        render_flags: out.rdflags,
        jump_sound: out.jump_sound,
        step_clip: out.step_clip,
        impact_delta: out.impact_delta as f32,
    };
    let touches: Vec<TraceT> = out
        .touch
        .traces
        .iter()
        .take(out.touch.num)
        .cloned()
        .collect();
    let contacts = movement_contacts(&touches);
    let vx = out.state.velocity[0];
    let vy = out.state.velocity[1];
    let horizontal =
        numeric.square_root(numeric.add(numeric.multiply(vx, vx), numeric.multiply(vy, vy)));
    let fields = MovementResultFields {
        actor: input.fields.actor.id().clone(),
        command_sequence: input.fields.command_sequence,
        bounds: Bounds {
            min: q2vec_to_vec3(out.mins),
            max: q2vec_to_vec3(out.maxs),
        },
        view_angles: q2vec_to_vec3(out.viewangles),
        view_height: out.state.viewheight as f32,
        ground: out.groundentity.clone().unwrap_or(TraceHit::None),
        water_level: out.waterlevel,
        water_type: out.watertype,
        horizontal_speed: horizontal as f32,
        contacts,
        effects: Vec::new(),
        arsenal: input.fields.arsenal.clone(),
        animation: input.fields.animation.clone(),
    };
    Ok(Q2RereleaseMovementResult::Active {
        fields,
        state,
        presentation,
    })
}

/// `moveQ2Classic` in `src/movement/q2/index.ts`.
pub fn move_q2_classic(
    input: &Q2MovementInput,
    services: &dyn MovementServices,
) -> Result<Q2MovementResult, String> {
    let application = if input.fields.prediction {
        None
    } else {
        services.input_application()
    };
    let Some(application) = application else {
        return move_q2_classic_physics(input, services);
    };
    let begin_state = MovementState::Q2Classic(input.state.clone());
    let begin_command = UserCommand::Q2Classic(input.command.clone());
    let mut frame = input.fields.frame.clone();
    frame.elapsed = SourceTime::Milliseconds(input.command.milliseconds);
    let result: Q2MovementResult = match (application.begin)(begin_command, &frame, &begin_state) {
        quake_contracts::movement::MovementInputContinuation::ActorRemoved => {
            actor_removed_classic(input, Vec::new())
        }
        quake_contracts::movement::MovementInputContinuation::Continue { state, command } => {
            let MovementState::Q2Classic(next_state) = state else {
                return Err("Input callback changed Quake II movement family".to_string());
            };
            let UserCommand::Q2Classic(next_command) = command else {
                return Err("Input callback changed Quake II movement family".to_string());
            };
            let mut current = input.clone();
            current.state = next_state;
            current.command = next_command;
            match move_q2_classic_physics(&current, services) {
                Ok(result) => result,
                Err(error) => {
                    let _ = (application.end)(
                        &MovementState::Q2Classic(input.state.clone()),
                        true,
                        None,
                    );
                    return Err(error);
                }
            }
        }
    };
    let is_removed = matches!(result, MovementOutcome::ActorRemoved { .. });
    let (end_state, posture) = match &result {
        MovementOutcome::Active { fields, state } => (
            MovementState::Q2Classic(state.clone()),
            Some((fields.bounds, fields.view_height)),
        ),
        MovementOutcome::ActorRemoved { .. } => {
            (MovementState::Q2Classic(input.state.clone()), None)
        }
    };
    let after = (application.end)(&end_state, false, posture);
    if matches!(
        after,
        quake_contracts::movement::MovementContinuation::ActorRemoved
    ) || is_removed
    {
        let effects = match result {
            MovementOutcome::Active { fields, .. } => fields.effects,
            MovementOutcome::ActorRemoved { effects, .. } => effects,
        };
        return Ok(actor_removed_classic(input, effects));
    }
    let quake_contracts::movement::MovementContinuation::Continue { state: after_state } = after
    else {
        return Err("Input callback changed Quake II movement family".to_string());
    };
    let MovementState::Q2Classic(after_inner) = after_state else {
        return Err("Input callback changed Quake II movement family".to_string());
    };
    match result {
        MovementOutcome::Active { fields, .. } => Ok(MovementOutcome::Active {
            fields,
            state: after_inner,
        }),
        MovementOutcome::ActorRemoved { effects, .. } => Ok(actor_removed_classic(input, effects)),
    }
}

/// `moveQ2Rerelease` in `src/movement/q2/index.ts`.
pub fn move_q2_rerelease(
    input: &Q2RereleaseMovementInput,
    services: &dyn MovementServices,
    context: &mut RereleaseMovementContext,
) -> Result<Q2RereleaseMovementResult, String> {
    let application = if input.fields.prediction {
        None
    } else {
        services.input_application()
    };
    let Some(application) = application else {
        return move_q2_rerelease_physics(input, services, context);
    };
    let begin_state = MovementState::Q2Rerelease(input.state.clone());
    let begin_command = UserCommand::Q2Rerelease(input.command.clone());
    let mut frame = input.fields.frame.clone();
    frame.elapsed = SourceTime::Milliseconds(input.command.milliseconds);
    let result: Q2RereleaseMovementResult =
        match (application.begin)(begin_command, &frame, &begin_state) {
            quake_contracts::movement::MovementInputContinuation::ActorRemoved => {
                actor_removed_rerelease(input, Vec::new())
            }
            quake_contracts::movement::MovementInputContinuation::Continue { state, command } => {
                let MovementState::Q2Rerelease(next_state) = state else {
                    return Err("Input callback changed Quake II movement family".to_string());
                };
                let UserCommand::Q2Rerelease(next_command) = command else {
                    return Err("Input callback changed Quake II movement family".to_string());
                };
                let mut current = input.clone();
                current.state = next_state;
                current.command = next_command;
                match move_q2_rerelease_physics(&current, services, context) {
                    Ok(result) => result,
                    Err(error) => {
                        let _ = (application.end)(
                            &MovementState::Q2Rerelease(input.state.clone()),
                            true,
                            None,
                        );
                        return Err(error);
                    }
                }
            }
        };
    let is_removed = matches!(result, Q2RereleaseMovementResult::ActorRemoved { .. });
    let (end_state, posture) = match &result {
        Q2RereleaseMovementResult::Active { fields, state, .. } => (
            MovementState::Q2Rerelease(state.clone()),
            Some((fields.bounds, fields.view_height)),
        ),
        Q2RereleaseMovementResult::ActorRemoved { .. } => {
            (MovementState::Q2Rerelease(input.state.clone()), None)
        }
    };
    let after = (application.end)(&end_state, false, posture);
    if matches!(
        after,
        quake_contracts::movement::MovementContinuation::ActorRemoved
    ) || is_removed
    {
        let effects = match result {
            Q2RereleaseMovementResult::Active { fields, .. } => fields.effects,
            Q2RereleaseMovementResult::ActorRemoved { effects, .. } => effects,
        };
        return Ok(actor_removed_rerelease(input, effects));
    }
    let quake_contracts::movement::MovementContinuation::Continue { state: after_state } = after
    else {
        return Err("Input callback changed Quake II movement family".to_string());
    };
    let MovementState::Q2Rerelease(after_inner) = after_state else {
        return Err("Input callback changed Quake II movement family".to_string());
    };
    match result {
        Q2RereleaseMovementResult::Active {
            fields,
            presentation,
            ..
        } => Ok(Q2RereleaseMovementResult::Active {
            fields,
            state: after_inner,
            presentation,
        }),
        Q2RereleaseMovementResult::ActorRemoved { effects, .. } => {
            Ok(actor_removed_rerelease(input, effects))
        }
    }
}

/// `applyQ2MovementContacts` classic arm (`src/movement/q2/index.ts`).
pub fn apply_q2_movement_contacts_classic(
    input: &Q2MovementInput,
    services: &dyn MovementServices,
    result: Q2MovementResult,
) -> Result<Q2MovementResult, String> {
    let result_actor = match &result {
        MovementOutcome::Active { fields, .. } => &fields.actor,
        MovementOutcome::ActorRemoved { actor, .. } => actor,
    };
    if !same_actor(input.fields.actor.id(), result_actor) {
        return Err("Q2 contact result does not belong to this movement input".to_string());
    }
    if matches!(result, MovementOutcome::ActorRemoved { .. }) {
        return Ok(result);
    }
    let (mut fields, state) = match result {
        MovementOutcome::Active { fields, state } => (fields, state),
        MovementOutcome::ActorRemoved { .. } => unreachable!(),
    };
    let contacts = fields.contacts.clone();
    let mut effects = fields.effects.clone();
    let mut state = state;
    for contact in &contacts {
        if matches!(contact.target, TraceHit::None) {
            continue;
        }
        effects.push(OrderedMovementEffect {
            substep: 0,
            sequence: effects.len() as u32,
            time: input.fields.frame.time,
            effect: MovementEffect::Touch {
                target: contact.target.clone(),
                substep: 0,
            },
        });
        let touch = MovementTouchContact {
            self_actor: input.fields.actor.clone(),
            other: contact.target.clone(),
            plane: None,
            surface: None,
            source_trace: None,
        };
        match services.touch(&touch, &MovementState::Q2Classic(state.clone())) {
            quake_contracts::movement::MovementContinuation::ActorRemoved => {
                return Ok(actor_removed_classic(input, effects));
            }
            quake_contracts::movement::MovementContinuation::Continue { state: next } => {
                let MovementState::Q2Classic(next_state) = next else {
                    return Err("Q2 contacts changed the movement family".to_string());
                };
                state = next_state;
            }
        }
    }
    fields.effects = effects;
    Ok(MovementOutcome::Active { fields, state })
}

/// `applyQ2MovementContacts` rerelease arm (`src/movement/q2/index.ts`).
pub fn apply_q2_movement_contacts_rerelease(
    input: &Q2RereleaseMovementInput,
    services: &dyn MovementServices,
    result: Q2RereleaseMovementResult,
) -> Result<Q2RereleaseMovementResult, String> {
    let result_actor = match &result {
        Q2RereleaseMovementResult::Active { fields, .. } => &fields.actor,
        Q2RereleaseMovementResult::ActorRemoved { actor, .. } => actor,
    };
    if !same_actor(input.fields.actor.id(), result_actor) {
        return Err("Q2 contact result does not belong to this movement input".to_string());
    }
    if matches!(result, Q2RereleaseMovementResult::ActorRemoved { .. }) {
        return Ok(result);
    }
    let (mut fields, mut state, presentation) = match result {
        Q2RereleaseMovementResult::Active {
            fields,
            state,
            presentation,
        } => (fields, state, presentation),
        Q2RereleaseMovementResult::ActorRemoved { .. } => unreachable!(),
    };
    let contacts = fields.contacts.clone();
    let mut effects = fields.effects.clone();
    for contact in &contacts {
        if matches!(contact.target, TraceHit::None) {
            continue;
        }
        effects.push(OrderedMovementEffect {
            substep: 0,
            sequence: effects.len() as u32,
            time: input.fields.frame.time,
            effect: MovementEffect::Touch {
                target: contact.target.clone(),
                substep: 0,
            },
        });
        let (plane, surface, source_trace) = match &contact.trace {
            TraceResult::Q2 {
                surface,
                source_plane,
                ..
            } => (
                Some(Plane {
                    normal: source_plane.plane.normal,
                    distance: source_plane.plane.distance,
                }),
                surface.as_ref().map(|item| TouchSurface {
                    name: item.name.clone(),
                    native_flags: item.flags,
                    native_value: item.value,
                }),
                Some(MovementSourceTrace {
                    trace: contact.trace.clone(),
                    inverted: true,
                }),
            ),
            _ => (None, None, None),
        };
        let touch = MovementTouchContact {
            self_actor: input.fields.actor.clone(),
            other: contact.target.clone(),
            plane,
            surface,
            source_trace,
        };
        match services.touch(&touch, &MovementState::Q2Rerelease(state.clone())) {
            quake_contracts::movement::MovementContinuation::ActorRemoved => {
                return Ok(actor_removed_rerelease(input, effects));
            }
            quake_contracts::movement::MovementContinuation::Continue { state: next } => {
                let MovementState::Q2Rerelease(next_state) = next else {
                    return Err("Q2 contacts changed the movement family".to_string());
                };
                state = next_state;
            }
        }
    }
    fields.effects = effects;
    Ok(Q2RereleaseMovementResult::Active {
        fields,
        state,
        presentation,
    })
}

/// `applyQ2MovementContacts` enum dispatch (`src/movement/q2/index.ts`).
pub fn apply_q2_movement_contacts(
    input: &MovementInput,
    services: &dyn MovementServices,
    result: MovementResult,
) -> Result<MovementResult, String> {
    match (input, result) {
        (MovementInput::Q2Classic(input), MovementResult::Q2Classic(result)) => {
            apply_q2_movement_contacts_classic(input, services, result)
                .map(MovementResult::Q2Classic)
        }
        (MovementInput::Q2Rerelease(input), MovementResult::Q2Rerelease(result)) => {
            apply_q2_movement_contacts_rerelease(input, services, result)
                .map(MovementResult::Q2Rerelease)
        }
        _ => Err("Q2 contact result does not belong to this movement input".to_string()),
    }
}

/// `q2PlayerShape` in `src/movement/q2/index.ts`.
pub fn q2_player_shape() -> TraceShape {
    TraceShape::Box {
        bounds: Bounds {
            min: Vec3 {
                x: Q2_PLAYER_BOUNDS.0[0] as f32,
                y: Q2_PLAYER_BOUNDS.0[1] as f32,
                z: Q2_PLAYER_BOUNDS.0[2] as f32,
            },
            max: Vec3 {
                x: Q2_PLAYER_BOUNDS.1[0] as f32,
                y: Q2_PLAYER_BOUNDS.1[1] as f32,
                z: Q2_PLAYER_BOUNDS.1[2] as f32,
            },
        },
    }
}

// ---------------------------------------------------------------------------
// Live providers (`createQ2ClassicMovementProvider` /
// `createQ2RereleaseMovementProvider`).
// ---------------------------------------------------------------------------

/// Live Q2 classic provider (`createQ2ClassicMovementProvider`).
#[derive(Debug)]
pub struct Q2ClassicMovementProvider {
    pub id: ProviderId,
}

impl MovementProvider for Q2ClassicMovementProvider {
    fn kind(&self) -> &'static str {
        "q2-classic"
    }

    fn id(&self) -> &ProviderId {
        &self.id
    }

    fn move_q2(
        &self,
        input: &Q2MovementInput,
        services: &dyn MovementServices,
    ) -> Q2MovementResult {
        move_q2_classic(input, services)
            .unwrap_or_else(|error| panic!("Q2 classic move failed: {error}"))
    }
}

/// Live Q2 rerelease provider (`createQ2RereleaseMovementProvider`).
/// The context is shared mutable state across moves, as in TS.
#[derive(Debug)]
pub struct Q2RereleaseMovementProvider {
    pub id: ProviderId,
    context: std::sync::Mutex<RereleaseMovementContext>,
}

impl Q2RereleaseMovementProvider {
    /// Borrow the stored rerelease context.
    pub fn context(&self) -> RereleaseMovementContext {
        self.context
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone()
    }
}

impl MovementProvider for Q2RereleaseMovementProvider {
    fn kind(&self) -> &'static str {
        "q2-rerelease"
    }

    fn id(&self) -> &ProviderId {
        &self.id
    }

    fn move_q2_rerelease(
        &self,
        input: &Q2RereleaseMovementInput,
        services: &dyn MovementServices,
    ) -> Q2RereleaseMovementResult {
        let mut guard = self
            .context
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        crate::providers::move_q2_rerelease(input, services, &mut guard)
            .unwrap_or_else(|error| panic!("Q2 rerelease move failed: {error}"))
    }
}

/// `createQ2ClassicMovementProvider` in `src/movement/q2/index.ts`.
pub fn create_q2_classic_movement_provider(id: ProviderId) -> Box<dyn MovementProvider> {
    Box::new(Q2ClassicMovementProvider { id })
}

/// `createQ2RereleaseMovementProvider` in `src/movement/q2/index.ts`.
pub fn create_q2_rerelease_movement_provider(
    id: ProviderId,
    context: RereleaseMovementContext,
) -> Box<dyn MovementProvider> {
    Box::new(Q2RereleaseMovementProvider {
        id,
        context: std::sync::Mutex::new(context),
    })
}
