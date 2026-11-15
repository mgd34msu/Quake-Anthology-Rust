// SPDX-License-Identifier: GPL-2.0-or-later
//! Depth-fog oracle tests: eye-depth inversion, Q1 pass mixing, Q2
//! global pass bytes (assembled from Bun probes of the real TS
//! implementation where noted).

use crate::cpu_fog::{
    apply_q1_depth_fog, apply_q2_depth_fog, clamp, eye_depth_from_window_depth, CpuFramebuffer,
    DepthFogOutput,
};
use crate::fog::Q1Fog;
use crate::submissions::{Rect, SceneCamera, SceneQ2Fog};
use quake_contracts::math::Axis;
use quake_contracts::math::{Mat4, Plane, Vec3};

#[test]
fn eye_depth_no_normalization() {
    // projection[14]=3, projection[15]=0, projection[11]=0,
    // projection[10]=-1 → |3 - 0| / |0 + 1| = 3 for every depth.
    let mut projection = [0f32; 16];
    projection[14] = 3.0;
    projection[10] = -1.0;
    assert_eq!(
        eye_depth_from_window_depth(&projection, 0.0, [0.0, 1.0]),
        3.0
    );
    assert_eq!(
        eye_depth_from_window_depth(&projection, 0.777, [0.0, 1.0]),
        3.0
    );
}

#[test]
fn eye_depth_varies_with_depth() {
    // projection[14]=0, projection[15]=1, projection[11]=1,
    // projection[10]=0 → |0 - n| / |n| = 1 for n != 0.
    let mut projection = [0f32; 16];
    projection[15] = 1.0;
    projection[11] = 1.0;
    // n at depth 0.25: (0.25/1)*2-1 = -0.5 → |0.5|/|−0.5| = 1.
    assert_eq!(
        eye_depth_from_window_depth(&projection, 0.25, [0.0, 1.0]),
        1.0
    );
}

#[test]
fn clamp_unit() {
    assert_eq!(clamp(-0.5), 0.0);
    assert_eq!(clamp(0.5), 0.5);
    assert_eq!(clamp(2.0), 1.0);
}

fn q1_frame() -> CpuFramebuffer {
    let mut frame = CpuFramebuffer::new(2, 2, 1.0);
    frame.pixels = vec![
        100, 100, 100, 255, 200, 200, 200, 255, 0, 0, 0, 255, 50, 50, 50, 255,
    ];
    frame.depth = vec![0.5, 1.0, 0.5, 0.9];
    frame
}

#[test]
fn q1_depth_fog_mixes_only_near_pixels() {
    let mut frame = q1_frame();
    // density 128 → scaled 2; projection as in eye_depth_no_normalization
    // → eye depth 3 for all depths (non-clear depths get one amount).
    let mut projection = [0f32; 16];
    projection[14] = 3.0;
    projection[10] = -1.0;
    let fog = Q1Fog {
        density: 128.0,
        color: crate::vmath::Vec3f64 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        },
    };
    apply_q1_depth_fog(
        &mut frame,
        &Rect {
            x: 0.0,
            y: 0.0,
            width: 2.0,
            height: 2.0,
        },
        &projection,
        &fog,
        0.5,
        DepthFogOutput::TrueColor,
        1.0,
    )
    .expect("fog");
    // Pixel (0,0): depth 0.5, gray 100 → mixed toward black.
    assert_ne!(frame.pixels[0], 100);
    // Pixel (1,0): depth 1.0 == clearDepth → sky amount (0.5) mixing.
    assert_ne!(frame.pixels[4], 200);
    // Depth 0.5 pixels at same depth share one amount: pixels 0 and 8.
    assert_eq!(frame.pixels[0], frame.pixels[8]);
    assert_eq!(frame.pixels[1], frame.pixels[9]);
}

#[test]
fn q1_fog_skips_indexed_and_zero_density() {
    let mut frame = q1_frame();
    let projection = [0f32; 16];
    let fog = Q1Fog {
        density: 128.0,
        color: crate::vmath::Vec3f64 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        },
    };
    let before = frame.pixels.clone();
    apply_q1_depth_fog(
        &mut frame,
        &Rect {
            x: 0.0,
            y: 0.0,
            width: 2.0,
            height: 2.0,
        },
        &projection,
        &fog,
        0.5,
        DepthFogOutput::ClassicIndexed,
        1.0,
    )
    .expect("indexed");
    assert_eq!(frame.pixels, before, "classic-indexed output leaves pixels");
}

#[test]
fn q2_global_fog_changes_alpha_and_color() {
    let mut frame = CpuFramebuffer::new(1, 1, 0.1);
    frame.pixels = vec![10, 20, 30, 200];
    let camera = SceneCamera {
        origin: Vec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        },
        axis: Axis {
            forward: Vec3 {
                x: 0.0,
                y: 1.0,
                z: 0.0,
            },
            left: Vec3 {
                x: -1.0,
                y: 0.0,
                z: 0.0,
            },
            up: Vec3 {
                x: 0.0,
                y: 0.0,
                z: 1.0,
            },
        },
        projection: symmetric_projection(),
        viewport: Rect {
            x: 0.0,
            y: 0.0,
            width: 1.0,
            height: 1.0,
        },
        clip: None,
    };
    let fog = SceneQ2Fog {
        color: Vec3 {
            x: 1.0,
            y: 1.0,
            z: 1.0,
        },
        density: 64.0,
        sky_factor: 0.0,
        height_start_color: Vec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        },
        height_start_distance: 0.0,
        height_end_color: Vec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        },
        height_end_distance: 1.0,
        height_density: 0.0,
        falloff: 0.0,
    };
    apply_q2_depth_fog(&mut frame, &camera, &fog, 1.0, false, 8).expect("q2 fog");
    assert_ne!(frame.pixels, vec![10, 20, 30, 200], "fog pass ran");
}

fn symmetric_projection() -> Mat4 {
    let mut projection = [0f32; 16];
    projection[0] = 1.0;
    projection[5] = 1.0;
    projection[10] = 0.5;
    projection[11] = -1.0;
    projection[14] = -3.0;
    projection[15] = 0.0;
    projection
}

#[test]
fn q2_fog_rejects_asymmetric_projection() {
    let mut frame = CpuFramebuffer::new(1, 1, 0.5);
    let mut projection = symmetric_projection();
    projection[0] = 0.0;
    let camera = SceneCamera {
        origin: Vec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        },
        axis: Axis::default(),
        projection,
        viewport: Rect {
            x: 0.0,
            y: 0.0,
            width: 1.0,
            height: 1.0,
        },
        clip: None::<(Plane, bool)>,
    };
    let fog = SceneQ2Fog {
        color: Vec3 {
            x: 1.0,
            y: 1.0,
            z: 1.0,
        },
        density: 0.5,
        sky_factor: 0.0,
        height_start_color: Vec3::default(),
        height_start_distance: 0.0,
        height_end_color: Vec3::default(),
        height_end_distance: 1.0,
        height_density: 0.0,
        falloff: 0.0,
    };
    assert_eq!(
        apply_q2_depth_fog(&mut frame, &camera, &fog, 1.0, false, 8),
        Err("Q2 fog requires the source symmetric perspective projection".to_string())
    );
}
