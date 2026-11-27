// SPDX-License-Identifier: GPL-2.0-or-later
//! Comprehensive 1:1 `../qsrc` parity tests for `quake-engine` (`contracts`,
//! `spatial`, `physics`) PLUS a simultaneous 5-actor heterogeneous world tick
//! proving NQ, QW, Q2 Classic, Q2 Rerelease, and Q3 Arena + Bezier patches +
//! rotated submodels + pushers + bouncing projectiles execute simultaneously in
//! ONE `UnifiedWorld` with zero `GameFamily` enums or branches.

use quake_contracts::math::{vec3, Bounds, Plane, Vec3};
use quake_engine::{
    step_ballistic, step_character, step_pusher, BallisticProfile, BallisticState, BlockedResponse,
    CharacterInput, CharacterState, ContentMask, CrashLandEvent, DynamicEntity, EntityId,
    InlineSubmodel, MoveProfile, PatchSurface, PlanarBrush, PreExpandedHullSet, PusherMotion,
    PusherProfile, PusherRider, SurfaceFlags, TraceProfile, UnifiedWorld,
};
use quake_world::collision::{
    Q1ClipChild, Q1ClipNode, Q1Hull, Q1_CONTENTS_EMPTY, Q1_CONTENTS_SOLID,
};

fn flat_floor_world(floor_z: f32) -> UnifiedWorld {
    let mut world = UnifiedWorld::new();
    world.add_brush(PlanarBrush::from_aabb(
        vec3(-4096.0, -4096.0, floor_z - 128.0),
        vec3(4096.0, 4096.0, floor_z),
        ContentMask::SOLID,
        SurfaceFlags::NONE,
    ));
    world
}

fn make_q1_floor_hull(surface_z: f32, clip_mins: Vec3, clip_maxs: Vec3) -> Q1Hull {
    // Single plane z = surface_z: front (z >= surface_z) is empty, back (z < surface_z) is solid.
    Q1Hull {
        planes: vec![Plane {
            normal: vec3(0.0, 0.0, 1.0),
            distance: surface_z,
        }],
        clipnodes: vec![Q1ClipNode {
            plane: 0,
            children: [
                Q1ClipChild::Contents {
                    value: Q1_CONTENTS_EMPTY,
                },
                Q1ClipChild::Contents {
                    value: Q1_CONTENTS_SOLID,
                },
            ],
        }],
        first_clipnode: 0,
        last_clipnode: 0,
        clip_bounds: Bounds {
            min: clip_mins,
            max: clip_maxs,
        },
    }
}

fn make_curved_arch_patch(center_x: f32, center_y: f32, base_z: f32) -> PatchSurface {
    // 3x3 quadratic Bezier arch bulging upward at the center (+32z).
    let pts = vec![
        vec3(center_x - 64.0, center_y - 64.0, base_z),
        vec3(center_x, center_y - 64.0, base_z + 32.0),
        vec3(center_x + 64.0, center_y - 64.0, base_z),
        vec3(center_x - 64.0, center_y, base_z),
        vec3(center_x, center_y, base_z + 32.0),
        vec3(center_x + 64.0, center_y, base_z),
        vec3(center_x - 64.0, center_y + 64.0, base_z),
        vec3(center_x, center_y + 64.0, base_z + 32.0),
        vec3(center_x + 64.0, center_y + 64.0, base_z),
    ];
    PatchSurface::from_bezier(3, 3, &pts, ContentMask::SOLID, SurfaceFlags::NONE)
}

// ---------------------------------------------------------------------------
// SPATIAL PARITY TESTS
// ---------------------------------------------------------------------------

#[test]
fn spatial_pre_expanded_hulls_selection_and_minkowski_offset() {
    let mut world = UnifiedWorld::new();
    // Hull 0: point hull (clip_mins = 0), floor at z = 0
    // Hull 1: player hull (clip_mins = (-16,-16,-24)), pre-expanded floor at z = +24
    // Hull 2: shambler hull (clip_mins = (-32,-32,-24)), pre-expanded floor at z = +24
    let h0 = make_q1_floor_hull(0.0, vec3(0.0, 0.0, 0.0), vec3(0.0, 0.0, 0.0));
    let h1 = make_q1_floor_hull(24.0, vec3(-16.0, -16.0, -24.0), vec3(16.0, 16.0, 32.0));
    let h2 = make_q1_floor_hull(24.0, vec3(-32.0, -32.0, -24.0), vec3(32.0, 32.0, 64.0));
    world.add_hull_set(PreExpandedHullSet::new(
        [Some(h0), Some(h1), Some(h2)],
        SurfaceFlags::NONE,
    ));

    // A non-player box [-8,-8,-8]..[8,8,8] has size.x = 16 <= 32 -> selects hull 1.
    // Minkowski offset = hull1.clip_mins.z - mins.z = -24 - (-8) = -16.
    // Tracing from z=40 down to z=0 must stop when bottom (z - 8) touches world floor z=0 -> endpos.z == 8!
    let tp = TraceProfile::hull(
        vec3(-8.0, -8.0, -8.0),
        vec3(8.0, 8.0, 8.0),
        ContentMask::SOLID,
    );
    let tr = world.trace(vec3(0.0, 0.0, 40.0), vec3(0.0, 0.0, 0.0), &tp);
    assert!(tr.fraction < 1.0);
    assert!(
        (tr.endpos.z - 8.0).abs() < 0.1,
        "Minkowski offset hull.clip_mins - mins must land [-8..8] box at z=8, got {}",
        tr.endpos.z
    );

    // Oversized box [-24,-24,-24]..[24,24,40] has size.x = 48 > 32 -> selects hull 2 -> lands at z=24.
    let tp_big = TraceProfile::hull(
        vec3(-24.0, -24.0, -24.0),
        vec3(24.0, 24.0, 40.0),
        ContentMask::SOLID,
    );
    let tr_big = world.trace(vec3(0.0, 0.0, 60.0), vec3(0.0, 0.0, 0.0), &tp_big);
    assert!(
        (tr_big.endpos.z - 24.0).abs() < 0.1,
        "size.x > 32 must select hull 2 and land at z=24, got {}",
        tr_big.endpos.z
    );
}

#[test]
fn spatial_bezier_patch_blocks_point_aabb_and_capsule() {
    let mut world = UnifiedWorld::new();
    world.add_patch(make_curved_arch_patch(0.0, 0.0, 0.0));

    // Bezier midpoint at (0, 0): 0.25*0 + 0.5*32 + 0.25*0 = 16.0.
    let pt_tr = world.trace(
        vec3(0.0, 0.0, 64.0),
        vec3(0.0, 0.0, -16.0),
        &TraceProfile::point(ContentMask::SOLID),
    );
    assert!(pt_tr.fraction < 1.0, "point ray must hit Bezier arch");
    assert!(
        (pt_tr.endpos.z - 16.0).abs() < 2.0,
        "arch crown should be ~16z, got {}",
        pt_tr.endpos.z
    );

    let box_tr = world.trace(
        vec3(0.0, 0.0, 80.0),
        vec3(0.0, 0.0, 0.0),
        &TraceProfile::aabb(
            vec3(-15.0, -15.0, -24.0),
            vec3(15.0, 15.0, 32.0),
            ContentMask::SOLID,
        ),
    );
    assert!(box_tr.fraction < 1.0, "AABB must collide with Bezier arch");
    assert!(
        box_tr.endpos.z >= 38.0,
        "AABB bottom (-24) must rest above ~16z arch, got {}",
        box_tr.endpos.z
    );

    let cap_tr = world.trace(
        vec3(0.0, 0.0, 80.0),
        vec3(0.0, 0.0, 0.0),
        &TraceProfile::capsule(
            vec3(-15.0, -15.0, -24.0),
            vec3(15.0, 15.0, 32.0),
            ContentMask::SOLID,
        ),
    );
    assert!(
        cap_tr.fraction < 1.0,
        "Capsule must collide with Bezier arch"
    );
}

#[test]
fn spatial_rotated_submodel_around_arbitrary_pivot_and_area_portals() {
    let mut world = UnifiedWorld::new();
    world.set_area_count(2);
    let portal = world.add_area_portal(0, 1, false);
    assert!(!world.areas_connected(0, 1));

    // A thin bar extending along +X from [0..100] in local space, pivoted at (0, 0, 0),
    // placed at origin=(100, 0, 0) and rotated 90 deg CCW around Z -> now extends along +Y [0..100] at x=100!
    let mut sm = InlineSubmodel::new(
        0,
        EntityId(10),
        vec3(100.0, 0.0, 0.0),
        vec3(0.0, 90.0, 0.0),
        vec3(0.0, 0.0, 0.0),
    );
    sm.area = Some(1);
    sm.add_brush(PlanarBrush::from_aabb(
        vec3(0.0, -8.0, -8.0),
        vec3(100.0, 8.0, 8.0),
        ContentMask::SOLID,
        SurfaceFlags::NONE,
    ));
    world.add_submodel(sm);

    // Portal closed: trace from area 0 cannot see area 1 submodel.
    let mut tp = TraceProfile::point(ContentMask::SOLID);
    tp.source_area = Some(0);
    let tr_closed = world.trace(vec3(50.0, 60.0, 0.0), vec3(150.0, 60.0, 0.0), &tp);
    assert_eq!(
        tr_closed.fraction, 1.0,
        "closed area portal must cull area 1 submodel"
    );

    // Open portal: now connected and trace hits rotated bar at x ~ 92 with normal (-1, 0, 0)!
    world.set_area_portal_state(portal, true);
    assert!(world.areas_connected(0, 1));
    assert_eq!(world.write_area_bits(0)[0] & 0b11, 0b11);

    let tr_open = world.trace(vec3(50.0, 60.0, 0.0), vec3(150.0, 60.0, 0.0), &tp);
    assert!(
        tr_open.fraction < 1.0,
        "rotated submodel must block ray at y=60"
    );
    assert!(
        (tr_open.endpos.x - 92.0).abs() < 0.25,
        "rotated bar face at x=92, got {}",
        tr_open.endpos.x
    );
    assert!(
        (tr_open.plane_normal.x - (-1.0)).abs() < 1e-3,
        "world hit normal must rotate to -X, got {:?}",
        tr_open.plane_normal
    );

    // Non-zero pivot test (Hipnotic `info_rotate`): pivot at (50, 0, 0) rotated 90 deg keeps (50,0,0) fixed.
    let mut sm_piv = InlineSubmodel::new(
        1,
        EntityId(11),
        vec3(0.0, 300.0, 0.0),
        vec3(0.0, 90.0, 0.0),
        vec3(50.0, 0.0, 0.0),
    );
    sm_piv.add_brush(PlanarBrush::from_aabb(
        vec3(40.0, -10.0, -10.0),
        vec3(60.0, 10.0, 10.0),
        ContentMask::SOLID,
        SurfaceFlags::NONE,
    ));
    world.add_submodel(sm_piv);
    let tr_piv = world.trace(
        vec3(0.0, 300.0, 0.0),
        vec3(100.0, 300.0, 0.0),
        &TraceProfile::point(ContentMask::SOLID),
    );
    assert!(
        tr_piv.fraction < 1.0 && (tr_piv.endpos.x - 40.0).abs() < 0.25,
        "pivot-centered box must stay centered at x=50, hit x={}",
        tr_piv.endpos.x
    );
}

#[test]
fn spatial_symmetric_owner_passthrough_aim_assist_and_4_corner_check_bottom() {
    let mut world = flat_floor_world(0.0);
    // Add ledge cliff edge at x = 0..100 only (drop-off for x > 100)
    let mut cliff_world = UnifiedWorld::new();
    cliff_world.add_brush(PlanarBrush::from_aabb(
        vec3(-200.0, -200.0, -100.0),
        vec3(100.0, 200.0, 0.0),
        ContentMask::SOLID,
        SurfaceFlags::NONE,
    ));

    // Symmetric owner pass-through: missile (id 2, owner=1) passes through shooter (id 1).
    world.upsert_entity(DynamicEntity {
        id: EntityId(1),
        origin: vec3(0.0, 0.0, 24.0),
        mins: vec3(-16.0, -16.0, -24.0),
        maxs: vec3(16.0, 16.0, 32.0),
        contents: ContentMask::SOLID | ContentMask::MONSTER,
        surface_flags: SurfaceFlags::NONE,
        owner: None,
        is_bsp: false,
        solid: true,
        aim_eligible: false,
        area: None,
    });
    world.upsert_entity(DynamicEntity {
        id: EntityId(2),
        origin: vec3(0.0, 0.0, 24.0),
        mins: vec3(-2.0, -2.0, -2.0),
        maxs: vec3(2.0, 2.0, 2.0),
        contents: ContentMask::SOLID,
        surface_flags: SurfaceFlags::NONE,
        owner: Some(EntityId(1)),
        is_bsp: false,
        solid: true,
        aim_eligible: false,
        area: None,
    });
    // Target monster elevated above straight ray (z = 24 + 20 = 44; target absmin.z = 80 - 24 = 56 > 44)
    // yet within sv_aim = 0.93 cone (center at z = 84, delta = (200, 0, 40), dot ~= 0.9806 >= 0.93).
    world.upsert_entity(DynamicEntity {
        id: EntityId(3),
        origin: vec3(200.0, 0.0, 80.0),
        mins: vec3(-16.0, -16.0, -24.0),
        maxs: vec3(16.0, 16.0, 32.0),
        contents: ContentMask::SOLID | ContentMask::MONSTER,
        surface_flags: SurfaceFlags::NONE,
        owner: None,
        is_bsp: false,
        solid: true,
        aim_eligible: true,
        area: None,
    });

    let missile_tp = TraceProfile::point(ContentMask::MASK_SHOT).with_pass(Some(EntityId(2)), None);
    let tr = world.trace(vec3(-20.0, 0.0, 24.0), vec3(40.0, 0.0, 24.0), &missile_tp);
    assert_eq!(
        tr.fraction, 1.0,
        "missile must pass symmetrically through its owner"
    );

    // PF_aim (`sv_aim = 0.93`) tilts Z upward toward target at (200, 0, 54) while keeping Y = 0.
    let aimed = world.aim_assist(EntityId(1), vec3(0.0, 0.0, 24.0), vec3(1.0, 0.0, 0.0), 0.93);
    assert!(
        aimed.z > 0.1,
        "PF_aim must pitch up toward elevated target, got {:?}",
        aimed
    );
    assert!(aimed.y.abs() < 1e-5, "PF_aim must preserve horizontal aim");

    // 4-corner full-extent check_bottom:
    // Fully on platform at x = 50 -> true.
    assert!(cliff_world.check_bottom(
        vec3(50.0, 0.0, 24.0),
        vec3(-16.0, -16.0, -24.0),
        vec3(16.0, 16.0, 32.0),
        18.0,
        ContentMask::SOLID,
        None,
    ));
    // Overhanging cliff at x = 96 (center + 2 left corners on ledge, 2 right corners at x=112 over void!) -> MUST be false!
    assert!(
        !cliff_world.check_bottom(
            vec3(96.0, 0.0, 24.0),
            vec3(-16.0, -16.0, -24.0),
            vec3(16.0, 16.0, 32.0),
            18.0,
            ContentMask::SOLID,
            None,
        ),
        "4-corner full-extent check_bottom must reject overhanging ledge"
    );
}

// ---------------------------------------------------------------------------
// MOVEMENT PRESET PARITY TESTS
// ---------------------------------------------------------------------------

#[test]
fn q2_classic_diagonal_clamp_quantize_airaccel_ground_crouch_and_land_lockout() {
    let world = flat_floor_world(0.0);
    let q2c = MoveProfile::q2_classic();

    // 1. Diagonal speed strictly clamped to 300 u/s (NOT 424.26 u/s!).
    let mut st = CharacterState::new(EntityId(1), vec3(0.0, 0.0, 24.0), &q2c);
    let diag_input = CharacterInput {
        forward_move: 300.0,
        right_move: 300.0,
        up_move: 0.0,
        view_angles: vec3(0.0, 0.0, 0.0),
        jump: false,
        crouch: false,
        msec: 50,
    };
    for _ in 0..40 {
        step_character(&world, &mut st, &diag_input, &q2c);
    }
    let speed_xy = (st.velocity.x * st.velocity.x + st.velocity.y * st.velocity.y).sqrt();
    assert!(
        speed_xy <= 300.5,
        "Q2 diagonal speed must clamp to <= 300 u/s, got {}",
        speed_xy
    );
    // 0.125 position quantization
    assert_eq!(
        (st.origin.x * 8.0).fract(),
        0.0,
        "Q2 origin must quantize to 0.125 grid"
    );

    // 2. Ground-gated crouch: mid-air crouch blocked in Q2 Classic, allowed in Q2 Rerelease, disabled in Q2 N64.
    let mut air_q2c = CharacterState::new(EntityId(2), vec3(0.0, 0.0, 200.0), &q2c);
    let crouch_in = CharacterInput {
        crouch: true,
        msec: 20,
        ..Default::default()
    };
    step_character(&world, &mut air_q2c, &crouch_in, &q2c);
    assert!(
        !air_q2c.crouched,
        "Classic Q2 must forbid mid-air crouch initiation"
    );

    let q2r = MoveProfile::q2_rerelease();
    let mut air_q2r = CharacterState::new(EntityId(3), vec3(0.0, 0.0, 200.0), &q2r);
    step_character(&world, &mut air_q2r, &crouch_in, &q2r);
    assert!(
        air_q2r.crouched,
        "Q2 Rerelease allows mid-air crouch when not above water"
    );

    let q2n64 = MoveProfile::q2_n64();
    let mut ground_n64 = CharacterState::new(EntityId(4), vec3(0.0, 0.0, 24.0), &q2n64);
    step_character(&world, &mut ground_n64, &crouch_in, &q2n64);
    assert!(!ground_n64.crouched, "Q2 N64 disables crouch");

    // 3. Standing PMF_TIME_LAND lockout: 144ms when vz < -200, 200ms when vz < -400 in Classic Q2.
    let mut fall_250 = CharacterState::new(EntityId(5), vec3(0.0, 0.0, 26.0), &q2c);
    fall_250.velocity.z = -250.0;
    let res_land = step_character(
        &world,
        &mut fall_250,
        &CharacterInput {
            msec: 20,
            ..Default::default()
        },
        &q2c,
    );
    assert!(res_land.landed);
    assert_eq!(
        fall_250.land_timer_ms, 144,
        "Classic Q2 standing landing <-200 sets 144ms lockout"
    );

    let mut fall_450 = CharacterState::new(EntityId(6), vec3(0.0, 0.0, 26.0), &q2c);
    fall_450.velocity.z = -450.0;
    step_character(
        &world,
        &mut fall_450,
        &CharacterInput {
            msec: 20,
            ..Default::default()
        },
        &q2c,
    );
    assert_eq!(
        fall_450.land_timer_ms, 200,
        "Classic Q2 standing landing <-400 sets 200ms lockout"
    );

    // 4. Q2 sv_airaccelerate: 0 => uncapped accel=1.0, >0 => 30-capped wishspd.
    let q2_air0 = MoveProfile::q2_classic().with_sv_airaccelerate(0.0);
    let q2_air1 = MoveProfile::q2_classic().with_sv_airaccelerate(1.0);
    let mut a0 = CharacterState::new(EntityId(7), vec3(0.0, 0.0, 300.0), &q2_air0);
    let mut a1 = CharacterState::new(EntityId(8), vec3(0.0, 0.0, 300.0), &q2_air1);
    a0.velocity.x = 50.0;
    a1.velocity.x = 50.0;
    let fwd_in = CharacterInput {
        forward_move: 300.0,
        msec: 50,
        ..Default::default()
    };
    step_character(&world, &mut a0, &fwd_in, &q2_air0);
    step_character(&world, &mut a1, &fwd_in, &q2_air1);
    assert!(
        a0.velocity.x > 60.0,
        "Q2 sv_airaccelerate=0 must allow forward air accel above 30u/s, got {}",
        a0.velocity.x
    );
    assert!(
        (a1.velocity.x - 50.0).abs() < 0.25,
        "Q2 sv_airaccelerate>0 caps wishspd at 30u/s so current=50 gets 0 addspeed, got {}",
        a1.velocity.x
    );
}

#[test]
fn q2_rerelease_stair_snap_and_trick_jump_vs_q2_classic() {
    // Platform from x=-200..20 at z=0, step down to z=-12 for x>20.
    let mut world = UnifiedWorld::new();
    world.add_brush(PlanarBrush::from_aabb(
        vec3(-200.0, -200.0, -100.0),
        vec3(20.0, 200.0, 0.0),
        ContentMask::SOLID,
        SurfaceFlags::NONE,
    ));
    world.add_brush(PlanarBrush::from_aabb(
        vec3(20.0, -200.0, -100.0),
        vec3(400.0, 200.0, -12.0),
        ContentMask::SOLID,
        SurfaceFlags::NONE,
    ));

    let q2c = MoveProfile::q2_classic();
    let q2r = MoveProfile::q2_rerelease();

    let mut st_c = CharacterState::new(EntityId(1), vec3(18.0, 0.0, 24.0), &q2c);
    let mut st_r = CharacterState::new(EntityId(2), vec3(18.0, 0.0, 24.0), &q2r);
    st_c.on_ground = true;
    st_r.on_ground = true;
    st_c.velocity.x = 300.0;
    st_r.velocity.x = 300.0;

    let run = CharacterInput {
        forward_move: 300.0,
        msec: 100,
        ..Default::default()
    };
    step_character(&world, &mut st_c, &run, &q2c);
    step_character(&world, &mut st_r, &run, &q2r);

    // Classic Q2 does NOT snap down stairs; Rerelease snaps down onto z = -12 + 24 = 12.
    assert!(
        st_c.origin.z > 20.0,
        "Classic Q2 must NOT snap down stairs, got z={}",
        st_c.origin.z
    );
    assert!(
        (st_r.origin.z - 12.0).abs() < 0.5,
        "Q2 Rerelease must snap down 12u stair to z=12, got z={}",
        st_r.origin.z
    );

    // Trick-jump 64ms window on rising landing (vz >= 100, flat floor)
    let mut trick = CharacterState::new(EntityId(3), vec3(-50.0, 0.0, 24.1), &q2r);
    trick.on_ground = false;
    trick.velocity.z = 120.0;
    step_character(
        &world,
        &mut trick,
        &CharacterInput {
            msec: 10,
            ..Default::default()
        },
        &q2r,
    );
    assert_eq!(
        trick.trick_timer_ms, 64,
        "Q2 Rerelease must grant 64ms PMF_TIME_TRICK"
    );
}

#[test]
fn q1_nq_qw_pitch_projection_water_scalar_wallfriction_and_edge_friction() {
    let world = flat_floor_world(0.0);
    let nq = MoveProfile::netquake();
    let qw = MoveProfile::quakeworld();

    // Pitch/3 wish projection: looking straight down (pitch=89) reduces NQ forward wishvel by cos(89/3) ~= 0.869,
    // whereas QW uses flat normalized forward (1.0).
    let mut st_nq = CharacterState::new(EntityId(1), vec3(0.0, 0.0, 24.0), &nq);
    let mut st_qw = CharacterState::new(EntityId(2), vec3(0.0, 0.0, 24.0), &qw);
    st_nq.on_ground = true;
    st_qw.on_ground = true;
    let steep_in = CharacterInput {
        forward_move: 320.0,
        view_angles: vec3(89.0, 0.0, 0.0),
        msec: 50,
        ..Default::default()
    };
    step_character(&world, &mut st_nq, &steep_in, &nq);
    step_character(&world, &mut st_qw, &steep_in, &qw);
    assert!(
        st_nq.velocity.x < st_qw.velocity.x - 10.0,
        "NQ pitch/3 projection must yield lower accel than QW flat normalized: nq={} qw={}",
        st_nq.velocity.x,
        st_qw.velocity.x
    );

    // NQ scalar water acceleration (`addspeed = wishspeed - newspeed`):
    // Moving sideways (+Y) at 200 u/s while wishing forward (+X) at 320*0.7 = 224 u/s:
    // In NQ, `newspeed` is scalar speed (~160), so `addspeed = 224 - 160 = 64` (capped well below 224!),
    // whereas in QW, `dot(vel, wishdir) = 0`, so `addspeed = 224` and accelspeed = min(10*224*0.05, 224) = 112!
    let mut water_world = flat_floor_world(-200.0);
    water_world.add_brush(PlanarBrush::from_aabb(
        vec3(-1000.0, -1000.0, -200.0),
        vec3(1000.0, 1000.0, 200.0),
        ContentMask::WATER,
        SurfaceFlags::NONE,
    ));
    let mut wn = CharacterState::new(EntityId(3), vec3(0.0, 0.0, 0.0), &nq);
    let mut wq = CharacterState::new(EntityId(4), vec3(0.0, 0.0, 0.0), &qw);
    wn.velocity = vec3(0.0, 200.0, 0.0);
    wq.velocity = vec3(0.0, 200.0, 0.0);
    let swim_in = CharacterInput {
        forward_move: 320.0,
        msec: 50,
        ..Default::default()
    };
    step_character(&water_world, &mut wn, &swim_in, &nq);
    step_character(&water_world, &mut wq, &swim_in, &qw);
    assert!(
        wn.velocity.x < wq.velocity.x - 20.0,
        "NQ scalar water addspeed must accelerate less orthogonally than QW dot-product: nq={} qw={}",
        wn.velocity.x,
        wq.velocity.x
    );

    // NQ `SV_WallFriction`: running obliquely into a vertical wall (yaw=30°, dot(n,fwd)+0.5 = -0.366 < 0)
    // cuts tangential Y velocity during SV_WalkMove, unlike QW which slides without wall friction.
    let mut wall_world = flat_floor_world(0.0);
    wall_world.add_brush(PlanarBrush::from_aabb(
        vec3(16.0, -200.0, 0.0),
        vec3(100.0, 200.0, 128.0),
        ContentMask::SOLID,
        SurfaceFlags::NONE,
    ));
    let mut wf_nq = CharacterState::new(EntityId(5), vec3(0.0, 0.0, 24.0), &nq);
    let mut wf_qw = CharacterState::new(EntityId(6), vec3(0.0, 0.0, 24.0), &qw);
    wf_nq.on_ground = true;
    wf_qw.on_ground = true;
    wf_nq.velocity = vec3(100.0, 100.0, 0.0);
    wf_qw.velocity = vec3(100.0, 100.0, 0.0);
    let oblique = CharacterInput {
        view_angles: vec3(0.0, 30.0, 0.0),
        msec: 50,
        ..Default::default()
    };
    step_character(&wall_world, &mut wf_nq, &oblique, &nq);
    step_character(&wall_world, &mut wf_qw, &oblique, &qw);
    assert!(
        wf_nq.velocity.y < wf_qw.velocity.y - 15.0,
        "NQ SV_WallFriction must cut tangential wall speed below QW: nq_vy={} qw_vy={}",
        wf_nq.velocity.y,
        wf_qw.velocity.y
    );

    // QW full-hull vs NQ point-ray edge friction over an 18u gap [10..28]:
    // Leading edge at x = 0 + 16 = 16 falls into the gap for NQ's point ray (2x friction -> 120 u/s),
    // while QW's 32u hull spans [0..32] across both ledges (1x friction -> 160 u/s).
    let mut gap_world = UnifiedWorld::new();
    gap_world.add_brush(PlanarBrush::from_aabb(
        vec3(-200.0, -200.0, -100.0),
        vec3(10.0, 200.0, 0.0),
        ContentMask::SOLID,
        SurfaceFlags::NONE,
    ));
    gap_world.add_brush(PlanarBrush::from_aabb(
        vec3(28.0, -200.0, -100.0),
        vec3(200.0, 200.0, 0.0),
        ContentMask::SOLID,
        SurfaceFlags::NONE,
    ));
    let mut ef_nq = CharacterState::new(EntityId(7), vec3(0.0, 0.0, 24.0), &nq);
    let mut ef_qw = CharacterState::new(EntityId(8), vec3(0.0, 0.0, 24.0), &qw);
    ef_nq.on_ground = true;
    ef_qw.on_ground = true;
    ef_nq.velocity = vec3(200.0, 0.0, 0.0);
    ef_qw.velocity = vec3(200.0, 0.0, 0.0);
    let coast = CharacterInput {
        msec: 50,
        ..Default::default()
    };
    step_character(&gap_world, &mut ef_nq, &coast, &nq);
    step_character(&gap_world, &mut ef_qw, &coast, &qw);
    assert!(
        (ef_nq.velocity.x - 120.0).abs() < 1.0,
        "NQ point-ray edge friction over 18u gap must apply 2x drag (200->120), got {}",
        ef_nq.velocity.x
    );
    assert!(
        (ef_qw.velocity.x - 160.0).abs() < 1.0,
        "QW full-hull edge friction spanning 18u gap must apply 1x drag (200->160), got {}",
        ef_qw.velocity.x
    );

    // Ankle-deep water (water_level == 1): NQ & QW apply ZERO water friction (only 4.0 ground drag -> 160 u/s),
    // whereas Q2 adds 1x water friction (6.0 + 1.0 = 7.0 -> 130 u/s).
    let mut puddle_world = flat_floor_world(0.0);
    puddle_world.add_brush(PlanarBrush::from_aabb(
        vec3(-500.0, -500.0, 0.0),
        vec3(500.0, 500.0, 8.0),
        ContentMask::WATER,
        SurfaceFlags::NONE,
    ));
    let q2c = MoveProfile::q2_classic();
    let mut p_nq = CharacterState::new(EntityId(9), vec3(0.0, 0.0, 24.0), &nq);
    let mut p_qw = CharacterState::new(EntityId(10), vec3(0.0, 0.0, 24.0), &qw);
    let mut p_q2 = CharacterState::new(EntityId(11), vec3(0.0, 0.0, 24.0), &q2c);
    p_nq.on_ground = true;
    p_qw.on_ground = true;
    p_q2.on_ground = true;
    p_nq.velocity.x = 200.0;
    p_qw.velocity.x = 200.0;
    p_q2.velocity.x = 200.0;
    step_character(&puddle_world, &mut p_nq, &coast, &nq);
    step_character(&puddle_world, &mut p_qw, &coast, &qw);
    step_character(&puddle_world, &mut p_q2, &coast, &q2c);
    assert_eq!(p_nq.water_level, 1);
    assert_eq!(p_qw.water_level, 1);
    assert_eq!(p_q2.water_level, 1);
    assert!(
        (p_nq.velocity.x - 160.0).abs() < 1.0,
        "NQ ankle-deep puddle must NOT add water friction (200->160), got {}",
        p_nq.velocity.x
    );
    assert!(
        (p_qw.velocity.x - 160.0).abs() < 1.0,
        "QW ankle-deep puddle must NOT add water friction (200->160), got {}",
        p_qw.velocity.x
    );
    assert!(
        (p_q2.velocity.x - 130.0).abs() < 1.0,
        "Q2 ankle-deep puddle adds 1x water friction (200->130), got {}",
        p_q2.velocity.x
    );

    // Airborne step-slide: QW `PM_AirMove` calls `PM_FlyMove` (no mid-air step-up over a 12u ledge),
    // whereas Q2 `PM_AirMove` calls `PM_StepSlideMove` (steps onto the 12u ledge in mid-air).
    let mut ledge_world = flat_floor_world(0.0);
    ledge_world.add_brush(PlanarBrush::from_aabb(
        vec3(20.0, -200.0, 0.0),
        vec3(200.0, 200.0, 12.0),
        ContentMask::SOLID,
        SurfaceFlags::NONE,
    ));
    let mut air_qw = CharacterState::new(EntityId(12), vec3(0.0, 0.0, 26.0), &qw);
    let mut air_q2 = CharacterState::new(EntityId(13), vec3(0.0, 0.0, 26.0), &q2c);
    air_qw.velocity = vec3(300.0, 0.0, 10.0);
    air_q2.velocity = vec3(300.0, 0.0, 10.0);
    let air_step_in = CharacterInput {
        forward_move: 300.0,
        msec: 100,
        ..Default::default()
    };
    step_character(&ledge_world, &mut air_qw, &air_step_in, &qw);
    step_character(&ledge_world, &mut air_q2, &air_step_in, &q2c);
    assert!(
        air_qw.origin.x <= 5.0,
        "QW airborne PM_FlyMove must NOT step up 12u ledge, got x={}",
        air_qw.origin.x
    );
    assert!(
        air_q2.origin.x > 10.0 && air_q2.origin.z >= 35.0,
        "Q2 airborne PM_StepSlideMove must step up 12u ledge, got {:?}",
        air_q2.origin
    );
}

#[test]
fn q3_land_timer_allows_immediate_strafe_rejump_unlike_q2_classic() {
    let world = flat_floor_world(0.0);
    let q3 = MoveProfile::q3_arena();
    let q2c = MoveProfile::q2_classic();

    // Both land from a normal jump fall (vz = -270).
    let mut st_q3 = CharacterState::new(EntityId(20), vec3(0.0, 0.0, 26.0), &q3);
    let mut st_q2 = CharacterState::new(EntityId(21), vec3(0.0, 0.0, 26.0), &q2c);
    st_q3.velocity.z = -270.0;
    st_q2.velocity.z = -270.0;

    let land_in = CharacterInput {
        msec: 20,
        ..Default::default()
    };
    let r_q3 = step_character(&world, &mut st_q3, &land_in, &q3);
    let r_q2 = step_character(&world, &mut st_q2, &land_in, &q2c);
    assert!(r_q3.landed && st_q3.land_timer_ms == 250);
    assert!(r_q2.landed && st_q2.land_timer_ms == 144);

    // Immediately press jump on the next tick:
    // Q3 `PM_CheckJump` NEVER blocks on PMF_TIME_LAND (strafe-jumping works!),
    // whereas Q2 Classic `PM_CheckJump` blocks during the 144ms PMF_TIME_LAND window!
    let rejump_in = CharacterInput {
        jump: true,
        msec: 20,
        ..Default::default()
    };
    let j_q3 = step_character(&world, &mut st_q3, &rejump_in, &q3);
    let j_q2 = step_character(&world, &mut st_q2, &rejump_in, &q2c);
    assert!(
        j_q3.jumped,
        "Q3 PMF_TIME_LAND must NOT block immediate strafe re-jump"
    );
    assert!(
        !j_q2.jumped,
        "Q2 Classic PMF_TIME_LAND must block jump during 144ms lockout"
    );
}

#[test]
fn q3_wading_waterjump_crashland_crease_correct_allsolid_and_no_ladders() {
    let q3 = MoveProfile::q3_arena();

    // 1. Q3 waist-deep water (waterlevel == 2): grounded wading + jump allowed!
    // Floor at z = 0, player origin at z = 24 (feet=0, view_height=26 -> waist=+1 -> z=25, eye=50).
    // Water surface at z = 38 => feet & waist in water (even after 20ms jump), eye (50..55) out => waterlevel == 2!
    let mut pool_world = flat_floor_world(0.0);
    pool_world.add_brush(PlanarBrush::from_aabb(
        vec3(-500.0, -500.0, 0.0),
        vec3(500.0, 500.0, 38.0),
        ContentMask::WATER,
        SurfaceFlags::NONE,
    ));
    let mut st = CharacterState::new(EntityId(1), vec3(0.0, 0.0, 24.0), &q3);
    st.on_ground = true;
    let wade_jump = CharacterInput {
        forward_move: 127.0,
        jump: true,
        msec: 20,
        ..Default::default()
    };
    let res = step_character(&pool_world, &mut st, &wade_jump, &q3);
    assert_eq!(st.water_level, 2);
    assert!(
        res.jumped,
        "Q3 grounded player in waterlevel==2 must be able to jump"
    );

    // 2. Q2/Q3 waist water probe `(mins.z + eye_z) * 0.5`: ducking in Q2 lowers waist probe from -1 to -13!
    let q2c = MoveProfile::q2_classic();
    let mut shallow_pool = flat_floor_world(0.0);
    shallow_pool.add_brush(PlanarBrush::from_aabb(
        vec3(-500.0, -500.0, 0.0),
        vec3(500.0, 500.0, 18.0), // z=18 is below standing waist (24 - 1 = 23) but above crouched waist (24 - 13 = 11)!
        ContentMask::WATER,
        SurfaceFlags::NONE,
    ));
    let mut q2_stand = CharacterState::new(EntityId(2), vec3(0.0, 0.0, 24.0), &q2c);
    q2_stand.on_ground = true;
    step_character(
        &shallow_pool,
        &mut q2_stand,
        &CharacterInput {
            msec: 20,
            ..Default::default()
        },
        &q2c,
    );
    assert_eq!(
        q2_stand.water_level, 1,
        "standing waist at z=23 is above water z=18"
    );
    step_character(
        &shallow_pool,
        &mut q2_stand,
        &CharacterInput {
            crouch: true,
            msec: 20,
            ..Default::default()
        },
        &q2c,
    );
    assert_eq!(
        q2_stand.water_level, 2,
        "ducking lowers waist probe to (mins_z + eye_z)*0.5 = 24 - 13 = 11 < 18 -> waterlevel 2"
    );

    // 3. Q3 CrashLand on metal surface & hard fall
    let mut metal_world = UnifiedWorld::new();
    metal_world.add_brush(PlanarBrush::from_aabb(
        vec3(-500.0, -500.0, -100.0),
        vec3(500.0, 500.0, 0.0),
        ContentMask::SOLID,
        SurfaceFlags::METALSTEPS,
    ));
    let mut faller = CharacterState::new(EntityId(3), vec3(0.0, 0.0, 28.0), &q3);
    faller.velocity.z = -900.0;
    let fall_res = step_character(
        &metal_world,
        &mut faller,
        &CharacterInput {
            msec: 20,
            ..Default::default()
        },
        &q3,
    );
    assert!(fall_res.landed);
    assert_eq!(fall_res.crash_land, CrashLandEvent::FallFar);

    // 4. Q3 26-offset CorrectAllSolid recovers from 1-unit wall penetration
    let mut wall_world = flat_floor_world(0.0);
    wall_world.add_brush(PlanarBrush::from_aabb(
        vec3(100.0, -200.0, 0.0),
        vec3(150.0, 200.0, 200.0),
        ContentMask::SOLID,
        SurfaceFlags::NONE,
    ));
    // Wall starts at x=100; Q3 half-width is 15 -> x=85.5 penetrates by 0.5u -> CorrectAllSolid shifts x to 84.5!
    let mut stuck = CharacterState::new(EntityId(4), vec3(85.5, 0.0, 24.0), &q3);
    step_character(
        &wall_world,
        &mut stuck,
        &CharacterInput {
            msec: 20,
            ..Default::default()
        },
        &q3,
    );
    assert!(
        stuck.origin.x <= 85.0,
        "Q3 CorrectAllSolid must free actor embedded 0.5u in wall, got x={}",
        stuck.origin.x
    );

    // 5. Ladders: Classic Q2 climbs ladder; Q3 ignores ladders completely.
    let mut ladder_world = flat_floor_world(0.0);
    ladder_world.add_brush(PlanarBrush::from_aabb(
        vec3(16.5, -32.0, 0.0),
        vec3(32.0, 32.0, 256.0),
        ContentMask::SOLID | ContentMask::LADDER,
        SurfaceFlags::LADDER,
    ));
    let mut q2_climber = CharacterState::new(EntityId(5), vec3(0.0, 0.0, 24.0), &q2c);
    let mut q3_noladder = CharacterState::new(EntityId(6), vec3(1.0, 0.0, 24.0), &q3);
    let climb_in = CharacterInput {
        forward_move: 300.0,
        view_angles: vec3(-30.0, 0.0, 0.0),
        msec: 50,
        ..Default::default()
    };
    step_character(&ladder_world, &mut q2_climber, &climb_in, &q2c);
    step_character(&ladder_world, &mut q3_noladder, &climb_in, &q3);
    assert!(
        q2_climber.on_ladder && q2_climber.velocity.z > 0.0,
        "Q2 Classic must climb ladder"
    );
    assert!(!q3_noladder.on_ladder, "Q3 Arena must NOT engage ladders");

    // 6. Per-profile waterjump (+4/+20 @ 30u with immediate vz < 0 cancel in Q2/Q3)
    let mut wj_world = flat_floor_world(-100.0);
    wj_world.add_brush(PlanarBrush::from_aabb(
        vec3(-200.0, -200.0, -100.0),
        vec3(20.0, 200.0, 12.0),
        ContentMask::WATER,
        SurfaceFlags::NONE,
    ));
    // Ledge wall from x = 20..100, height z = -100..12 (solid at z=+4, empty at z=+20!)
    wj_world.add_brush(PlanarBrush::from_aabb(
        vec3(20.0, -200.0, -100.0),
        vec3(100.0, 200.0, 12.0),
        ContentMask::SOLID,
        SurfaceFlags::NONE,
    ));
    let mut swimmer = CharacterState::new(EntityId(7), vec3(0.0, 0.0, 0.0), &q2c);
    let wj_res = step_character(
        &wj_world,
        &mut swimmer,
        &CharacterInput {
            forward_move: 300.0,
            msec: 20,
            ..Default::default()
        },
        &q2c,
    );
    assert!(
        wj_res.entered_waterjump,
        "Q2 waterjump must trigger on +4 solid / +20 clear @ 30u"
    );
    assert!(swimmer.velocity.z > 300.0);
    // Once velocity.z falls negative, Q2 cancels waterjump immediately even if timer remains.
    swimmer.velocity.z = -10.0;
    step_character(
        &wj_world,
        &mut swimmer,
        &CharacterInput {
            msec: 20,
            ..Default::default()
        },
        &q2c,
    );
    assert_eq!(
        swimmer.waterjump_timer_ms, 0,
        "Q2 must cancel waterjump when vz < 0"
    );
}

// ---------------------------------------------------------------------------
// BALLISTIC & PUSHER PARITY TESTS
// ---------------------------------------------------------------------------

#[test]
fn ballistic_presets_q1q2_q3_and_wallbounce_parity() {
    let world = flat_floor_world(0.0);

    // 1. Q1/Q2 grenade (`backoff = 1.5`, stops at n.z > 0.7 && vz < 60).
    let p12 = BallisticProfile::grenade_bounce_1_5();
    let mut g12 = BallisticState::new(
        EntityId(10),
        None,
        vec3(0.0, 0.0, 10.0),
        vec3(100.0, 0.0, -200.0),
    );
    let r1 = step_ballistic(&world, &mut g12, &p12, 0.1);
    assert!(r1.bounced && !r1.stopped);
    // vz after gravity (-280) reflected by backoff 1.5 -> -280 - 1*(-280*1.5) = +140!
    assert!(
        (g12.velocity.z - 140.0).abs() < 1.0,
        "backoff=1.5 reflects -280 to +140, got {}",
        g12.velocity.z
    );
    // Low speed drop stops cleanly when vz < 60:
    let mut g12_slow = BallisticState::new(
        EntityId(11),
        None,
        vec3(0.0, 0.0, 2.0),
        vec3(10.0, 0.0, -20.0),
    );
    let r2 = step_ballistic(&world, &mut g12_slow, &p12, 0.1);
    assert!(r2.stopped && g12_slow.at_rest);

    // 2. Q3 grenade (`0.65` reflection scale, stops at n.z > 0.2 && speed < 40, `0.05` clearance).
    let p3 = BallisticProfile::grenade_bounce_half();
    let mut g3 = BallisticState::new(
        EntityId(12),
        None,
        vec3(0.0, 0.0, 10.0),
        vec3(100.0, 0.0, -200.0),
    );
    let r3 = step_ballistic(&world, &mut g3, &p3, 0.1);
    assert!(r3.bounced && !r3.stopped);
    assert!(
        (g3.velocity.x - 65.0).abs() < 1.0,
        "Q3 0.65 scale reduces vx 100->65, got {}",
        g3.velocity.x
    );
    assert!(
        g3.origin.z >= 0.04,
        "Q3 bounce applies 0.05 normal clearance, got {}",
        g3.origin.z
    );

    // 3. Unlimited wallbounce (`backoff = 2.0`, zero gravity, never stops).
    let mut box_world = UnifiedWorld::new();
    box_world.add_brush(PlanarBrush::from_aabb(
        vec3(50.0, -100.0, -100.0),
        vec3(100.0, 100.0, 100.0),
        ContentMask::SOLID,
        SurfaceFlags::NONE,
    ));
    box_world.add_brush(PlanarBrush::from_aabb(
        vec3(-100.0, -100.0, -100.0),
        vec3(-50.0, 100.0, 100.0),
        ContentMask::SOLID,
        SurfaceFlags::NONE,
    ));
    let wb = BallisticProfile::wallbounce();
    let mut laser = BallisticState::new(
        EntityId(13),
        None,
        vec3(0.0, 0.0, 0.0),
        vec3(600.0, 0.0, 0.0),
    );
    for _ in 0..10 {
        step_ballistic(&box_world, &mut laser, &wb, 0.1);
    }
    assert!(
        laser.bounces >= 4,
        "wallbounce must bounce repeatedly without stopping"
    );
    assert!(!laser.at_rest);
    assert!(
        (laser.velocity.x.abs() - 600.0).abs() < 1e-2,
        "wallbounce preserves speed"
    );
}

#[test]
fn pusher_carries_riders_and_rolls_back_atomically_on_obstruction() {
    let mut world = UnifiedWorld::new();
    // Low ceiling at z = 90 that will pinch Rider 2 (standing height 56u, top at origin.z + 32).
    world.add_brush(PlanarBrush::from_aabb(
        vec3(50.0, -100.0, 90.0),
        vec3(200.0, 100.0, 150.0),
        ContentMask::SOLID,
        SurfaceFlags::NONE,
    ));

    // Moving elevator platform: local [-100..200, -100..100, -16..0] at origin (0, 0, 20).
    let pusher_id = EntityId(50);
    let mut sm = InlineSubmodel::new(
        0,
        pusher_id,
        vec3(0.0, 0.0, 20.0),
        vec3(0.0, 0.0, 0.0),
        vec3(0.0, 0.0, 0.0),
    );
    sm.add_brush(PlanarBrush::from_aabb(
        vec3(-100.0, -100.0, -16.0),
        vec3(200.0, 100.0, 0.0),
        ContentMask::SOLID,
        SurfaceFlags::NONE,
    ));
    let sm_id = world.add_submodel(sm);

    let mut riders = vec![
        // Rider 1 in open air at x = 0, standing on platform top z = 20 -> origin.z = 44.
        PusherRider {
            id: EntityId(101),
            origin: vec3(0.0, 0.0, 44.0),
            angles: vec3(0.0, 0.0, 0.0),
            mins: vec3(-16.0, -16.0, -24.0),
            maxs: vec3(16.0, 16.0, 32.0),
            on_ground: true,
            ground_entity: Some(pusher_id),
            is_walker: true,
            pushable: true,
            nonsolid_or_trigger: false,
        },
        // Rider 2 under ceiling (z = 90) at x = 100, top currently at 44 + 32 = 76 (14u headroom).
        PusherRider {
            id: EntityId(102),
            origin: vec3(100.0, 0.0, 44.0),
            angles: vec3(0.0, 0.0, 0.0),
            mins: vec3(-16.0, -16.0, -24.0),
            maxs: vec3(16.0, 16.0, 32.0),
            on_ground: true,
            ground_entity: Some(pusher_id),
            is_walker: true,
            pushable: true,
            nonsolid_or_trigger: false,
        },
    ];

    let profile = PusherProfile::default();
    let mut ltime = 0.0f32;

    // Step 1: Move up +10u (within 14u headroom) -> succeeds and carries both riders!
    let rise_motion = PusherMotion {
        pusher_id,
        submodel_id: sm_id,
        linear_velocity: vec3(0.0, 0.0, 100.0),
        angular_velocity: vec3(0.0, 0.0, 0.0),
        dt: 0.1,
    };
    let res1 = step_pusher(
        &mut world,
        &rise_motion,
        &mut ltime,
        &profile,
        &mut riders,
        |_, _| BlockedResponse {
            crush_damage: 10.0,
            reverse: true,
        },
    );
    assert!(res1.moved && !res1.rolled_back && res1.blocked_by.is_none());
    assert!((ltime - 0.1).abs() < 1e-5);
    assert!((riders[0].origin.z - 54.0).abs() < 0.1);
    assert!((riders[1].origin.z - 54.0).abs() < 0.1);

    // Step 2: Try moving up +10u again -> Rider 2 hits ceiling at z=90 (only 4u headroom left)!
    // Must atomically roll back pusher (back to z=30, ltime=0.1) AND Rider 1 (back to z=54) AND invoke blocked callback!
    let mut blocked_called = false;
    let res2 = step_pusher(
        &mut world,
        &rise_motion,
        &mut ltime,
        &profile,
        &mut riders,
        |p, blocker| {
            blocked_called = true;
            assert_eq!(p, pusher_id);
            assert_eq!(blocker, EntityId(102));
            BlockedResponse {
                crush_damage: 25.0,
                reverse: true,
            }
        },
    );
    assert!(blocked_called);
    assert!(!res2.moved && res2.rolled_back);
    assert_eq!(res2.blocked_by, Some(EntityId(102)));
    assert_eq!(
        res2.blocked_response,
        Some(BlockedResponse {
            crush_damage: 25.0,
            reverse: true
        })
    );
    assert!((ltime - 0.1).abs() < 1e-5, "ltime must roll back on block");
    assert!(
        (world.submodel(sm_id).unwrap().origin.z - 30.0).abs() < 1e-4,
        "pusher origin must roll back"
    );
    assert!(
        (riders[0].origin.z - 54.0).abs() < 1e-4,
        "already-moved Rider 1 must roll back atomically"
    );
    assert!(
        (riders[1].origin.z - 54.0).abs() < 1e-4,
        "blocking Rider 2 must roll back atomically"
    );
}

// ---------------------------------------------------------------------------
// SIMULTANEOUS 5-ACTOR HETEROGENEOUS WORLD TICK INTEGRATION TEST
// ---------------------------------------------------------------------------

#[test]
fn five_heterogeneous_profiles_patches_rotated_submodels_pushers_and_projectiles_simultaneously() {
    let mut world = flat_floor_world(0.0);

    // 1. Subdivided quadratic Bezier arch at (200, 0, 0)
    world.add_patch(make_curved_arch_patch(200.0, 0.0, 0.0));

    // 2. Rotated inline submodel (45 deg yaw wall around pivot) at (300, 200, 0)
    let mut rot_sm = InlineSubmodel::new(
        0,
        EntityId(500),
        vec3(300.0, 200.0, 0.0),
        vec3(0.0, 45.0, 0.0),
        vec3(0.0, 0.0, 0.0),
    );
    rot_sm.add_brush(PlanarBrush::from_aabb(
        vec3(-8.0, -64.0, 0.0),
        vec3(8.0, 64.0, 128.0),
        ContentMask::SOLID,
        SurfaceFlags::NONE,
    ));
    world.add_submodel(rot_sm);

    // 3. Moving pusher platform at (0, 300, 20)
    let pusher_id = EntityId(501);
    let mut plat_sm = InlineSubmodel::new(
        1,
        pusher_id,
        vec3(0.0, 300.0, 20.0),
        vec3(0.0, 0.0, 0.0),
        vec3(0.0, 0.0, 0.0),
    );
    plat_sm.add_brush(PlanarBrush::from_aabb(
        vec3(-64.0, -64.0, -16.0),
        vec3(64.0, 64.0, 0.0),
        ContentMask::SOLID,
        SurfaceFlags::NONE,
    ));
    let plat_sm_id = world.add_submodel(plat_sm);

    // 4. Five actors with NQ, QW, Q2 Classic, Q2 Rerelease, and Q3 Arena profiles
    let profiles = [
        MoveProfile::netquake(),
        MoveProfile::quakeworld(),
        MoveProfile::q2_classic(),
        MoveProfile::q2_rerelease(),
        MoveProfile::q3_arena(),
    ];
    let mut actors = [
        CharacterState::new(EntityId(1), vec3(0.0, -200.0, 24.0), &profiles[0]),
        CharacterState::new(EntityId(2), vec3(0.0, -100.0, 24.0), &profiles[1]),
        CharacterState::new(EntityId(3), vec3(0.0, 0.0, 24.0), &profiles[2]),
        CharacterState::new(EntityId(4), vec3(0.0, 100.0, 24.0), &profiles[3]),
        CharacterState::new(EntityId(5), vec3(0.0, 450.0, 24.0), &profiles[4]),
    ];

    // 5. Rider on the moving pusher platform
    let mut riders = vec![PusherRider {
        id: EntityId(600),
        origin: vec3(0.0, 300.0, 44.0),
        angles: vec3(0.0, 0.0, 0.0),
        mins: vec3(-16.0, -16.0, -24.0),
        maxs: vec3(16.0, 16.0, 32.0),
        on_ground: true,
        ground_entity: Some(pusher_id),
        is_walker: true,
        pushable: true,
        nonsolid_or_trigger: false,
    }];
    let pusher_profile = PusherProfile::default();
    let mut pusher_ltime = 0.0f32;

    // 6. Three bouncing projectiles (Q1/Q2 grenade, Q3 grenade, unlimited wallbounce)
    let b_profiles = [
        BallisticProfile::grenade_bounce_1_5(),
        BallisticProfile::grenade_bounce_half(),
        BallisticProfile::wallbounce(),
    ];
    let mut projectiles = [
        BallisticState::new(
            EntityId(701),
            None,
            vec3(100.0, 0.0, 64.0),
            vec3(200.0, 0.0, -120.0),
        ),
        BallisticState::new(
            EntityId(702),
            None,
            vec3(100.0, 50.0, 64.0),
            vec3(200.0, 0.0, -120.0),
        ),
        BallisticState::new(
            EntityId(703),
            None,
            vec3(200.0, 200.0, 64.0),
            vec3(500.0, 0.0, 0.0),
        ),
    ];

    // Execute 20 simultaneous ticks (1.0 second total) in ONE UnifiedWorld!
    for _tick in 0..20 {
        // Step all 5 heterogeneous characters simultaneously
        for i in 0..5 {
            let input = CharacterInput {
                forward_move: if i == 4 { 127.0 } else { 300.0 },
                right_move: if i == 2 { 300.0 } else { 0.0 }, // Q2 Classic diagonal sprint test
                up_move: 0.0,
                view_angles: vec3(0.0, 0.0, 0.0),
                jump: false,
                crouch: false,
                msec: 50,
            };
            step_character(&world, &mut actors[i], &input, &profiles[i]);
        }

        // Step moving platform pusher
        let plat_motion = PusherMotion {
            pusher_id,
            submodel_id: plat_sm_id,
            linear_velocity: vec3(0.0, 0.0, 20.0),
            angular_velocity: vec3(0.0, 0.0, 0.0),
            dt: 0.05,
        };
        let pres = step_pusher(
            &mut world,
            &plat_motion,
            &mut pusher_ltime,
            &pusher_profile,
            &mut riders,
            |_, _| BlockedResponse::default(),
        );
        assert!(pres.moved);

        // Step all 3 ballistic projectiles
        for j in 0..3 {
            step_ballistic(&world, &mut projectiles[j], &b_profiles[j], 0.05);
        }
    }

    // Verify every single actor & object behaved according to its exact profile:
    // - All 5 characters advanced cleanly along +X on the shared floor
    for (idx, a) in actors.iter().enumerate() {
        assert!(
            a.origin.x > 100.0,
            "actor {idx} must advance along +X, got {}",
            a.origin.x
        );
        assert!(a.on_ground, "actor {idx} must stay grounded");
    }
    // - Actor 2 (Q2 Classic diagonal) stayed clamped to <= 300 u/s and quantized to 0.125 grid!
    let q2c_spd = (actors[2].velocity.x.powi(2) + actors[2].velocity.y.powi(2)).sqrt();
    assert!(
        q2c_spd <= 300.5,
        "Q2 Classic actor must clamp diagonal speed <= 300, got {q2c_spd}"
    );
    assert_eq!((actors[2].origin.x * 8.0).fract(), 0.0);
    // - Actor 4 (Q3 Arena) reached Q3 max speed ~320 u/s with integer-snapped velocity!
    assert!((actors[4].velocity.x - 320.0).abs() <= 1.0);
    assert_eq!(actors[4].velocity.x.fract(), 0.0);
    // - Pusher raised platform + rider by 20u/s * 1.0s = +20u (44 -> 64)
    assert!((riders[0].origin.z - 64.0).abs() < 0.25);
    // - Projectile 0 & 1 bounced off floor/Bezier arch, projectile 2 bounced off the 45-deg rotated submodel!
    assert!(projectiles[0].bounces >= 1, "Q1/Q2 grenade must bounce");
    assert!(projectiles[1].bounces >= 1, "Q3 grenade must bounce");
    assert!(
        projectiles[2].bounces >= 1 && projectiles[2].velocity.y.abs() > 100.0,
        "wallbounce projectile hitting 45-deg rotated submodel must deflect along Y, vel={:?}",
        projectiles[2].velocity
    );
}
