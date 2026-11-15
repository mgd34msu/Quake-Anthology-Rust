use crate::gl_fog::{fog_passes, FogPassUniforms};
use crate::gl_fog_shader::FogPassKind;
use crate::submissions::{Rect, SceneCamera, SceneQ2Fog};
use quake_contracts::math::{Axis, Plane, Vec3};

fn camera() -> SceneCamera {
    let mut projection = [0.0f32; 16];
    projection[0] = 1.5;
    projection[5] = 1.5;
    projection[10] = -1.2;
    projection[11] = -1.0;
    projection[14] = -1.6;
    SceneCamera {
        origin: Vec3 {
            x: 1.0,
            y: 2.0,
            z: 3.0,
        },
        axis: Axis {
            forward: Vec3 {
                x: 1.0,
                y: 0.0,
                z: 0.0,
            },
            left: Vec3 {
                x: 0.0,
                y: 1.0,
                z: 0.0,
            },
            up: Vec3 {
                x: 0.0,
                y: 0.0,
                z: 1.0,
            },
        },
        projection,
        viewport: Rect {
            x: 0.0,
            y: 0.0,
            width: 640.0,
            height: 480.0,
        },
        clip: None::<(Plane, bool)>,
    }
}

fn fog() -> SceneQ2Fog {
    SceneQ2Fog {
        color: Vec3 {
            x: 0.1,
            y: 0.2,
            z: 0.3,
        },
        density: 64.0,
        sky_factor: 0.75,
        height_start_color: Vec3 {
            x: 0.4,
            y: 0.4,
            z: 0.4,
        },
        height_start_distance: 10.0,
        height_end_color: Vec3 {
            x: 0.5,
            y: 0.5,
            z: 0.5,
        },
        height_end_distance: 90.0,
        height_density: 0.5,
        falloff: 0.01,
    }
}

#[test]
fn full_plan_in_order() {
    let passes = fog_passes(&camera(), &fog(), 0.997, true, (640, 480)).expect("plan");
    assert_eq!(passes.len(), 3);
    assert_eq!(passes[0].kind, FogPassKind::Global);
    assert_eq!(passes[1].kind, FogPassKind::Height);
    assert_eq!(passes[2].kind, FogPassKind::Sky);
    // u_proj: a = -p[10] = 1.2, b = -p[14] = 1.6.
    assert_eq!(passes[0].proj, Some((1.2f32 as f64, 1.6f32 as f64)));
    // Global fog color with density/64 = 1.0.
    assert_eq!(
        passes[0].fog_color,
        Some((0.1f32 as f64, 0.2f32 as f64, 0.3f32 as f64, 1.0))
    );
    // Height right is negated left.
    assert_eq!(
        passes[1].right,
        Some(Vec3 {
            x: 0.0,
            y: -1.0,
            z: 0.0
        })
    );
    assert_eq!(
        passes[1].vieworg,
        Some(Vec3 {
            x: 1.0,
            y: 2.0,
            z: 3.0
        })
    );
    assert_eq!(passes[1].hf_density, Some(0.5));
    assert_eq!(
        passes[1].hf_start,
        Some((0.4f32 as f64, 0.4f32 as f64, 0.4f32 as f64, 10.0))
    );
    // Sky fog color with skyFactor.
    assert_eq!(passes[2].fog_color.unwrap().3, 0.75);
    assert_eq!(passes[2].proj, None);
    assert!(passes.iter().all(|pass| pass.far_depth == 0.997));
}

#[test]
fn skip_gate_precedes_validation() {
    let mut fog = fog();
    fog.density = 0.0;
    fog.height_density = 0.0;
    fog.sky_factor = 0.0;
    let mut bad_camera = camera();
    bad_camera.viewport.x = -5.0;
    let passes = fog_passes(&bad_camera, &fog, 1.0, false, (640, 480)).expect("skip");
    assert!(passes.is_empty());
}

#[test]
fn validation_errors_verbatim() {
    let mut bad_viewport = camera();
    bad_viewport.viewport.width = 0.0;
    let err = fog_passes(&bad_viewport, &fog(), 1.0, true, (640, 480)).unwrap_err();
    assert_eq!(
        err,
        "RangeError: OpenGL fog viewport is outside its render target"
    );
    let mut bad_projection = camera();
    bad_projection.projection[11] = 0.0;
    let err = fog_passes(&bad_projection, &fog(), 1.0, true, (640, 480)).unwrap_err();
    assert_eq!(
        err,
        "RangeError: Q2 fog requires the source symmetric perspective projection"
    );
    let mut no_height = fog();
    no_height.height_density = 0.0;
    let passes = fog_passes(&camera(), &no_height, 1.0, true, (640, 480)).expect("plan");
    assert_eq!(passes.len(), 2);
    assert_eq!(passes[1].kind, FogPassKind::Sky);
}

use crate::gl::{GlCommand, GlDevice, RecordingGlDevice};
use crate::gl_fog::Q2FogPass;

#[test]
fn fog_draw_snapshots_depth_and_blends_three_passes() {
    let mut device = RecordingGlDevice::new();
    let mut pass = Q2FogPass::new(&mut device).expect("texture");
    pass.draw(&mut device, &camera(), &fog(), 1.0, true, (640, 480))
        .expect("draw");
    let commands = device.commands();
    let copy = commands
        .iter()
        .position(|command| matches!(
            command,
            GlCommand::CopyTexImage2d { internal_format: 0x81a6, .. }
        ))
        .expect("depth copy");
    let first_quad = commands
        .iter()
        .position(|command| matches!(command, GlCommand::Begin(7)))
        .expect("first fog quad");
    assert!(copy < first_quad);
    // Global + height + sky fullscreen passes.
    assert_eq!(
        commands.iter().filter(|command| matches!(command, GlCommand::Begin(7))).count(),
        3
    );
    // Depth snapshot viewport follows the blend setup.
    assert!(commands.iter().any(|command| matches!(
        command,
        GlCommand::Viewport { x: 0, y: 0, width: 640, height: 480 }
    )));
    assert!(commands.iter().any(|command| matches!(
        command,
        GlCommand::BlendFunc { source: 0x302, destination: 0x303 }
    )));
    pass.close(&mut device);
    assert!(device.commands().iter().any(|command| matches!(
        command,
        GlCommand::DeleteTextures(_)
    )));
}

#[test]
fn fog_skip_gate_emits_nothing() {
    let mut device = RecordingGlDevice::new();
    let mut pass = Q2FogPass::new(&mut device).expect("texture");
    device.clear();
    let mut flat = fog();
    flat.density = 0.0;
    flat.height_density = 0.0;
    flat.sky_factor = 0.0;
    pass.draw(&mut device, &camera(), &flat, 1.0, false, (640, 480))
        .expect("skip");
    assert!(device.commands().is_empty());
}
