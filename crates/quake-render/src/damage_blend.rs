// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 damage blend batch geometry.
//! Port of `prepareQ2DamageBlend` from
//! `src/app/bootstrap/q2-damage-blend.ts` (q2repro refresh/draw.c
//! `GL_Blend`/`GL_DrawVignette` with its default 0.2 border).

/// RGBA color (binary32 lanes).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rgba {
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub w: f32,
}

/// Viewport rectangle.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ViewRect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

/// Render vertex (position, texcoord, color).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RenderVertex {
    pub position: [f32; 4],
    pub tex_coord: [f32; 2],
    pub color: Rgba,
}

/// Damage blend draw batch geometry.
#[derive(Clone, Debug, PartialEq)]
pub struct DamageBlendBatch {
    pub vertices: Vec<RenderVertex>,
    pub indices: Vec<i32>,
}

fn byte(value: f32) -> f32 {
    (((value * 255.0) as i32) & 255) as f32 / 255.0
}

/// `prepareQ2DamageBlend`: builds the tinted full-screen vignette batch,
/// or empty when the blend is invisible or the viewport degenerates.
pub fn prepare_q2_damage_blend(
    blend: Rgba,
    viewport: ViewRect,
    fraction: f32,
) -> Option<DamageBlendBatch> {
    if blend.w == 0.0 || viewport.width <= 0.0 || viewport.height <= 0.0 {
        return None;
    }
    let outer = Rgba {
        x: byte(blend.x),
        y: byte(blend.y),
        z: byte(blend.z),
        w: byte(blend.w),
    };
    let inner = Rgba { w: 0.0, ..outer };
    let width = viewport.width as f64;
    let height = viewport.height as f64;
    let vertex = |x: f64, y: f64, color: Rgba| RenderVertex {
        position: [
            ((2.0 * x) / width - 1.0) as f32,
            (1.0 - (2.0 * y) / height) as f32,
            0.0,
            1.0,
        ],
        tex_coord: [0.0, 0.0],
        color,
    };
    let mut vertices = vec![
        vertex(0.0, 0.0, outer),
        vertex(width, 0.0, outer),
        vertex(width, height, outer),
        vertex(0.0, height, outer),
    ];
    let mut indices = vec![0, 1, 2, 0, 2, 3];
    if fraction > 0.0 {
        let distance = (width.min(height) * fraction.min(0.5) as f64) as i32 as f64;
        vertices.push(vertex(distance, distance, inner));
        vertices.push(vertex(width - distance, distance, inner));
        vertices.push(vertex(width - distance, height - distance, inner));
        vertices.push(vertex(distance, height - distance, inner));
        indices = vec![
            0, 5, 4, 0, 1, 5, 1, 6, 5, 1, 2, 6, 6, 2, 3, 6, 3, 7, 0, 7, 3, 0, 4, 7,
        ];
    }
    Some(DamageBlendBatch { vertices, indices })
}
