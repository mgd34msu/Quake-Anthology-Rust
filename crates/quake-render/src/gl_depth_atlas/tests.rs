use crate::gl_depth_atlas::*;
use crate::submissions::Rect;
use crate::submissions::{CullMode, DepthAtlasDraw, DepthAtlasPass};

fn draw(positions: Vec<f64>, indices: Vec<u32>) -> DepthAtlasDraw {
    DepthAtlasDraw {
        positions,
        indices,
        cull: CullMode::Back,
        polygon_offset: None,
    }
}

fn pass(viewport: Rect, clear_depth: Option<f64>, draws: Vec<DepthAtlasDraw>) -> DepthAtlasPass {
    DepthAtlasPass {
        viewport,
        clear_depth,
        draws,
    }
}

#[test]
fn validation_matches_oracle() {
    let good = pass(
        Rect {
            x: 0.0,
            y: 0.0,
            width: 16.0,
            height: 16.0,
        },
        None,
        vec![draw(
            vec![0.0, 0.0, 0.0, 1.0, 1.0, 0.0, 0.0, 1.0, 0.0, 1.0, 0.0, 1.0],
            vec![0, 1, 2],
        )],
    );
    validate_depth_atlas(&[good], 16, 16).expect("valid");

    let err = validate_depth_atlas(
        &[pass(
            Rect {
                x: 0.0,
                y: 0.0,
                width: 17.0,
                height: 16.0,
            },
            None,
            vec![],
        )],
        16,
        16,
    )
    .unwrap_err();
    assert_eq!(
        err,
        "RangeError: OpenGL depth atlas viewport is outside its image"
    );

    let err = validate_depth_atlas(
        &[pass(
            Rect {
                x: 0.0,
                y: 0.0,
                width: 16.0,
                height: 16.0,
            },
            Some(1.5),
            vec![],
        )],
        16,
        16,
    )
    .unwrap_err();
    assert_eq!(err, "RangeError: OpenGL depth atlas clear must be in 0..1");

    let err = validate_depth_atlas(
        &[pass(
            Rect {
                x: 0.0,
                y: 0.0,
                width: 16.0,
                height: 16.0,
            },
            None,
            vec![draw(vec![0.0, 0.0], vec![0])],
        )],
        16,
        16,
    )
    .unwrap_err();
    assert_eq!(
        err,
        "RangeError: OpenGL depth atlas triangles are incomplete"
    );

    let err = validate_depth_atlas(
        &[pass(
            Rect {
                x: 0.0,
                y: 0.0,
                width: 16.0,
                height: 16.0,
            },
            None,
            vec![draw(
                vec![
                    f64::NAN,
                    0.0,
                    0.0,
                    1.0,
                    0.0,
                    0.0,
                    0.0,
                    1.0,
                    0.0,
                    0.0,
                    0.0,
                    1.0,
                ],
                vec![0, 1, 2],
            )],
        )],
        16,
        16,
    )
    .unwrap_err();
    assert_eq!(
        err,
        "RangeError: OpenGL depth atlas vertices must be finite float32"
    );

    let err = validate_depth_atlas(
        &[pass(
            Rect {
                x: 0.0,
                y: 0.0,
                width: 16.0,
                height: 16.0,
            },
            None,
            vec![draw(
                vec![0.0, 0.0, 0.0, 1.0, 1.0, 0.0, 0.0, 1.0, 0.0, 1.0, 0.0, 1.0],
                vec![0, 1, 5],
            )],
        )],
        16,
        16,
    )
    .unwrap_err();
    assert_eq!(
        err,
        "RangeError: OpenGL depth atlas vertex index is invalid"
    );
}

use crate::gl::{GlCommand, GlDevice, RecordingGlDevice};
use crate::gl_depth_atlas::DepthAtlasTarget;
use crate::gl_programs::StageProgram;

fn tri() -> DepthAtlasDraw {
    draw(vec![0.0, 0.0, 0.0, 1.0, 1.0, 0.0, 0.0, 1.0, 0.0, 1.0, 0.0, 1.0], vec![0, 1, 2])
}

#[test]
fn atlas_draw_batches_and_flushes_by_state() {
    let mut device = RecordingGlDevice::new();
    let mut program = StageProgram::new(&mut device).expect("programs");
    let mut target = DepthAtlasTarget::new(&mut device).expect("target");
    device.clear();
    let front = DepthAtlasDraw {
        cull: crate::submissions::CullMode::Front,
        ..tri()
    };
    target
        .draw(
            &mut device,
            &mut program,
            5,
            16,
            16,
            &[pass(
                Rect {
                    x: 0.0,
                    y: 0.0,
                    width: 16.0,
                    height: 16.0,
                },
                Some(0.0),
                vec![tri(), front],
            )],
        )
        .expect("draw");
    let commands = device.commands();
    // Viewport + scissor + clear inside the pass, then two state groups.
    assert!(commands.iter().any(|command| matches!(command, GlCommand::Viewport { .. })));
    assert!(commands.iter().any(|command| matches!(command, GlCommand::ClearDepth(0.0))));
    assert!(commands.iter().any(|command| matches!(command, GlCommand::Clear(0x100))));
    assert!(commands.iter().any(|command| matches!(command, GlCommand::PushClientAttrib(2))));
    assert!(commands.iter().any(|command| matches!(command, GlCommand::PopClientAttrib)));
    let draws: Vec<usize> = commands
        .iter()
        .filter_map(|command| match command {
            GlCommand::DrawElements { count, .. } => Some(*count),
            _ => None,
        })
        .collect();
    // State change flushes; each group has one triangle (3 indices).
    assert_eq!(draws, vec![3, 3]);
    // Framebuffer binding precedes the first draw.
    let bind = commands
        .iter()
        .position(|command| matches!(
            command,
            GlCommand::BindFramebuffer { framebuffer, .. } if *framebuffer != 0
        ))
        .expect("fbo bind");
    let draw = commands
        .iter()
        .position(|command| matches!(command, GlCommand::DrawElements { .. }))
        .expect("draw");
    assert!(bind < draw);
    target.close(&mut device);
    assert!(device.commands().iter().any(|command| matches!(
        command,
        GlCommand::DeleteFramebuffers(_)
    )));
}

#[test]
fn atlas_rejects_bad_viewport() {
    let mut device = RecordingGlDevice::new();
    let mut program = StageProgram::new(&mut device).expect("programs");
    let mut target = DepthAtlasTarget::new(&mut device).expect("target");
    let err = target
        .draw(
            &mut device,
            &mut program,
            5,
            16,
            16,
            &[pass(
                Rect {
                    x: 0.0,
                    y: 0.0,
                    width: 17.0,
                    height: 16.0,
                },
                None,
                vec![],
            )],
        )
        .unwrap_err();
    assert_eq!(err, "RangeError: OpenGL depth atlas viewport is outside its image");
}
