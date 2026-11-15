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
