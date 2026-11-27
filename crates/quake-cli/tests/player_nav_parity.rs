// SPDX-License-Identifier: GPL-2.0-or-later
//! Wave 3 Parity Integration Suite:
//! (a) 1:1 `../qsrc` locomotion parity across `netquake`, `quakeworld`, `q2_classic`,
//!     `q2_n64`, `q2_rerelease`, and `q3_arena` through `player_controller.rs`
//!     backed by `quake_engine::physics::step_character` & `UnifiedWorld`;
//! (b) 6 concurrent player controllers with all 6 era `MoveProfile`s + a custom
//!     hybrid profile stepping simultaneously against the same world;
//! (c) `nav_graph.rs` unbounded multi-edge pathing (`Walk`, `Step`, `Jump`, `Drop`,
//!     `Ladder`, `Teleporter`, `Elevator`, `Swim`), monster vs bot capability filtering,
//!     KEX `.nav` binary roundtrip, `quake_bots::behavior::rerelease` bridge, and
//!     Q3 AAS / director waypoint import.

#[path = "../src/nav_graph.rs"]
pub mod nav_graph;
#[path = "../src/player_controller.rs"]
pub mod player_controller;

use nav_graph::{NavEdgeKind, NavGraph, NavNodeKind, NavScratch, NavTraversalCaps};
use player_controller::{PlayerController, PlayerInputState, WorldCollider};
use quake_bots::behavior::rerelease::nav::{NavLinkType, NavTraverseCaps};
use quake_bots::navigation::aas::{AasArea, AasAsset, AasReach, AasSetting};
use quake_bots::navigation::graph_build::TraceOutcome as BotTraceOutcome;
use quake_bots::navigation::nav::parse_kex_navigation;
use quake_bots::navigation::rerelease_path::{
    rerelease_path_to_goal, RereleasePathQuery, RereleasePathWorld,
};
use quake_bots::navigation::NavigationEdge;
use quake_contracts::content::GameFamily;
use quake_contracts::math::{bounds, vec3};
use quake_engine::contracts::{
    CharacterTraceShape, ContentMask, CrouchGate, EntityId, MoveProfile, SpatialQuery,
    SurfaceFlags, TraceProfile, WadingRule,
};
use quake_engine::spatial::{PatchSurface, PlanarBrush, UnifiedWorld};

fn make_flat_floor_world() -> WorldCollider {
    let mut world = UnifiedWorld::new();
    world.add_brush(PlanarBrush::from_aabb(
        vec3(-2048.0, -2048.0, -64.0),
        vec3(2048.0, 2048.0, 0.0),
        ContentMask::SOLID,
        SurfaceFlags::NONE,
    ));
    WorldCollider::from_unified(world)
}

#[test]
fn nq_vs_qw_parity_pitch_projection_water_accel_ankle_water_edge_friction_and_air_flymove() {
    // 1. NQ `SV_AirMove` pitch/3.0 wish projection vs QW `FlatNormalized`.
    let floor = make_flat_floor_world();
    let mut nq =
        PlayerController::with_profile(MoveProfile::netquake(), EntityId(1), [0.0, 0.0, 24.0], 0.0);
    let mut qw = PlayerController::with_profile(
        MoveProfile::quakeworld(),
        EntityId(2),
        [0.0, 0.0, 24.0],
        0.0,
    );
    nq.pitch = 85.0; // looking sharply down -> cos(85/3 deg) ~= 0.880 in NQ
    qw.pitch = 85.0; // FlatNormalized -> cos(0) == 1.0 in QW
    nq.on_ground = true;
    qw.on_ground = true;
    let mut fwd = PlayerInputState {
        forward: true,
        ..Default::default()
    };
    for _ in 0..4 {
        nq.step(1.0 / 72.0, &mut fwd, &floor);
        qw.step(1.0 / 72.0, &mut fwd, &floor);
    }
    assert!(
        qw.velocity[0] > nq.velocity[0] + 5.0,
        "QW FlatNormalized must accelerate faster than NQ pitch/3 projection when pitched 85 deg (qw={}, nq={})",
        qw.velocity[0],
        nq.velocity[0]
    );

    // 2. Zero water friction at ankle depth (`waterlevel == 1`) in both NQ and QW,
    //    and NQ scalar `newspeed` vs QW dot-product water accel at `waterlevel == 3`.
    let mut ankle_world = UnifiedWorld::new();
    ankle_world.add_brush(PlanarBrush::from_aabb(
        vec3(-512.0, -512.0, -64.0),
        vec3(512.0, 512.0, 0.0),
        ContentMask::SOLID,
        SurfaceFlags::NONE,
    ));
    // Water up to z = 2.0: feet at origin.z - 24 + 1 = 1.0 (in water -> wl=1), waist at +4.0 (dry!).
    ankle_world.add_brush(PlanarBrush::from_aabb(
        vec3(-512.0, -512.0, 0.0),
        vec3(512.0, 512.0, 2.0),
        ContentMask::WATER,
        SurfaceFlags::NONE,
    ));
    let ankle_col = WorldCollider::from_unified(ankle_world);
    let mut nq_ankle =
        PlayerController::with_profile(MoveProfile::netquake(), EntityId(3), [0.0, 0.0, 24.0], 0.0);
    let mut qw_ankle = PlayerController::with_profile(
        MoveProfile::quakeworld(),
        EntityId(4),
        [0.0, 0.0, 24.0],
        0.0,
    );
    let mut nq_dry =
        PlayerController::with_profile(MoveProfile::netquake(), EntityId(5), [0.0, 0.0, 24.0], 0.0);
    nq_ankle.velocity = [200.0, 0.0, 0.0];
    qw_ankle.velocity = [200.0, 0.0, 0.0];
    nq_dry.velocity = [200.0, 0.0, 0.0];
    let mut idle = PlayerInputState::default();
    nq_ankle.step(0.05, &mut idle, &ankle_col);
    qw_ankle.step(0.05, &mut idle, &ankle_col);
    nq_dry.step(0.05, &mut idle, &floor);
    assert_eq!(nq_ankle.waterlevel, 1);
    assert_eq!(qw_ankle.waterlevel, 1);
    assert!(
        (nq_ankle.velocity[0] - nq_dry.velocity[0]).abs() < 0.5,
        "NQ ankle water (wl=1) must apply ZERO extra water friction ({} vs dry {})",
        nq_ankle.velocity[0],
        nq_dry.velocity[0]
    );
    assert!(
        (qw_ankle.velocity[0] - nq_dry.velocity[0]).abs() < 0.5,
        "QW ankle water (wl=1) must apply ZERO extra water friction ({} vs dry {})",
        qw_ankle.velocity[0],
        nq_dry.velocity[0]
    );

    // 3. NQ scalar `newspeed` vs QW dot-product water accel when reversing underwater (`wl == 3`).
    let mut deep_water = UnifiedWorld::new();
    deep_water.add_brush(PlanarBrush::from_aabb(
        vec3(-512.0, -512.0, -512.0),
        vec3(512.0, 512.0, 512.0),
        ContentMask::WATER,
        SurfaceFlags::NONE,
    ));
    let deep_col = WorldCollider::from_unified(deep_water);
    let mut nq_swim =
        PlayerController::with_profile(MoveProfile::netquake(), EntityId(6), [0.0, 0.0, 0.0], 0.0);
    let mut qw_swim = PlayerController::with_profile(
        MoveProfile::quakeworld(),
        EntityId(7),
        [0.0, 0.0, 0.0],
        0.0,
    );
    // Moving backwards at -200 while pressing forward (+X):
    // NQ scalar `add = wishspeed - newspeed` caps accel severely, whereas QW dot `wish - (-170)` accelerates strongly!
    nq_swim.velocity = [-200.0, 0.0, 0.0];
    qw_swim.velocity = [-200.0, 0.0, 0.0];
    nq_swim.step(0.05, &mut fwd, &deep_col);
    qw_swim.step(0.05, &mut fwd, &deep_col);
    assert!(
        qw_swim.velocity[0] > nq_swim.velocity[0] + 15.0,
        "QW dot-product water accel must reverse direction faster than NQ scalar newspeed (qw={}, nq={})",
        qw_swim.velocity[0],
        nq_swim.velocity[0]
    );

    // 4. Waterjump swim button speeds `[100, 80, 50]` for water / slime / lava.
    for (mask, expected_vz) in [
        (ContentMask::WATER, 100.0f32),
        (ContentMask::SLIME, 80.0f32),
        (ContentMask::LAVA, 50.0f32),
    ] {
        let mut liq_world = UnifiedWorld::new();
        liq_world.add_brush(PlanarBrush::from_aabb(
            vec3(-512.0, -512.0, -512.0),
            vec3(512.0, 512.0, 512.0),
            mask,
            SurfaceFlags::NONE,
        ));
        let col = WorldCollider::from_unified(liq_world);
        let mut p = PlayerController::with_profile(
            MoveProfile::netquake(),
            EntityId(8),
            [0.0, 0.0, 0.0],
            0.0,
        );
        let mut jump_in = PlayerInputState {
            jump: true,
            ..Default::default()
        };
        p.step(1.0 / 72.0, &mut jump_in, &col);
        assert!(
            (p.velocity[2] - expected_vz).abs() < 25.0,
            "swim-up speed for {mask:?} should track {expected_vz} (got {})",
            p.velocity[2]
        );
    }

    // 5. Airborne QW `PM_FlyMove` does NOT step up mid-air over an 18u block (unlike Q2).
    let mut step_world = UnifiedWorld::new();
    step_world.add_brush(PlanarBrush::from_aabb(
        vec3(20.0, -128.0, 0.0),
        vec3(128.0, 128.0, 16.0),
        ContentMask::SOLID,
        SurfaceFlags::NONE,
    ));
    let step_col = WorldCollider::from_unified(step_world);
    let mut qw_air = PlayerController::with_profile(
        MoveProfile::quakeworld(),
        EntityId(9),
        [0.0, 0.0, 26.0], // airborne (no floor below), feet at z=2 -> colliding into 16u ledge at x=20
        0.0,
    );
    qw_air.velocity = [300.0, 0.0, 0.0];
    qw_air.step(0.05, &mut fwd, &step_col);
    assert!(
        qw_air.origin[2] < 30.0,
        "airborne QW must NOT step up onto 16u ledge mid-air (z={})",
        qw_air.origin[2]
    );

    // 6. NQ `SV_WallFriction` reduces tangential velocity when facing into a wall at an angle.
    let mut wall_world = UnifiedWorld::new();
    wall_world.add_brush(PlanarBrush::from_aabb(
        vec3(-512.0, -512.0, -64.0),
        vec3(512.0, 512.0, 0.0),
        ContentMask::SOLID,
        SurfaceFlags::NONE,
    ));
    wall_world.add_brush(PlanarBrush::from_aabb(
        vec3(17.0, -512.0, 0.0),
        vec3(64.0, 512.0, 128.0),
        ContentMask::SOLID,
        SurfaceFlags::NONE,
    ));
    let wall_col = WorldCollider::from_unified(wall_world);
    let mut nq_wall = PlayerController::with_profile(
        MoveProfile::netquake(),
        EntityId(10),
        [0.0, 0.0, 24.0],
        30.0, // looking mostly into the +X wall (dot(normal=(-1,0,0), fwd) + 0.5 < 0)
    );
    nq_wall.velocity = [200.0, 200.0, 0.0];
    nq_wall.on_ground = true;
    nq_wall.step(0.05, &mut idle, &wall_col);
    assert!(
        nq_wall.velocity[1] < 160.0,
        "NQ SV_WallFriction must cut tangential slide velocity against wall (vy={})",
        nq_wall.velocity[1]
    );

    // 7. NQ point-ray vs QW full-hull edge friction over a narrow 10u gap in the floor.
    let mut gap_world = UnifiedWorld::new();
    // Floor left of x=12 and right of x=24 -> 12u gap!
    // Point ray 16u ahead lands at x=16 (inside the gap -> NQ triggers edgefriction=2x!),
    // while QW full-hull (width 32u) spans [0..32] and still hits floor on both sides (no 2x)!
    gap_world.add_brush(PlanarBrush::from_aabb(
        vec3(-512.0, -512.0, -64.0),
        vec3(12.0, 512.0, 0.0),
        ContentMask::SOLID,
        SurfaceFlags::NONE,
    ));
    gap_world.add_brush(PlanarBrush::from_aabb(
        vec3(24.0, -512.0, -64.0),
        vec3(512.0, 512.0, 0.0),
        ContentMask::SOLID,
        SurfaceFlags::NONE,
    ));
    let gap_col = WorldCollider::from_unified(gap_world);
    let mut nq_edge = PlayerController::with_profile(
        MoveProfile::netquake(),
        EntityId(11),
        [0.0, 0.0, 24.0],
        0.0,
    );
    let mut qw_edge = PlayerController::with_profile(
        MoveProfile::quakeworld(),
        EntityId(12),
        [0.0, 0.0, 24.0],
        0.0,
    );
    nq_edge.velocity = [200.0, 0.0, 0.0];
    qw_edge.velocity = [200.0, 0.0, 0.0];
    nq_edge.on_ground = true;
    qw_edge.on_ground = true;
    nq_edge.step(0.05, &mut idle, &gap_col);
    qw_edge.step(0.05, &mut idle, &gap_col);
    assert!(
        nq_edge.velocity[0] < qw_edge.velocity[0] - 20.0,
        "NQ point-ray must trigger 2x edge friction over narrow gap while QW full-hull spans it (nq={}, qw={})",
        nq_edge.velocity[0],
        qw_edge.velocity[0]
    );
}

#[test]
fn q2_classic_vs_n64_vs_rerelease_parity() {
    let floor = make_flat_floor_world();

    // 1. Q2 Classic `1/8` (`0.125`) position quantization & `300 u/s` diagonal sprint clamp (no 424.26 u/s bug!).
    let mut q2c = PlayerController::with_profile(
        PlayerController::q2_classic_profile(),
        EntityId(1),
        [0.0, 0.0, 24.0],
        0.0,
    );
    let mut diag = PlayerInputState {
        forward: true,
        right: true,
        ..Default::default()
    };
    for _ in 0..60 {
        q2c.step(1.0 / 60.0, &mut diag, &floor);
    }
    let horiz_speed =
        (q2c.velocity[0] * q2c.velocity[0] + q2c.velocity[1] * q2c.velocity[1]).sqrt();
    assert!(
        horiz_speed <= 300.5,
        "Q2 Classic diagonal sprint must be clamped to 300 u/s, got {horiz_speed}"
    );
    for axis in q2c.origin {
        let q = (axis * 8.0).fract().abs();
        assert!(
            q < 1e-4 || (1.0 - q) < 1e-4,
            "Q2 Classic origin must quantize to 1/8 grid, got {axis}"
        );
    }

    // 2. Q2 Classic `PM_GoodPosition` eighth-grid unstick recovers from a 0.1u wall overlap.
    let mut wall_world = UnifiedWorld::new();
    wall_world.add_brush(PlanarBrush::from_aabb(
        vec3(16.0, -128.0, -64.0),
        vec3(64.0, 128.0, 128.0),
        ContentMask::SOLID,
        SurfaceFlags::NONE,
    ));
    let wall_col = WorldCollider::from_unified(wall_world);
    let mut stuck = PlayerController::with_profile(
        PlayerController::q2_classic_profile(),
        EntityId(2),
        [0.05, 0.0, 24.0], // overlaps wall at x=16 by 0.05u
        0.0,
    );
    let mut idle = PlayerInputState::default();
    stuck.step(1.0 / 60.0, &mut idle, &wall_col);
    assert!(
        stuck.origin[0] <= 0.0,
        "Q2 Classic eighth-grid nudge must unstick player out of wall (x={})",
        stuck.origin[0]
    );

    // 3. Crouch gates: Q2 Classic (GroundOnly) vs Q2R (GroundOrDryAir) vs Q2 N64 (Disabled).
    let mut q2c_air = PlayerController::with_profile(
        PlayerController::q2_classic_profile(),
        EntityId(3),
        [0.0, 0.0, 128.0],
        0.0,
    );
    let mut q2r_air = PlayerController::with_profile(
        PlayerController::q2_rerelease_profile(),
        EntityId(4),
        [0.0, 0.0, 128.0],
        0.0,
    );
    let mut q2_n64 =
        PlayerController::with_profile(MoveProfile::q2_n64(), EntityId(5), [0.0, 0.0, 24.0], 0.0);
    let mut crouch_in = PlayerInputState {
        crouch: true,
        ..Default::default()
    };
    q2c_air.step(1.0 / 60.0, &mut crouch_in, &floor);
    q2r_air.step(1.0 / 60.0, &mut crouch_in, &floor);
    q2_n64.step(1.0 / 60.0, &mut crouch_in, &floor);
    assert!(
        !q2c_air.crouched,
        "Q2 Classic must NOT initiate crouch mid-air"
    );
    assert!(
        q2r_air.crouched,
        "Q2 Rerelease MUST allow crouch in dry air"
    );
    assert!(
        !q2_n64.crouched,
        "Q2 N64 must disable crouching even on ground"
    );
    assert_eq!(q2_n64.move_profile.crouch_gate, CrouchGate::Disabled);

    // 4. Q2R waist-deep (`waterlevel == 2`) grounded wading allows jumping vs Q2 Classic swimming.
    let mut waist_world = UnifiedWorld::new();
    waist_world.add_brush(PlanarBrush::from_aabb(
        vec3(-512.0, -512.0, -64.0),
        vec3(512.0, 512.0, 0.0),
        ContentMask::SOLID,
        SurfaceFlags::NONE,
    ));
    // Water up to z = 30.0: feet (1) and waist (23) submerged -> wl=2, eye (46) dry!
    waist_world.add_brush(PlanarBrush::from_aabb(
        vec3(-512.0, -512.0, 0.0),
        vec3(512.0, 512.0, 30.0),
        ContentMask::WATER,
        SurfaceFlags::NONE,
    ));
    let waist_col = WorldCollider::from_unified(waist_world);
    let mut q2r_wade = PlayerController::with_profile(
        PlayerController::q2_rerelease_profile(),
        EntityId(6),
        [0.0, 0.0, 24.0],
        0.0,
    );
    let mut q2c_wade = PlayerController::with_profile(
        PlayerController::q2_classic_profile(),
        EntityId(7),
        [0.0, 0.0, 24.0],
        0.0,
    );
    q2r_wade.step(1.0 / 60.0, &mut idle, &waist_col);
    q2c_wade.step(1.0 / 60.0, &mut idle, &waist_col);
    assert_eq!(q2r_wade.waterlevel, 2);
    assert_eq!(q2c_wade.waterlevel, 2);
    assert!(
        q2r_wade.on_ground && !q2r_wade.in_water,
        "Q2R grounded waist wading must stay walkable"
    );
    let mut jump_in = PlayerInputState {
        jump: true,
        jump_pressed: true,
        ..Default::default()
    };
    let (_, q2r_jumped, _) = q2r_wade.step(1.0 / 60.0, &mut jump_in, &waist_col);
    let mut jump_in2 = PlayerInputState {
        jump: true,
        jump_pressed: true,
        ..Default::default()
    };
    let (_, q2c_jumped, _) = q2c_wade.step(1.0 / 60.0, &mut jump_in2, &waist_col);
    assert!(
        q2r_jumped,
        "Q2R must allow jumping while grounded in waist-deep water"
    );
    assert!(
        !q2c_jumped,
        "Q2 Classic enters swimming at waist depth instead of ground jump"
    );

    // 5. Q2 Classic `PMF_TIME_LAND` blocks jump on standing landing (`blocks_jump = true`)
    //    vs Q2R `trick_jump_ms` ramp boost (`64ms`).
    let mut q2c_land = PlayerController::with_profile(
        PlayerController::q2_classic_profile(),
        EntityId(8),
        [0.0, 0.0, 28.0],
        0.0,
    );
    q2c_land.velocity = [0.0, 0.0, -300.0];
    q2c_land.step(1.0 / 60.0, &mut idle, &floor);
    assert!(q2c_land.on_ground);
    assert!(
        q2c_land.land_timer > 0.0,
        "Q2 Classic standing heavy landing sets PMF_TIME_LAND"
    );
    let mut j_try = PlayerInputState {
        jump: true,
        jump_pressed: true,
        ..Default::default()
    };
    let (_, jumped_during_lockout, _) = q2c_land.step(1.0 / 60.0, &mut j_try, &floor);
    assert!(
        !jumped_during_lockout,
        "Q2 Classic PMF_TIME_LAND must block jump (`blocks_jump = true`)"
    );

    // Q2R trick jump: upward landing (`vz >= 100`, flat ground `normal.z >= 0.9`) opens `64ms` `trick_jump_timer`!
    let mut q2r_trick = PlayerController::with_profile(
        PlayerController::q2_rerelease_profile(),
        EntityId(9),
        [0.0, 0.0, 24.1],
        0.0,
    );
    q2r_trick.velocity = [200.0, 0.0, 140.0];
    q2r_trick.on_ground = false;
    q2r_trick.step(1.0 / 60.0, &mut idle, &floor);
    assert!(
        q2r_trick.trick_jump_timer > 0.0,
        "Q2R upward landing onto flat ground must arm trick_jump_timer (64ms)"
    );

    // 6. Q2 Classic `AddCurrents` ladder (`±25` lateral clamp) vs KEX Rerelease perpendicular strafing (`±75`).
    let mut ladder_world = UnifiedWorld::new();
    ladder_world.add_brush(PlanarBrush::from_aabb(
        vec3(16.5, -128.0, 0.0),
        vec3(40.0, 128.0, 256.0),
        ContentMask::LADDER,
        SurfaceFlags::LADDER,
    ));
    let ladder_col = WorldCollider::from_unified(ladder_world);
    let mut q2c_lad = PlayerController::with_profile(
        PlayerController::q2_classic_profile(),
        EntityId(10),
        [0.0, 0.0, 64.0],
        0.0,
    );
    let mut q2r_lad = PlayerController::with_profile(
        PlayerController::q2_rerelease_profile(),
        EntityId(11),
        [0.0, 0.0, 64.0],
        0.0,
    );
    let mut strafe_lad = PlayerInputState {
        right: true,
        jump: true,
        ..Default::default()
    };
    for _ in 0..25 {
        q2c_lad.step(1.0 / 60.0, &mut strafe_lad, &ladder_col);
        q2r_lad.step(1.0 / 60.0, &mut strafe_lad, &ladder_col);
    }
    assert!(q2c_lad.on_ladder && q2r_lad.on_ladder);
    assert!(
        q2c_lad.velocity[1].abs() <= 26.0,
        "Q2 Classic ladder lateral speed clamps to 25 (got vy={})",
        q2c_lad.velocity[1]
    );
    assert!(
        q2r_lad.velocity[1].abs() > 45.0,
        "Q2 Rerelease KEX ladder allows perpendicular strafing up to 75 u/s (got vy={})",
        q2r_lad.velocity[1]
    );
}

#[test]
fn q3_arena_parity_strafe_jump_on_landing_cmdscale_allsolid_capsule_and_bezier_patch() {
    let floor = make_flat_floor_world();

    // 1. Q3 `PMF_TIME_LAND` (250ms) does NOT block `PM_CheckJump` (`blocks_jump = false`) -> strafe-jump preserved!
    let mut q3 =
        PlayerController::with_profile(MoveProfile::q3_arena(), EntityId(1), [0.0, 0.0, 25.0], 0.0);
    q3.velocity = [320.0, 0.0, -300.0];
    let mut idle = PlayerInputState::default();
    q3.step(1.0 / 125.0, &mut idle, &floor);
    assert!(q3.on_ground, "Q3 player must land on floor");
    assert!(
        q3.land_timer > 0.2,
        "Q3 heavy landing sets 250ms PMF_TIME_LAND timer (got {})",
        q3.land_timer
    );
    let mut sj_in = PlayerInputState {
        forward: true,
        right: true,
        jump: true,
        jump_pressed: true,
        ..Default::default()
    };
    let (_, jumped, _) = q3.step(1.0 / 125.0, &mut sj_in, &floor);
    assert!(
        jumped,
        "Q3 PMF_TIME_LAND must NOT block PM_CheckJump so strafe-jumping works on the landing frame!"
    );
    assert_eq!(q3.velocity[0].fract(), 0.0, "Q3 snaps velocity to integers");

    // 2. Q3 `PM_CmdScale` 3D scaling normalizes diagonal speed to 320 u/s.
    let mut q3_diag =
        PlayerController::with_profile(MoveProfile::q3_arena(), EntityId(2), [0.0, 0.0, 24.0], 0.0);
    let mut diag = PlayerInputState {
        forward: true,
        right: true,
        ..Default::default()
    };
    for _ in 0..120 {
        q3_diag.step(1.0 / 125.0, &mut diag, &floor);
    }
    let diag_spd = (q3_diag.velocity[0].powi(2) + q3_diag.velocity[1].powi(2)).sqrt();
    assert!(
        (diag_spd - 320.0).abs() < 4.0,
        "Q3 PM_CmdScale diagonal speed must converge to ~320 u/s (got {diag_spd})"
    );

    // 3. Q3 `PM_CorrectAllSolid` 26-offset nudge rescues an embedded player.
    let mut wall_world = UnifiedWorld::new();
    wall_world.add_brush(PlanarBrush::from_aabb(
        vec3(15.0, -128.0, -64.0),
        vec3(64.0, 128.0, 128.0),
        ContentMask::SOLID,
        SurfaceFlags::NONE,
    ));
    wall_world.add_brush(PlanarBrush::from_aabb(
        vec3(-512.0, -512.0, -64.0),
        vec3(512.0, 512.0, 0.0),
        ContentMask::SOLID,
        SurfaceFlags::NONE,
    ));
    let wall_col = WorldCollider::from_unified(wall_world);
    let mut embedded = PlayerController::with_profile(
        MoveProfile::q3_arena(),
        EntityId(3),
        [0.5, 0.0, 24.0], // embedded 0.5u inside x=15 wall (maxs.x = 15)
        0.0,
    );
    embedded.step(1.0 / 125.0, &mut idle, &wall_col);
    assert!(
        embedded.origin[0] <= 0.0,
        "Q3 PM_CorrectAllSolid 26-offset nudge must push player clear of wall (x={})",
        embedded.origin[0]
    );

    // 4. Q3 quadratic Bezier patch collision + Capsule vs AABB trace option through `WorldCollider`.
    let mut patch_world = UnifiedWorld::new();
    // 3x3 flat-to-curved quadratic Bezier floor patch at z = 0 spanning [-128..128] in X and Y.
    let mut ctrl = Vec::with_capacity(9);
    for iy in 0..3 {
        let y = -128.0 + iy as f32 * 128.0;
        for ix in 0..3 {
            let x = -128.0 + ix as f32 * 128.0;
            ctrl.push(vec3(x, y, 0.0));
        }
    }
    patch_world.add_patch(PatchSurface::from_bezier(
        3,
        3,
        &ctrl,
        ContentMask::SOLID,
        SurfaceFlags::NONE,
    ));
    let patch_col = WorldCollider::from_unified(patch_world);

    let mut q3_aabb =
        PlayerController::with_profile(MoveProfile::q3_arena(), EntityId(4), [0.0, 0.0, 40.0], 0.0);
    let mut cap_profile = MoveProfile::q3_arena();
    cap_profile.trace_shape = CharacterTraceShape::Capsule;
    let mut q3_capsule =
        PlayerController::with_profile(cap_profile, EntityId(5), [32.0, 0.0, 40.0], 0.0);
    for _ in 0..60 {
        q3_aabb.step(1.0 / 125.0, &mut idle, &patch_col);
        q3_capsule.step(1.0 / 125.0, &mut idle, &patch_col);
    }
    assert!(
        q3_aabb.on_ground && (q3_aabb.origin[2] - 24.0).abs() < 1.0,
        "Q3 AABB player must stand solidly on subdivided Bezier patch (z={}, grounded={})",
        q3_aabb.origin[2],
        q3_aabb.on_ground
    );
    assert!(
        q3_capsule.on_ground && (q3_capsule.origin[2] - 24.0).abs() < 1.0,
        "Q3 Capsule player must stand solidly on subdivided Bezier patch (z={}, grounded={})",
        q3_capsule.origin[2],
        q3_capsule.on_ground
    );
}

#[test]
fn six_era_profiles_plus_custom_hybrid_step_concurrently_in_same_world() {
    let mut world = UnifiedWorld::new();
    world.add_brush(PlanarBrush::from_aabb(
        vec3(-2048.0, -2048.0, -64.0),
        vec3(2048.0, 2048.0, 0.0),
        ContentMask::SOLID,
        SurfaceFlags::NONE,
    ));
    let collider = WorldCollider::from_unified(world);

    let mut hybrid = MoveProfile::q3_arena();
    hybrid.max_speed = 420.0;
    hybrid.gravity = 500.0;
    hybrid.trace_shape = CharacterTraceShape::Capsule;
    hybrid.trick_jump_ms = 64;
    hybrid.wading_rule = WadingRule::GroundWadeAtWaist;
    hybrid.water_jump_button_speeds = Some([100.0, 80.0, 50.0]);

    let profiles = [
        ("netquake", MoveProfile::netquake()),
        ("quakeworld", MoveProfile::quakeworld()),
        ("q2_classic", PlayerController::q2_classic_profile()),
        ("q2_n64", MoveProfile::q2_n64()),
        ("q2_rerelease", PlayerController::q2_rerelease_profile()),
        ("q3_arena", MoveProfile::q3_arena()),
        ("custom_hybrid", hybrid),
    ];

    let mut players: Vec<(&str, PlayerController)> = profiles
        .into_iter()
        .enumerate()
        .map(|(idx, (label, profile))| {
            let y_lane = idx as f32 * 96.0;
            (
                label,
                PlayerController::with_profile(
                    profile,
                    EntityId((idx + 1) as u32),
                    [0.0, y_lane, 24.0],
                    0.0,
                ),
            )
        })
        .collect();

    // Step all 7 players concurrently for 80 ticks running forward.
    for _ in 0..80 {
        for (_, p) in &mut players {
            let mut inp = PlayerInputState {
                forward: true,
                ..Default::default()
            };
            p.step(1.0 / 60.0, &mut inp, &collider);
        }
    }

    for (label, p) in &players {
        assert!(p.on_ground, "{label} must stay grounded");
        assert!(
            p.origin[0] > 200.0,
            "{label} must advance along +X (x={})",
            p.origin[0]
        );
    }

    // Verify per-actor profile isolation in the same world:
    let q2c = &players[2].1;
    let q2n64 = &players[3].1;
    let q3 = &players[5].1;
    let hyb = &players[6].1;
    assert!(
        (q2c.velocity[0] - 300.0).abs() < 3.0,
        "Q2 Classic caps at 300 u/s (got {})",
        q2c.velocity[0]
    );
    assert!(
        (q3.velocity[0] - 320.0).abs() < 3.0 && q3.velocity[0].fract() == 0.0,
        "Q3 Arena caps at 320 u/s integer velocity (got {})",
        q3.velocity[0]
    );
    assert!(
        hyb.velocity[0] > 380.0,
        "Custom hybrid profile runs at 420 u/s alongside classic profiles (got {})",
        hyb.velocity[0]
    );
    assert_eq!(q2n64.move_profile.crouch_gate, CrouchGate::Disabled);

    // Now press crouch on all 7 simultaneously: NQ/QW/Q2N64 refuse crouch, Q2C/Q2R/Q3/Hybrid crouch!
    for (_, p) in &mut players {
        let mut c_in = PlayerInputState {
            crouch: true,
            ..Default::default()
        };
        p.step(1.0 / 60.0, &mut c_in, &collider);
    }
    assert!(!players[0].1.crouched, "NQ must not crouch");
    assert!(!players[1].1.crouched, "QW must not crouch");
    assert!(players[2].1.crouched, "Q2 Classic must crouch on ground");
    assert!(!players[3].1.crouched, "Q2 N64 must not crouch");
    assert!(players[4].1.crouched, "Q2 Rerelease must crouch");
    assert!(players[5].1.crouched, "Q3 Arena must crouch");
    assert!(players[6].1.crouched, "Custom hybrid must crouch");
}

struct OpenBotPathWorld;

impl RereleasePathWorld for OpenBotPathWorld {
    fn trace_point(
        &self,
        _start: quake_contracts::math::Vec3,
        end: quake_contracts::math::Vec3,
    ) -> BotTraceOutcome {
        BotTraceOutcome {
            fraction: 1.0,
            end,
            plane_normal_z: Some(1.0),
            start_solid: false,
            all_solid: false,
            hit_actor: None,
        }
    }

    fn edge_allowed(&self, _edge: &NavigationEdge) -> bool {
        true
    }
}

#[test]
fn nav_graph_unbounded_multi_edge_kex_nav_roundtrip_and_aas_director_bridge() {
    // 1. Unbounded graph size (zero arbitrary 256-node clamp!).
    let mut large_seeds = Vec::new();
    for i in 0..320 {
        let x = (i % 20) as f32 * 64.0;
        let y = (i / 20) as f32 * 64.0;
        large_seeds.push(([x, y, 24.0], NavNodeKind::Floor));
    }
    let big_graph = NavGraph::build(
        &large_seeds,
        ([0.0, 0.0, 0.0], [1280.0, 1024.0, 64.0]),
        &WorldCollider::empty(),
    );
    assert!(
        big_graph.node_count() >= 320,
        "NavGraph must NOT clamp nodes at 256 (got {})",
        big_graph.node_count()
    );

    // 2. Multi-edge graph covering Walk, Step, Jump, Drop, Ladder, Teleporter, Elevator, Swim
    //    and verifying monster vs bot capability filtering!
    let mut g = NavGraph::empty();
    let n0 = g.add_node([0.0, 0.0, 24.0], NavNodeKind::Spawn);
    let n1 = g.add_node([100.0, 0.0, 36.0], NavNodeKind::Floor);
    let n2 = g.add_node([200.0, 0.0, 72.0], NavNodeKind::Floor);
    let n3 = g.add_node([300.0, 0.0, 24.0], NavNodeKind::Ladder);
    let n4 = g.add_node([300.0, 0.0, 180.0], NavNodeKind::Ladder);
    let n5 = g.add_node([420.0, 0.0, 180.0], NavNodeKind::Elevator);
    let n6 = g.add_node([420.0, 0.0, 320.0], NavNodeKind::Teleporter);
    let n7 = g.add_node([900.0, 0.0, 320.0], NavNodeKind::Water);
    let n8 = g.add_node([1020.0, 0.0, 320.0], NavNodeKind::Pickup);

    // Fast bot path uses Step -> Jump -> Drop -> Ladder -> Elevator -> Teleporter -> Swim:
    g.add_directed_edge(n0, n1, 105.0, NavEdgeKind::Step);
    g.add_directed_edge(n1, n2, 120.0, NavEdgeKind::Jump);
    g.add_directed_edge(n2, n3, 110.0, NavEdgeKind::Drop);
    g.add_directed_edge(n3, n4, 160.0, NavEdgeKind::Ladder);
    g.add_directed_edge(n4, n5, 120.0, NavEdgeKind::Walk);
    g.add_directed_edge(n5, n6, 140.0, NavEdgeKind::Elevator);
    g.add_directed_edge(n6, n7, 1.0, NavEdgeKind::Teleporter);
    g.add_directed_edge(n7, n8, 125.0, NavEdgeKind::Swim);

    // Long ground-only monster detour: n0 -> m1 -> n8 (pure Walk edges, high cost 2500).
    let m1 = g.add_node([500.0, 400.0, 24.0], NavNodeKind::Floor);
    g.add_directed_edge(n0, m1, 1250.0, NavEdgeKind::Walk);
    g.add_directed_edge(m1, n8, 1250.0, NavEdgeKind::Walk);

    let mut scratch = NavScratch::new();
    let bot_route = g
        .find_route(
            [0.0, 0.0, 24.0],
            [1020.0, 0.0, 320.0],
            &NavTraversalCaps::bot_default(),
            &mut scratch,
        )
        .expect("bot route must exist");
    assert!(
        bot_route.total_cost < 1000.0,
        "bot should take multi-edge shortcut (cost={})",
        bot_route.total_cost
    );
    let kinds: Vec<NavEdgeKind> = bot_route.steps.iter().filter_map(|s| s.edge_kind).collect();
    assert!(kinds.contains(&NavEdgeKind::Ladder));
    assert!(kinds.contains(&NavEdgeKind::Elevator));
    assert!(kinds.contains(&NavEdgeKind::Teleporter));
    assert!(kinds.contains(&NavEdgeKind::Swim));

    let monster_route = g
        .find_route(
            [0.0, 0.0, 24.0],
            [1020.0, 0.0, 320.0],
            &NavTraversalCaps::monster_ground(),
            &mut scratch,
        )
        .expect("ground monster detour must exist");
    assert!(
        monster_route.steps.iter().any(|s| s.node == m1),
        "ground monster must avoid ladders/teleporters/swim and take walk detour"
    );

    // 3. KEX `.nav` binary roundtrip (`to_kex_nav_bytes` -> `parse_kex_navigation` -> `from_kex_nav_bytes`).
    let kex_bytes = g.to_kex_nav_bytes("test_arena.nav");
    let parsed_kex = parse_kex_navigation(&kex_bytes, "test_arena.nav")
        .expect("exported NAV3 v6 bytes must parse cleanly via quake-bots");
    assert_eq!(parsed_kex.nodes.len(), g.node_count());
    let imported = NavGraph::from_kex_nav_bytes(&kex_bytes, "test_arena.nav")
        .expect("from_kex_nav_bytes must succeed");
    assert_eq!(imported.node_count(), g.node_count());
    let imported_route = imported
        .find_route(
            [0.0, 0.0, 24.0],
            [1020.0, 0.0, 320.0],
            &NavTraversalCaps::bot_default(),
            &mut scratch,
        )
        .expect("imported KEX nav graph must remain routable");
    let imported_kinds: Vec<NavEdgeKind> = imported_route
        .steps
        .iter()
        .filter_map(|s| s.edge_kind)
        .collect();
    assert!(imported_kinds.contains(&NavEdgeKind::Ladder));
    assert!(imported_kinds.contains(&NavEdgeKind::Elevator));
    assert!(imported_kinds.contains(&NavEdgeKind::Teleporter));
    assert!(imported_kinds.contains(&NavEdgeKind::Swim));

    // 4. `quake_bots::behavior::rerelease::nav` bridge + `rerelease_path_to_goal`.
    let rr_nodes = imported.rerelease_nodes();
    assert_eq!(rr_nodes.len(), imported.node_count());
    let rr_caps = NavTraverseCaps::default_caps();
    let rr_path = imported
        .plan_rerelease_path(
            [0.0, 0.0, 24.0],
            [1020.0, 0.0, 320.0],
            &rr_caps,
            &mut scratch,
        )
        .expect("rerelease NavPath bridge must succeed");
    assert!(
        rr_path
            .links
            .iter()
            .flatten()
            .any(|l| l.link_type == NavLinkType::Teleport as i32),
        "rerelease NavPath must preserve Teleport link metadata"
    );

    let (bot_nodes, bot_edges) = imported.to_bot_navigation_graph();
    let rr_query = RereleasePathQuery {
        start: vec3(0.0, 0.0, 24.0),
        goal: vec3(1020.0, 0.0, 320.0),
        flags: 0xFFFF,
        move_distance: 16.0,
        ignore_node_flags: true,
        min_height: 128.0,
        max_height: 128.0,
        radius: 512.0,
        drop_height: 0.0,
        jump_height: 0.0,
    };
    let rr_info = rerelease_path_to_goal(&bot_nodes, &bot_edges, &OpenBotPathWorld, &rr_query);
    assert!(
        !rr_info.points.is_empty(),
        "quake_bots::navigation::rerelease_path_to_goal must route over exported NavGraph (code={})",
        rr_info.code
    );

    // 5. Q3 Director entity waypoint bridge & Q3 AAS multi-edge import.
    let entities = r#"
{ "classname" "info_player_deathmatch" "origin" "0 0 24" }
{ "classname" "trigger_teleport" "origin" "128 0 24" "target" "tele1" }
{ "classname" "misc_teleporter_dest" "origin" "960 0 24" "targetname" "tele1" }
{ "classname" "func_plat" "origin" "960 128 24" "height" "128" }
"#;
    let dir_graph = NavGraph::from_director_entities(
        entities,
        ([-64.0, -64.0, 0.0], [1024.0, 256.0, 256.0]),
        &WorldCollider::empty(),
    );
    assert!(
        dir_graph
            .nodes()
            .iter()
            .flat_map(|n| n.edges.iter())
            .any(|e| e.kind == NavEdgeKind::Teleporter),
        "director entity bridge must emit Teleporter edge"
    );
    assert!(
        dir_graph
            .nodes()
            .iter()
            .flat_map(|n| n.edges.iter())
            .any(|e| e.kind == NavEdgeKind::Elevator),
        "director entity bridge must emit Elevator edge"
    );

    // Synthetic Q3 AAS with Ladder (6), Swim (8), Teleport (10), Elevator (11) reachabilities.
    let dummy_area = |num: i32, x: f32, z: f32| AasArea {
        number: num,
        face_count: 0,
        first_face: 0,
        bounds: bounds(
            vec3(x - 16.0, -16.0, z - 24.0),
            vec3(x + 16.0, 16.0, z + 32.0),
        ),
        center: vec3(x, 0.0, z),
    };
    let aas = AasAsset {
        source: "synthetic.aas".to_string(),
        version: 4,
        bsp_checksum: 0,
        lumps: Vec::new(),
        bboxes: Vec::new(),
        vertices: Vec::new(),
        planes: Vec::new(),
        edges: Vec::new(),
        edge_indexes: Vec::new(),
        faces: Vec::new(),
        face_indexes: Vec::new(),
        areas: vec![
            dummy_area(0, 0.0, 0.0),
            dummy_area(1, 0.0, 24.0),
            dummy_area(2, 0.0, 160.0),
            dummy_area(3, 128.0, 160.0),
            dummy_area(4, 640.0, 160.0),
            dummy_area(5, 640.0, 300.0),
        ],
        settings: vec![
            AasSetting {
                contents: 0,
                flags: 0,
                presence: 0,
                cluster: 0,
                cluster_area: 0,
                reach_count: 0,
                first_reach: 0,
            },
            AasSetting {
                contents: 256,
                flags: 0,
                presence: 1,
                cluster: 1,
                cluster_area: 1,
                reach_count: 1,
                first_reach: 0,
            },
            AasSetting {
                contents: 32,
                flags: 0,
                presence: 1,
                cluster: 1,
                cluster_area: 2,
                reach_count: 1,
                first_reach: 1,
            },
            AasSetting {
                contents: 64,
                flags: 0,
                presence: 1,
                cluster: 1,
                cluster_area: 3,
                reach_count: 1,
                first_reach: 2,
            },
            AasSetting {
                contents: 0,
                flags: 0,
                presence: 1,
                cluster: 1,
                cluster_area: 4,
                reach_count: 1,
                first_reach: 3,
            },
            AasSetting {
                contents: 0,
                flags: 0,
                presence: 1,
                cluster: 1,
                cluster_area: 5,
                reach_count: 1,
                first_reach: 4,
            },
        ],
        reachability: vec![
            AasReach {
                area: 2,
                face: 0,
                edge: 0,
                start: vec3(0.0, 0.0, 24.0),
                end: vec3(0.0, 0.0, 160.0),
                travel_type: 6,
                travel_time: 50,
                padding: 0,
            },
            AasReach {
                area: 3,
                face: 0,
                edge: 0,
                start: vec3(0.0, 0.0, 160.0),
                end: vec3(128.0, 0.0, 160.0),
                travel_type: 8,
                travel_time: 40,
                padding: 0,
            },
            AasReach {
                area: 4,
                face: 0,
                edge: 0,
                start: vec3(128.0, 0.0, 160.0),
                end: vec3(640.0, 0.0, 160.0),
                travel_type: 10,
                travel_time: 10,
                padding: 0,
            },
            AasReach {
                area: 5,
                face: 0,
                edge: 0,
                start: vec3(640.0, 0.0, 160.0),
                end: vec3(640.0, 0.0, 300.0),
                travel_type: 11,
                travel_time: 60,
                padding: 0,
            },
            AasReach {
                area: 1,
                face: 0,
                edge: 0,
                start: vec3(640.0, 0.0, 300.0),
                end: vec3(0.0, 0.0, 24.0),
                travel_type: 7,
                travel_time: 80,
                padding: 0,
            },
        ],
        nodes: Vec::new(),
        portals: Vec::new(),
        portal_indexes: Vec::new(),
        clusters: Vec::new(),
    };
    let aas_graph = NavGraph::from_aas(&aas);
    let aas_route = aas_graph
        .find_route(
            [0.0, 0.0, 24.0],
            [640.0, 0.0, 300.0],
            &NavTraversalCaps::bot_default(),
            &mut scratch,
        )
        .expect("AAS multi-edge route must succeed");
    let aas_kinds: Vec<NavEdgeKind> = aas_route.steps.iter().filter_map(|s| s.edge_kind).collect();
    assert_eq!(
        aas_kinds,
        vec![
            NavEdgeKind::Ladder,
            NavEdgeKind::Swim,
            NavEdgeKind::Teleporter,
            NavEdgeKind::Elevator
        ]
    );
    assert!(
        dir_graph.node_count() >= 4
            && WorldCollider::empty()
                .trace(
                    vec3(0.0, 0.0, 0.0),
                    vec3(10.0, 0.0, 0.0),
                    &TraceProfile::point(ContentMask::MASK_SOLID)
                )
                .fraction
                == 1.0
    );
}

#[test]
fn camera_bob_roll_death_cam_and_damage_kick_parity() {
    let floor = make_flat_floor_world();

    // 1. `apply_damage_kick` sibling API + Q2 heavy fall-damage kick (`p_view.c:547-564`).
    let mut q1_dmg = PlayerController::new(GameFamily::Q1, [0.0, 0.0, 24.0], 0.0);
    q1_dmg.apply_damage_kick(30.0, 10.0, Some([0.0, -100.0, 24.0]));
    assert!(q1_dmg.dmg_time > 0.4 && q1_dmg.dmg_roll.abs() > 1.0);
    assert!(q1_dmg.view_roll().abs() > 1.0);

    let mut q2_fall = PlayerController::new(GameFamily::Q2, [0.0, 0.0, 30.0], 0.0);
    q2_fall.velocity = [0.0, 0.0, -650.0]; // delta = 650^2 * 0.0001 = 42.25 > 30
    let mut idle = PlayerInputState::default();
    q2_fall.step(1.0 / 60.0, &mut idle, &floor);
    assert!(q2_fall.on_ground, "Q2 player must land from heavy fall");
    assert!(
        q2_fall.dmg_time > 0.0 && q2_fall.dmg_pitch.abs() > 0.0,
        "Q2 heavy fall (delta > 30) must invoke apply_damage_kick (dmg_time={}, dmg_pitch={})",
        q2_fall.dmg_time,
        q2_fall.dmg_pitch
    );

    // 2a. Q1 vs QW `V_CalcBob` mid-air behavior (`WinQuake/view.c:112-136`, `QW/client/view.c:120-121`).
    let mut nq = PlayerController::with_movement(GameFamily::Q1, false, [0.0, 0.0, 24.0], 0.0);
    let mut qw = PlayerController::with_movement(GameFamily::Q1, true, [0.0, 0.0, 24.0], 0.0);
    let mut run = PlayerInputState {
        forward: true,
        ..Default::default()
    };
    for _ in 0..18 {
        nq.step(1.0 / 72.0, &mut run, &floor);
        qw.step(1.0 / 72.0, &mut run, &floor);
    }
    let qw_bob_before_jump = qw.interpolated_eye_origin(1.0)[2] - (qw.origin[2] + 22.0);
    assert!(
        qw_bob_before_jump.abs() > 0.05,
        "QW grounded bob should be non-zero before jumping"
    );
    let mut jump = PlayerInputState {
        forward: true,
        jump: true,
        jump_pressed: true,
        ..Default::default()
    };
    nq.step(1.0 / 72.0, &mut jump, &floor);
    qw.step(1.0 / 72.0, &mut jump, &floor);
    assert!(!nq.on_ground && !qw.on_ground);
    let nq_air_1 = nq.interpolated_eye_origin(1.0)[2] - (nq.origin[2] + 22.0);
    let qw_air_1 = qw.interpolated_eye_origin(1.0)[2] - (qw.origin[2] + 22.0);
    for _ in 0..8 {
        nq.step(1.0 / 72.0, &mut run, &floor);
        qw.step(1.0 / 72.0, &mut run, &floor);
    }
    assert!(!nq.on_ground && !qw.on_ground);
    let nq_air_2 = nq.interpolated_eye_origin(1.0)[2] - (nq.origin[2] + 22.0);
    let qw_air_2 = qw.interpolated_eye_origin(1.0)[2] - (qw.origin[2] + 22.0);
    assert!(
        (nq_air_2 - nq_air_1).abs() > 0.1,
        "NetQuake V_CalcBob must continue oscillating mid-air ({nq_air_1} -> {nq_air_2})"
    );
    assert!(
        qw_air_1.abs() > 0.05 && (qw_air_2 - qw_air_1).abs() < 1e-4,
        "QuakeWorld V_CalcBob must freeze airborne bob without snapping to 0 ({qw_air_1} vs {qw_air_2})"
    );

    // 2b. Q2 `SV_CalcViewOffset` rectified bob + run_pitch/bob_pitch + SV_CalcRoll.
    let mut q2_bob = PlayerController::new(GameFamily::Q2, [0.0, 0.0, 24.0], 0.0);
    let mut q2_run = PlayerInputState {
        forward: true,
        right: true,
        ..Default::default()
    };
    let mut saw_positive_bob = false;
    for _ in 0..30 {
        q2_bob.step(1.0 / 60.0, &mut q2_run, &floor);
        let eye_bob = q2_bob.interpolated_eye_origin(1.0)[2] - (q2_bob.origin[2] + 22.0);
        assert!(
            (-1e-4..=6.01).contains(&eye_bob),
            "Q2 rectified vertical bob must lie in [0, 6] (got {eye_bob})"
        );
        if eye_bob > 0.1 {
            saw_positive_bob = true;
        }
    }
    assert!(
        saw_positive_bob,
        "Q2 running must produce positive rectified bob"
    );
    assert!(
        q2_bob.view_pitch().abs() > 0.2,
        "Q2 view_pitch() must include run_pitch + bob_pitch (got {})",
        q2_bob.view_pitch()
    );
    assert!(
        q2_bob.view_roll().abs() > 0.5,
        "Q2 view_roll() must include SV_CalcRoll + run_roll + bob_roll (got {})",
        q2_bob.view_roll()
    );

    // 2c. Q3 `bobCycle` input gate & reset on stop (`bg_pmove.c:1347-1404`).
    let mut q3_bob = PlayerController::new(GameFamily::Q3, [0.0, 0.0, 24.0], 0.0);
    let mut q3_run = PlayerInputState {
        forward: true,
        ..Default::default()
    };
    for _ in 0..40 {
        q3_bob.step(1.0 / 125.0, &mut q3_run, &floor);
    }
    assert!(
        q3_bob.bob_phase > 0.5,
        "Q3 bob_phase must advance when move input is held"
    );
    let phase_at_release = q3_bob.bob_phase;
    q3_bob.step(1.0 / 125.0, &mut idle, &floor);
    assert!(
        (q3_bob.bob_phase - phase_at_release).abs() < 1e-5,
        "Q3 bob_phase must NOT advance without fmove/smove input"
    );
    for _ in 0..120 {
        q3_bob.step(1.0 / 125.0, &mut idle, &floor);
    }
    assert_eq!(
        q3_bob.bob_phase, 0.0,
        "Q3 bob_phase must reset to 0 when stopped (xyspeed < 5)"
    );

    // 3. Death cameras for Q1, QW, Q2, and Q3.
    let mut dead_nq =
        PlayerController::with_movement(GameFamily::Q1, false, [0.0, 0.0, 100.0], 0.0);
    let mut dead_qw = PlayerController::with_movement(GameFamily::Q1, true, [0.0, 0.0, 100.0], 0.0);
    let mut dead_q2 = PlayerController::new(GameFamily::Q2, [0.0, 0.0, 100.0], 0.0);
    let mut dead_q3 = PlayerController::new(GameFamily::Q3, [0.0, 0.0, 100.0], 0.0);
    for p in [&mut dead_nq, &mut dead_qw, &mut dead_q2, &mut dead_q3] {
        p.is_dead = true;
    }
    assert_eq!(dead_nq.interpolated_eye_origin(1.0)[2], 92.0);
    assert_eq!(dead_nq.view_roll(), 80.0);
    assert_eq!(dead_qw.interpolated_eye_origin(1.0)[2], 84.0);
    assert_eq!(dead_qw.view_roll(), 80.0);
    assert_eq!(dead_q2.interpolated_eye_origin(1.0)[2], 98.0);
    assert_eq!(dead_q2.view_pitch(), -15.0);
    assert_eq!(dead_q2.view_roll(), 40.0);
    assert_eq!(dead_q3.interpolated_eye_origin(1.0)[2], 84.0);
    assert_eq!(dead_q3.view_pitch(), -15.0);
    assert_eq!(dead_q3.view_roll(), 40.0);
}

#[test]
fn q3_crash_land_knockback_no_overwrite_and_q2_q3_footstep_suppression() {
    let floor = make_flat_floor_world();
    let mut idle = PlayerInputState::default();

    // 4a. Q3 light landing (110 u/s in 70..180 u/s) triggers `landed_impact_speed` and resets `bob_phase`.
    let mut q3_light = PlayerController::new(GameFamily::Q3, [0.0, 0.0, 24.5], 0.0);
    q3_light.bob_phase = 2.5;
    q3_light.velocity = [0.0, 0.0, -110.0];
    q3_light.step(1.0 / 125.0, &mut idle, &floor);
    assert!(q3_light.on_ground);
    assert!(
        q3_light.landed_impact_speed >= 100.0,
        "Q3 light landing (110 u/s) must record landed_impact_speed >= 70 (got {})",
        q3_light.landed_impact_speed
    );
    assert_eq!(
        q3_light.bob_phase, 0.0,
        "Q3 PM_CrashLand must reset bob_phase to 0"
    );

    // Q3 landing uses landing-frame pre-impact velocity, NOT stale latched peak `air_fall_speed`.
    let mut q3_slowed = PlayerController::new(GameFamily::Q3, [0.0, 0.0, 200.0], 0.0);
    q3_slowed.velocity = [0.0, 0.0, -550.0];
    q3_slowed.step(1.0 / 125.0, &mut idle, &floor); // latches peak fall speed mid-air
    q3_slowed.origin = [0.0, 0.0, 24.3];
    q3_slowed.velocity = [0.0, 0.0, -45.0]; // slowed right before touchdown (< 70 u/s)
    q3_slowed.step(1.0 / 125.0, &mut idle, &floor);
    assert!(q3_slowed.on_ground);
    assert_eq!(
        q3_slowed.landed_impact_speed, 0.0,
        "Q3 landing must use landing-frame pre-impact speed, not stale peak air_fall_speed"
    );

    // 4b. Q3 `apply_knockback` (`g_combat.c:920`) sets timer on `mag > 0` and does NOT overwrite active timer.
    let mut q3_kb = PlayerController::new(GameFamily::Q3, [0.0, 0.0, 24.0], 0.0);
    q3_kb.apply_knockback([10.0, 0.0, 0.0]);
    assert!(
        (q3_kb.knockback_timer - 0.05).abs() < 1e-4,
        "small knockback (mag > 0) must clamp to 50ms"
    );
    q3_kb.apply_knockback([500.0, 0.0, 0.0]);
    assert!(
        (q3_kb.knockback_timer - 0.05).abs() < 1e-4,
        "active knockback_timer must NOT be overwritten (g_combat.c:920)"
    );

    // 5. Q2 & Q3 stealth-walk and crouch footstep suppression (`p_view.c:803`, `bg_pmove.c:1347-1399`).
    let mut q2_walk = PlayerController::new(GameFamily::Q2, [0.0, 0.0, 24.0], 0.0);
    let mut q2_crouch = PlayerController::new(GameFamily::Q2, [0.0, 0.0, 24.0], 0.0);
    let mut q2_run = PlayerController::new(GameFamily::Q2, [0.0, 0.0, 24.0], 0.0);
    let mut walk_in = PlayerInputState {
        forward: true,
        walk: true,
        ..Default::default()
    };
    let mut crouch_in = PlayerInputState {
        forward: true,
        crouch: true,
        ..Default::default()
    };
    let mut run_in = PlayerInputState {
        forward: true,
        ..Default::default()
    };
    let (mut q2_walk_steps, mut q2_crouch_steps, mut q2_run_steps) = (0, 0, 0);
    for _ in 0..80 {
        if q2_walk.step(1.0 / 60.0, &mut walk_in, &floor).2 {
            q2_walk_steps += 1;
        }
        if q2_crouch.step(1.0 / 60.0, &mut crouch_in, &floor).2 {
            q2_crouch_steps += 1;
        }
        if q2_run.step(1.0 / 60.0, &mut run_in, &floor).2 {
            q2_run_steps += 1;
        }
    }
    assert_eq!(q2_walk_steps, 0, "Q2 walk (<=225 u/s) must be silent");
    assert_eq!(q2_crouch_steps, 0, "Q2 crouch must be silent");
    assert!(
        q2_run_steps > 0,
        "Q2 full run (>225 u/s) must emit footsteps"
    );

    let mut q3_walk = PlayerController::new(GameFamily::Q3, [0.0, 0.0, 24.0], 0.0);
    let mut q3_crouch = PlayerController::new(GameFamily::Q3, [0.0, 0.0, 24.0], 0.0);
    let mut q3_run = PlayerController::new(GameFamily::Q3, [0.0, 0.0, 24.0], 0.0);
    let (mut q3_walk_steps, mut q3_crouch_steps, mut q3_run_steps) = (0, 0, 0);
    for _ in 0..160 {
        if q3_walk.step(1.0 / 125.0, &mut walk_in, &floor).2 {
            q3_walk_steps += 1;
        }
        if q3_crouch.step(1.0 / 125.0, &mut crouch_in, &floor).2 {
            q3_crouch_steps += 1;
        }
        if q3_run.step(1.0 / 125.0, &mut run_in, &floor).2 {
            q3_run_steps += 1;
        }
    }
    assert_eq!(q3_walk_steps, 0, "Q3 +walk must be silent");
    assert_eq!(q3_crouch_steps, 0, "Q3 crouch must be silent");
    assert!(q3_run_steps > 0, "Q3 full run must emit footsteps");
}
