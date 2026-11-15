// SPDX-License-Identifier: GPL-2.0-or-later
//! Output-gamma (linear-readback and sRGB composition) via a look-up
//! table. Port of `src/render/gl/output-gamma.ts` (embedded sources
//! and the format decisions); the FBO/quad wiring is staged out with
//! the GL symbols.

use crate::gl_object_opacity::Precision;

/// `vertex` in `render/gl/output-gamma.ts`.
pub const VERTEX_SHADER: &str = "#version 120
varying vec2 tc;
void main() { tc = gl_MultiTexCoord0.xy; gl_Position = gl_Vertex; }
";

/// `fragment` in `render/gl/output-gamma.ts`.
pub const FRAGMENT_SHADER: &str = "#version 120
uniform sampler2D rawColor;
uniform sampler2D gammaTable;
varying vec2 tc;
float corrected(float value) {
  return texture2D(gammaTable, vec2((floor(clamp(value, 0.0, 1.0) * 255.0 + 0.5) + 0.5) / 256.0, 0.5)).r;
}
void main() {
  vec4 color = texture2D(rawColor, tc);
  gl_FragColor = vec4(corrected(color.r), corrected(color.g), corrected(color.b), color.a);
}
";

/// Depth internal decision from `GlOutputGamma` construction.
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

/// Depth format decision from `GlOutputGamma` construction.
pub fn depth_format(precision: Precision) -> u32 {
    if precision.stencil_bits > 0 {
        0x84f9
    } else {
        0x1902
    }
}

/// Depth type decision from `GlOutputGamma` construction.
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

/// Blit mask from `GlOutputGamma` construction.
pub fn blit_mask(precision: Precision) -> u32 {
    0x4000 | 0x100 | if precision.stencil_bits > 0 { 0x400 } else { 0 }
}

/// Color internal decision from `GlOutputGamma.bind`.
pub fn color_internal(precision: Precision) -> u32 {
    crate::gl_object_opacity::color_internal_format(precision)
}

/// Stencil attachment from `GlOutputGamma.bind`.
pub fn stencil_attachment(precision: Precision) -> u32 {
    crate::gl_object_opacity::stencil_attachment(precision)
}

#[cfg(test)]
mod tests;
