// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 damage blend interpolation.
//! Port of `src/app/bootstrap/q2-damage-blend.ts` (`interpolateQ2DamageBlend`,
//! `prepareQ2DamageBlend`): float32-rounded componentwise blending plus
//! the `GL_Blend`/`GL_DrawVignette` fullscreen vignette batch (default
//! 0.2 border).

use quake_contracts::math::{Vec2, Vec4};
use quake_contracts::render::{
    AlphaTest, BatchLighting, BatchPrimitive, BatchSpace, BlendFactor, BlendPair, CullMode,
    DepthTest, DrawBatch, DrawBatchVertices, Rect, RenderState, RenderVertex, RendererImage,
    TextureBinding,
};

fn round(value: f32) -> f32 {
    f32::from_le_bytes(value.to_le_bytes())
}

/// `interpolateQ2DamageBlend`.
pub fn interpolate_q2_damage_blend(previous: Option<Vec4>, current: Vec4, fraction: f32) -> Vec4 {
    let Some(previous) = previous else { return current };
    if previous.w == 0.0 {
        return current;
    }
    let component = |before: f32, after: f32| round(before + round(round(after - before) * fraction));
    Vec4 {
        x: component(previous.x, current.x),
        y: component(previous.y, current.y),
        z: component(previous.z, current.z),
        w: component(previous.w, current.w),
    }
}

/// `prepareQ2DamageBlend`: fullscreen vignette batch for a damage
/// blend, or empty when the blend is transparent or the viewport is
/// degenerate. `fraction` is the border fraction (TS default 0.2).
pub fn prepare_q2_damage_blend(
    blend: Vec4,
    viewport: Rect,
    white: RendererImage,
    fraction: f64,
) -> Vec<DrawBatch> {
    if blend.w == 0.0 || viewport.width <= 0.0 || viewport.height <= 0.0 {
        return Vec::new();
    }
    let byte = |value: f32| (((value * 255.0).trunc() as i32) & 255) as f32 / 255.0;
    let outer = Vec4 {
        x: byte(blend.x),
        y: byte(blend.y),
        z: byte(blend.z),
        w: byte(blend.w),
    };
    let inner = Vec4 { x: outer.x, y: outer.y, z: outer.z, w: 0.0 };
    let width = viewport.width;
    let height = viewport.height;
    let vertex = |x: f64, y: f64, color: Vec4| RenderVertex {
        position: Vec4 {
            x: ((2.0 * x) / width - 1.0) as f32,
            y: (1.0 - (2.0 * y) / height) as f32,
            z: 0.0,
            w: 1.0,
        },
        tex_coord: Vec2 { x: 0.0, y: 0.0 },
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
        let distance = ((width.min(height) * (fraction.min(0.5) as f32 as f64)) as f32 as f64).trunc();
        vertices.push(vertex(distance, distance, inner));
        vertices.push(vertex(width - distance, distance, inner));
        vertices.push(vertex(width - distance, height - distance, inner));
        vertices.push(vertex(distance, height - distance, inner));
        indices = vec![0, 5, 4, 0, 1, 5, 1, 6, 5, 1, 2, 6, 6, 2, 3, 6, 3, 7, 0, 7, 3, 0, 4, 7];
    }
    vec![DrawBatch {
        fog: None,
        texture_effect: None,
        space: BatchSpace::Clip,
        indices,
        texture: TextureBinding::BindImage { image: white },
        state: RenderState {
            blend: BlendPair {
                source: BlendFactor::SrcAlpha,
                destination: BlendFactor::OneMinusSrcAlpha,
            },
            depth_test: DepthTest::Always,
            depth_write: false,
            alpha_test: AlphaTest::None,
            cull: CullMode::None,
            depth_range: [0.0, 1.0],
            polygon_offset: None,
        },
        lighting: BatchLighting::Vertex,
        primitive: BatchPrimitive::Triangles,
        vertices: DrawBatchVertices::Single { vertices },
    }]
}

#[cfg(test)]
mod tests {
    use super::*;
    use quake_contracts::math::vec4;

    #[test]
    fn missing_or_zero_previous_returns_current() {
        let current = vec4(1.0, 0.5, 0.25, 1.0);
        assert_eq!(interpolate_q2_damage_blend(None, current, 0.5), current);
        assert_eq!(
            interpolate_q2_damage_blend(Some(vec4(0.0, 0.0, 0.0, 0.0)), current, 0.5),
            current
        );
    }

    #[test]
    fn blends_components() {
        let blended = interpolate_q2_damage_blend(
            Some(vec4(0.0, 0.0, 0.0, 1.0)),
            vec4(1.0, 1.0, 1.0, 0.5),
            0.5,
        );
        assert_eq!(blended.x, 0.5);
        assert_eq!(blended.w, 0.75);
        // Full blend reaches the current value.
        let full = interpolate_q2_damage_blend(Some(vec4(0.0, 0.0, 0.0, 1.0)), vec4(2.0, 3.0, 4.0, 5.0), 1.0);
        assert_eq!(full, vec4(2.0, 3.0, 4.0, 5.0));
    }
}
