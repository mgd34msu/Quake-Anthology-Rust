// SPDX-License-Identifier: GPL-2.0-or-later
//! Per-object opacity compositing passes (depth clear, color/stencil
//! stencil capture, stencil redraw, deferred color composite).
//! Port of `src/render/gl/object-opacity.ts` (embedded sources and the
//! format decisions); the FBO/copy wiring is staged out with the GL
//! symbols.

/// `vertex` in `render/gl/object-opacity.ts`.
pub const VERTEX_SHADER: &str = "#version 120
varying vec2 tc;
void main() { tc = gl_Vertex.xy * 0.5 + 0.5; gl_Position = gl_Vertex; }
";

/// `fragment` in `render/gl/object-opacity.ts`.
pub const FRAGMENT_SHADER: &str = "#version 120
uniform sampler2D backdrop;
uniform sampler2D result;
uniform float opacity;
varying vec2 tc;
void main() {
  vec4 b = texture2D(backdrop, tc);
  gl_FragColor = b + opacity * (texture2D(result, tc) - b);
}
";

/// `GlObjectOpacity` construction precision in
/// `render/gl/object-opacity.ts`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Precision {
    pub depth_bits: u32,
    pub stencil_bits: u32,
    pub color_bits: u32,
    pub alpha_bits: u32,
}

/// Color internal format decision shared with `gl/output-gamma.ts`.
pub fn color_internal_format(precision: Precision) -> u32 {
    if precision.alpha_bits > 0 {
        0x8058
    } else if precision.color_bits <= 16 {
        0x8d62
    } else {
        0x8051
    }
}

/// Depth internal format decision.
pub fn depth_internal(precision: Precision, floating: bool) -> u32 {
    if precision.stencil_bits > 0 {
        if floating {
            0x8cad
        } else {
            0x88f0
        }
    } else if floating {
        0x8cac
    } else if precision.depth_bits <= 16 {
        0x81a5
    } else if precision.depth_bits <= 24 {
        0x81a6
    } else {
        0x81a7
    }
}

/// Depth format decision.
pub fn depth_format(precision: Precision) -> u32 {
    if precision.stencil_bits > 0 {
        0x84f9
    } else {
        0x1902
    }
}

/// Depth type decision.
pub fn depth_type(precision: Precision, floating: bool) -> u32 {
    if precision.stencil_bits > 0 {
        if floating {
            0x8dad
        } else {
            0x84fa
        }
    } else if floating {
        0x1406
    } else {
        0x1405
    }
}

/// Stencil attachment for the render-pass target decision.
pub fn stencil_attachment(precision: Precision) -> u32 {
    if precision.stencil_bits > 0 {
        0x821a
    } else {
        0x8d00
    }
}

/// Blit mask for the backdrop copy decision.
pub fn blit_mask(precision: Precision, index: usize) -> u32 {
    0x4000
        | (if index == 0 {
            0
        } else {
            0x100 | if precision.stencil_bits > 0 { 0x400 } else { 0 }
        })
}

#[cfg(test)]
mod tests;
