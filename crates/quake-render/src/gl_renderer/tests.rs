use crate::execution::RenderViewState;
use crate::gl_renderer::*;
use crate::submissions::{Rect, ShadowVolume, SkyStripVertex};
use quake_contracts::math::{Mat4, Vec2, Vec4};

fn view(x: f64, y: f64, width: f64, height: f64) -> RenderViewState {
    RenderViewState {
        viewport: Rect {
            x,
            y,
            width,
            height,
        },
        clear_depth: None,
        clear_color: None,
        clear_stencil: false,
        clip_plane: None,
        view_projection: None,
    }
}

#[test]
fn begin_view_plan_flips_bottom() {
    let plan = begin_view_plan(&view(0.0, 0.0, 640.0, 480.0), 480).expect("plan");
    assert_eq!(
        plan,
        GlViewport {
            x: 0,
            bottom: 0,
            width: 640,
            height: 480
        }
    );
    let plan = begin_view_plan(&view(10.0, 20.0, 100.0, 50.0), 480).expect("plan");
    assert_eq!(plan.bottom, 410);
    let err = begin_view_plan(&view(0.0, 0.0, 0.0, 10.0), 480).unwrap_err();
    assert_eq!(
        err,
        "RangeError: OpenGL viewport requires positive int32 dimensions"
    );
    let mut bad = view(0.0, 0.0, 10.0, 10.0);
    bad.clear_depth = Some(f64::NAN);
    let err = begin_view_plan(&bad, 480).unwrap_err();
    assert_eq!(err, "RangeError: OpenGL clear values must be finite");
}

#[test]
fn opacity_and_composite() {
    validate_object_opacity(0.5, false).expect("ok");
    assert_eq!(
        validate_object_opacity(-0.1, true).unwrap_err(),
        "RangeError: Object opacity must be in 0..1"
    );
    assert_eq!(
        validate_object_opacity(0.5, true).unwrap_err(),
        "Nested OpenGL object opacity is unsupported"
    );
    let rect = composite_rect(
        Rect {
            x: 10.0,
            y: 20.0,
            width: 100.0,
            height: 50.0,
        },
        [30, 40, 20, 20],
        640,
        480,
        true,
    );
    assert_eq!(
        rect,
        CompositeRect {
            x: 30,
            y: 40,
            width: 20,
            height: 20
        }
    );
    let rect = composite_rect(
        Rect {
            x: 10.0,
            y: 20.0,
            width: 100.0,
            height: 50.0,
        },
        [0, 0, 0, 0],
        640,
        480,
        false,
    );
    assert_eq!(
        rect,
        CompositeRect {
            x: 10,
            y: 20,
            width: 100,
            height: 50
        }
    );
}

#[test]
fn phase_machine_errors_verbatim() {
    check_phase_begin(PreparePhase::Prepared, false).expect("begin");
    assert_eq!(
        check_phase_begin(PreparePhase::Active, true).unwrap_err(),
        "OpenGL prepared draw is already active"
    );
    check_phase_apply(PreparePhase::Active, 0, 0, true).expect("apply");
    assert_eq!(
        check_phase_apply(PreparePhase::Active, 1, 0, true).unwrap_err(),
        "OpenGL prepared texture order is invalid"
    );
    assert_eq!(
        check_phase_apply(PreparePhase::Prepared, 0, 0, true).unwrap_err(),
        "OpenGL prepared texture order is invalid"
    );
    check_phase_draw(PreparePhase::Active, 2, true).expect("draw");
    check_phase_draw(PreparePhase::Active, 1, false).expect("draw single");
    assert_eq!(
        check_phase_draw(PreparePhase::Active, 0, true).unwrap_err(),
        "OpenGL prepared draw has unapplied texture slots"
    );
    check_immediate_guard("q2-fog", false).expect("guard");
    assert_eq!(
        check_immediate_guard("q2-fog", true).unwrap_err(),
        "OpenGL fog cannot interrupt a prepared draw"
    );
    assert_eq!(
        check_immediate_guard("depth-atlas", true).unwrap_err(),
        "OpenGL depth atlas cannot interrupt a prepared draw"
    );
}

#[test]
fn immediate_validations_verbatim() {
    let odd = vec![SkyStripVertex {
        position: Vec4::default(),
        tex_coord: Vec2 { x: 0.0, y: 0.0 },
    }];
    assert_eq!(
        validate_sky_strip(&odd).unwrap_err(),
        "RangeError: OpenGL sky strips require paired row vertices"
    );
    let pair = vec![
        SkyStripVertex {
            position: Vec4::default(),
            tex_coord: Vec2 { x: 0.0, y: 0.0 },
        },
        SkyStripVertex {
            position: Vec4 {
                x: f32::NAN,
                y: 0.0,
                z: 0.0,
                w: 1.0,
            },
            tex_coord: Vec2 { x: 0.0, y: 0.0 },
        },
    ];
    assert_eq!(
        validate_sky_strip(&pair).unwrap_err(),
        "RangeError: OpenGL sky vertices must be finite"
    );
    let volume = ShadowVolume {
        positions: vec![Vec4::default(); 3],
        indices: vec![0, 1],
        mirror: false,
        white_image: crate::submissions::RendererImage { ordinal: 1 },
    };
    assert_eq!(
        validate_shadow_volume(&volume).unwrap_err(),
        "RangeError: OpenGL shadow triangles are incomplete"
    );
    assert!(shadow_draws(8));
    assert!(!shadow_draws(3));
}

#[test]
fn tail_planners() {
    // row flip
    let pixels: Vec<u8> = (0..8).collect();
    assert_eq!(flip_read_pixels_rows(&pixels, 2, 1), pixels);
    assert_eq!(
        flip_read_pixels_rows(&[0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2], 1, 3),
        vec![2, 2, 2, 2, 1, 1, 1, 1, 0, 0, 0, 0]
    );
    // show image rects
    let rect = Rect {
        x: 10.0,
        y: 20.0,
        width: 100.0,
        height: 50.0,
    };
    assert_eq!(
        show_image_rect(rect, (512, 256), true).expect("rect"),
        (10.0, 20.0, 100.0, 25.0)
    );
    assert_eq!(
        show_image_rect(rect, (256, 256), true).expect("rect"),
        (10.0, 20.0, 50.0, 25.0)
    );
    assert_eq!(
        show_image_rect(rect, (1, 1), false).expect("rect"),
        (10.0, 20.0, 100.0, 50.0)
    );
    assert_eq!(
        validate_stencil_destination(15, 4, 4),
        Err("RangeError: OpenGL stencil destination is too small".to_string())
    );
    validate_stencil_destination(16, 4, 4).expect("fits");
    assert_eq!(
        validate_depth_coordinates(4, 0, 4, 4).unwrap_err(),
        "RangeError: OpenGL depth coordinates are outside the framebuffer"
    );
    validate_depth_coordinates(3, 3, 4, 4).expect("inside");
    assert_eq!(
        validate_gamma_not_interrupting(true).unwrap_err(),
        "OpenGL gamma cannot interrupt a prepared draw"
    );
    assert_eq!(
        validate_blend_destination(crate::submissions::BlendFactor::SrcAlphaSaturate).unwrap_err(),
        "RangeError: OpenGL destination blend cannot use source alpha saturate"
    );
    assert_eq!(
        validate_depth_range([f64::NAN, 1.0]).unwrap_err(),
        "RangeError: OpenGL depth range must be finite"
    );
    assert_eq!(
        validate_polygon_offset((1.0, f64::INFINITY)).unwrap_err(),
        "RangeError: OpenGL polygon offset must be finite"
    );
}
