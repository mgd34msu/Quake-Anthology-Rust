use crate::gl_buffers::pack_geometry;
use crate::submissions::{
    BatchLighting, BatchPrimitive, BatchSpace, BatchTexturing, DrawBatch, RenderVertex,
    TextureBinding,
};
use quake_contracts::math::{Vec2, Vec4};
use std::rc::Rc;

fn vertex(x: f32, u: f32, t: f32) -> RenderVertex {
    RenderVertex {
        position: Vec4 {
            x,
            y: 0.0,
            z: 0.0,
            w: 1.0,
        },
        tex_coord: Vec2 { x: u, y: t },
        color: Vec4 {
            x: 1.0,
            y: 0.5,
            z: 0.25,
            w: 1.0,
        },
    }
}

fn batch(indices: Vec<u32>, vertices: Vec<RenderVertex>) -> DrawBatch {
    DrawBatch {
        fog: None,
        texture_effect: None,
        space: BatchSpace::Clip,
        primitive: Rc::new(BatchPrimitive::Triangles),
        indices,
        texture: Rc::new(TextureBinding::RetainCurrentTexture),
        state: crate::cpu_rasterizer::CPU_OPAQUE_STATE,
        lighting: BatchLighting::Vertex,
        texturing: BatchTexturing::Single { vertices },
    }
}

#[test]
fn pack_matches_oracle() {
    let arrays = pack_geometry(&batch(
        vec![0, 1, 2],
        vec![
            vertex(1.0, 0.5, 0.25),
            vertex(2.0, 1.5, 0.75),
            vertex(3.0, 2.5, 0.125),
        ],
    ))
    .expect("pack");
    assert_eq!(
        arrays.positions,
        vec![1.0, 0.0, 0.0, 1.0, 2.0, 0.0, 0.0, 1.0, 3.0, 0.0, 0.0, 1.0]
    );
    assert_eq!(
        arrays.colors,
        vec![1.0, 0.5, 0.25, 1.0, 1.0, 0.5, 0.25, 1.0, 1.0, 0.5, 0.25, 1.0]
    );
    assert_eq!(arrays.coordinates, vec![0.5, 0.25, 1.5, 0.75, 2.5, 0.125]);
    assert_eq!(arrays.coordinates2, vec![0.0; 6]);
    assert!(arrays.world_positions.is_empty());
    assert!(arrays.normals.is_empty());
    assert_eq!(arrays.indices, vec![0, 1, 2]);
}

#[test]
fn pack_validation_errors_verbatim() {
    let err = pack_geometry(&batch(vec![0, 1, 9], vec![vertex(0.0, 0.0, 0.0); 3])).unwrap_err();
    assert_eq!(
        err,
        "RangeError: OpenGL vertex index is outside its allocation"
    );
    let err = pack_geometry(&batch(
        vec![0, 1, 2],
        vec![
            vertex(f32::INFINITY, 0.0, 0.0),
            vertex(0.0, 0.0, 0.0),
            vertex(0.0, 0.0, 0.0),
        ],
    ))
    .unwrap_err();
    assert_eq!(
        err,
        "RangeError: OpenGL attributes must be finite float32 values"
    );
    let err = pack_geometry(&batch(vec![0, 1], vec![vertex(0.0, 0.0, 0.0); 2])).unwrap_err();
    assert_eq!(err, "RangeError: OpenGL primitive index count is invalid");
}
