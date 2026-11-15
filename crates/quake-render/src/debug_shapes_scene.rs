// SPDX-License-Identifier: GPL-2.0-or-later
//! Debug line batches (port of `src/render/scene/debug-shapes.ts`).
//! "Append after scene fog, before world text. Both backends consume
//! these line batches."

use crate::debug_shapes::DebugLine;
use crate::submissions::{
    BatchLighting, BatchPrimitive, BatchTexturing, CullMode, DepthTest, DrawBatch, RenderState,
    RendererImage, SceneCamera, TextureBinding,
};
use crate::vmath::{Vec3f64, Vec4f64};
use std::rc::Rc;

fn fround(value: f64) -> f64 {
    value as f32 as f64
}

fn dot3(a: Vec3f64, b: Vec3f64) -> f64 {
    fround(a.x * b.x) + fround(a.y * b.y) + fround(a.z * b.z)
}

fn dot3_row(a: Vec3f64, b: Vec4f64Row) -> f64 {
    fround(a.x * b.x) + fround(a.y * b.y) + fround(a.z * b.z)
}

#[derive(Clone, Copy, Debug)]
struct Vec4f64Row {
    x: f64,
    y: f64,
    z: f64,
    w: f64,
}

/// `createViewProjector` (no model transform) in `render/scene/view.ts`,
/// evaluated in f64 with the TS source's per-operation fround.
fn project_point(camera: &SceneCamera, rows: &[Vec4f64Row; 3], point: Vec3f64) -> Vec4f64 {
    let component = |x: f64, y: f64, z: f64, a: f64, b: f64, c: f64, d: f64| -> f64 {
        fround(fround(fround(fround(x * a) + fround(y * b)) + fround(z * c)) + d)
    };
    let x = fround(dot3_row(point, rows[0]) + rows[0].w);
    let y = fround(dot3_row(point, rows[1]) + rows[1].w);
    let z = fround(dot3_row(point, rows[2]) + rows[2].w);
    let matrix = camera.projection;
    Vec4f64 {
        x: component(
            x,
            y,
            z,
            f64::from(matrix[0]),
            f64::from(matrix[4]),
            f64::from(matrix[8]),
            f64::from(matrix[12]),
        ),
        y: component(
            x,
            y,
            z,
            f64::from(matrix[1]),
            f64::from(matrix[5]),
            f64::from(matrix[9]),
            f64::from(matrix[13]),
        ),
        z: component(
            x,
            y,
            z,
            f64::from(matrix[2]),
            f64::from(matrix[6]),
            f64::from(matrix[10]),
            f64::from(matrix[14]),
        ),
        w: component(
            x,
            y,
            z,
            f64::from(matrix[3]),
            f64::from(matrix[7]),
            f64::from(matrix[11]),
            f64::from(matrix[15]),
        ),
    }
}

fn row(axis: Vec3f64, translation: f64) -> Vec4f64Row {
    Vec4f64Row {
        x: axis.x,
        y: axis.y,
        z: axis.z,
        w: translation,
    }
}

/// `prepareDebugShapes` in `render/scene/debug-shapes.ts`.
pub fn prepare_debug_shapes(
    lines: &[DebugLine],
    camera: &SceneCamera,
    white_image: RendererImage,
    line_width: f64,
) -> Result<Vec<DrawBatch>, String> {
    if !line_width.is_finite() || line_width <= 0.0 {
        return Err("Invalid debug line width".to_string());
    }
    let origin = Vec3f64 {
        x: f64::from(camera.origin.x),
        y: f64::from(camera.origin.y),
        z: f64::from(camera.origin.z),
    };
    let fwd = Vec3f64 {
        x: f64::from(camera.axis.forward.x),
        y: f64::from(camera.axis.forward.y),
        z: f64::from(camera.axis.forward.z),
    };
    let left = Vec3f64 {
        x: f64::from(camera.axis.left.x),
        y: f64::from(camera.axis.left.y),
        z: f64::from(camera.axis.left.z),
    };
    let up = Vec3f64 {
        x: f64::from(camera.axis.up.x),
        y: f64::from(camera.axis.up.y),
        z: f64::from(camera.axis.up.z),
    };
    let rows = [
        row(scale3_neg(left), dot3(origin, left)),
        row(up, -dot3(origin, up)),
        row(scale3_neg(fwd), dot3(origin, fwd)),
    ];
    let mut batches: Vec<DrawBatch> = Vec::new();
    let mut vertices: Vec<crate::submissions::RenderVertex> = Vec::new();
    let mut indices: Vec<u32> = Vec::new();
    let mut depth_test: Option<bool> = None;
    let flush = |vertices: &mut Vec<crate::submissions::RenderVertex>,
                 indices: &mut Vec<u32>,
                 depth_test: Option<bool>,
                 batches: &mut Vec<DrawBatch>| {
        if vertices.is_empty() {
            return;
        }
        batches.push(DrawBatch {
            fog: None,
            texture_effect: None,
            space: crate::submissions::BatchSpace::Clip,
            primitive: Rc::new(BatchPrimitive::Lines {
                line_width: Some(line_width),
            }),
            indices: std::mem::take(indices),
            texture: Rc::new(TextureBinding::BindImage {
                image: Rc::new(white_image),
            }),
            state: RenderState {
                blend_source: crate::submissions::BlendFactor::SrcAlpha,
                blend_destination: crate::submissions::BlendFactor::OneMinusSrcAlpha,
                depth_test: if depth_test == Some(true) {
                    DepthTest::LessEqual
                } else {
                    DepthTest::Always
                },
                depth_write: false,
                alpha_test: crate::submissions::AlphaTest::None,
                cull: CullMode::None,
                depth_range: [0.0, 1.0],
                polygon_offset: None,
            },
            lighting: BatchLighting::Vertex,
            texturing: BatchTexturing::Single {
                vertices: std::mem::take(vertices),
            },
        });
    };
    for line in lines {
        if depth_test != Some(line.depth_test) {
            flush(&mut vertices, &mut indices, depth_test, &mut batches);
        }
        depth_test = Some(line.depth_test);
        for point in [line.start, line.end] {
            indices.push(vertices.len() as u32);
            let projected = project_point(camera, &rows, point);
            vertices.push(crate::submissions::RenderVertex {
                position: quake_contracts::math::Vec4 {
                    x: projected.x as f32,
                    y: projected.y as f32,
                    z: projected.z as f32,
                    w: projected.w as f32,
                },
                tex_coord: quake_contracts::math::Vec2 { x: 0.0, y: 0.0 },
                color: quake_contracts::math::Vec4 {
                    x: line.color.x as f32,
                    y: line.color.y as f32,
                    z: line.color.z as f32,
                    w: line.color.w as f32,
                },
            });
        }
    }
    flush(&mut vertices, &mut indices, depth_test, &mut batches);
    Ok(batches)
}

fn scale3_neg(value: Vec3f64) -> Vec3f64 {
    Vec3f64 {
        x: fround(value.x * -1.0),
        y: fround(value.y * -1.0),
        z: fround(value.z * -1.0),
    }
}

#[cfg(test)]
mod tests;
