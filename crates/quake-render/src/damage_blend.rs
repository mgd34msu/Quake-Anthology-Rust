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
pub fn prepare_q2_damage_blend(blend: Rgba, viewport: ViewRect, fraction: f32) -> Option<DamageBlendBatch> {
    if blend.w == 0.0 || viewport.width <= 0.0 || viewport.height <= 0.0 {
        return None;
    }
    let outer = Rgba { x: byte(blend.x), y: byte(blend.y), z: byte(blend.z), w: byte(blend.w) };
    let inner = Rgba { w: 0.0, ..outer };
    let width = viewport.width as f64;
    let height = viewport.height as f64;
    let vertex = |x: f64, y: f64, color: Rgba| RenderVertex {
        position: [((2.0 * x) / width - 1.0) as f32, (1.0 - (2.0 * y) / height) as f32, 0.0, 1.0],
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
        indices = vec![0, 5, 4, 0, 1, 5, 1, 6, 5, 1, 2, 6, 6, 2, 3, 6, 3, 7, 0, 7, 3, 0, 4, 7];
    }
    Some(DamageBlendBatch { vertices, indices })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn blend() -> Rgba {
        Rgba { x: 1.0, y: 0.0, z: 0.0, w: 0.5 }
    }

    fn viewport() -> ViewRect {
        ViewRect { x: 0.0, y: 0.0, width: 640.0, height: 480.0 }
    }

    #[test]
    fn invisible_blend_draws_nothing() {
        assert!(prepare_q2_damage_blend(Rgba { w: 0.0, ..blend() }, viewport(), 0.2).is_none());
        let mut degenerate = viewport();
        degenerate.width = 0.0;
        assert!(prepare_q2_damage_blend(blend(), degenerate, 0.2).is_none());
    }

    #[test]
    fn flat_and_vignette_geometry() {
        let flat = prepare_q2_damage_blend(blend(), viewport(), 0.0).unwrap();
        assert_eq!(flat.vertices.len(), 4);
        assert_eq!(flat.indices, vec![0, 1, 2, 0, 2, 3]);
        assert_eq!(flat.vertices[0].position[0], -1.0);
        assert_eq!(flat.vertices[0].position[1], 1.0);
        let vignette = prepare_q2_damage_blend(blend(), viewport(), 0.2).unwrap();
        assert_eq!(vignette.vertices.len(), 8);
        assert_eq!(vignette.indices.len(), 24);
        // Inner ring is fully transparent.
        assert_eq!(vignette.vertices[4].color.w, 0.0);
        // Outer ring carries the quantized blend alpha.
        assert!(vignette.vertices[0].color.w > 0.0);
    }
}
