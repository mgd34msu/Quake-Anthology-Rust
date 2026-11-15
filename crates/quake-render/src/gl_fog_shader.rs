// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 global, height and sky fog GLSL (from ref_gl/gl_fog.ts).
//! Port of `src/render/gl/fog-shader.ts`.

/// `FOG_PASS_GLOBAL` in `render/gl/fog-shader.ts`.
pub const FOG_PASS_GLOBAL: i32 = 0;
/// `FOG_PASS_HEIGHT` in `render/gl/fog-shader.ts`.
pub const FOG_PASS_HEIGHT: i32 = 1;
/// `FOG_PASS_SKY` in `render/gl/fog-shader.ts`.
pub const FOG_PASS_SKY: i32 = 2;

/// `FogPassKind` in `render/gl/fog-shader.ts`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FogPassKind {
    Global,
    Height,
    Sky,
}

impl FogPassKind {
    /// Numeric discriminant (`FogPassKind` is 0|1|2 in TS).
    pub fn value(self) -> i32 {
        match self {
            FogPassKind::Global => FOG_PASS_GLOBAL,
            FogPassKind::Height => FOG_PASS_HEIGHT,
            FogPassKind::Sky => FOG_PASS_SKY,
        }
    }
}

/// `fogUniformsFor` in `render/gl/fog-shader.ts`.
pub fn fog_uniforms_for(kind: FogPassKind) -> Vec<&'static str> {
    match kind {
        FogPassKind::Sky => vec!["u_depth", "u_far_depth", "u_fog_color"],
        FogPassKind::Global => vec!["u_depth", "u_far_depth", "u_proj", "u_fog_color"],
        FogPassKind::Height => vec![
            "u_depth",
            "u_far_depth",
            "u_proj",
            "u_vieworg",
            "u_forward",
            "u_right",
            "u_up",
            "u_tan",
            "u_hf_start",
            "u_hf_end",
            "u_hf_density",
            "u_hf_falloff",
        ],
    }
}

/// `buildFogVertexShaderSource` in `render/gl/fog-shader.ts`.
///
/// The quad is submitted in normalized device coordinates directly, so
/// gl_Position is gl_Vertex with no matrix at all — deliberately not
/// ftransform(), because no fixed-function transform is matched here.
pub fn build_fog_vertex_shader_source(kind: FogPassKind) -> String {
    let mut lines = vec!["#version 110", "varying vec2 v_tc;"];
    if kind == FogPassKind::Height {
        lines.extend([
            "uniform vec3 u_forward;",
            "uniform vec3 u_right;",
            "uniform vec3 u_up;",
            "uniform vec4 u_tan;",
            "varying vec3 v_ray;",
        ]);
    }
    lines.push("void main() {");
    lines.push("  v_tc = gl_MultiTexCoord0.st;");
    if kind == FogPassKind::Height {
        lines.push("  v_ray = u_forward + u_right * (gl_Vertex.x * u_tan.x) + u_up * (gl_Vertex.y * u_tan.y);");
    }
    lines.push("  gl_Position = vec4(gl_Vertex.xy, 0.0, 1.0);");
    lines.push("}");
    lines.join("\n")
}

/// `buildFogFragmentShaderSource` in `render/gl/fog-shader.ts`.
pub fn build_fog_fragment_shader_source(kind: FogPassKind) -> String {
    let mut lines = vec![
        "#version 110",
        "varying vec2 v_tc;",
        "uniform sampler2D u_depth;",
        "uniform float u_far_depth;",
    ];
    if kind == FogPassKind::Sky {
        lines.extend([
            "uniform vec4 u_fog_color;",
            "void main() {",
            "  float d = texture2D(u_depth, v_tc).r;",
            "  if (d < u_far_depth) discard;",
            "  gl_FragColor = vec4(u_fog_color.rgb, u_fog_color.a);",
            "}",
        ]);
        return lines.join("\n");
    }
    lines.push("uniform vec4 u_proj;");
    if kind == FogPassKind::Global {
        lines.push("uniform vec4 u_fog_color;");
    } else {
        lines.extend([
            "varying vec3 v_ray;",
            "uniform vec3 u_vieworg;",
            "uniform vec4 u_hf_start;",
            "uniform vec4 u_hf_end;",
            "uniform float u_hf_density;",
            "uniform float u_hf_falloff;",
        ]);
    }
    lines.extend([
        "void main() {",
        "  float d = texture2D(u_depth, v_tc).r;",
        "  if (d >= u_far_depth) discard;",
        "  float ndc_z = 2.0 * d - 1.0;",
        "  float w = u_proj.y / (u_proj.x - ndc_z);",
        "  float frag_depth = d * w;",
    ]);
    if kind == FogPassKind::Global {
        lines.extend([
            "  float dd = u_fog_color.a * frag_depth;",
            "  float fog = 1.0 - exp(-(dd * dd));",
            "  gl_FragColor = vec4(u_fog_color.rgb, fog);",
            "}",
        ]);
        return lines.join("\n");
    }
    lines.extend([
        "  vec3 v_world_pos = u_vieworg + v_ray * w;",
        "  float dir_z = normalize(v_world_pos - u_vieworg).z;",
        "  float s = sign(dir_z);",
        "  dir_z += 0.00001 * (1.0 - s * s);",
        "  float eye = u_vieworg.z - u_hf_start.w;",
        "  float pos = v_world_pos.z - u_hf_start.w;",
        "  float density = (exp(-u_hf_falloff * eye) - exp(-u_hf_falloff * pos)) / (u_hf_falloff * dir_z);",
        "  float extinction = 1.0 - clamp(exp(-density), 0.0, 1.0);",
        "  float fraction = clamp((pos - u_hf_start.w) / (u_hf_end.w - u_hf_start.w), 0.0, 1.0);",
        "  vec3 fog_color = mix(u_hf_start.rgb, u_hf_end.rgb, fraction) * extinction;",
        "  float fog = (1.0 - exp(-(u_hf_density * frag_depth))) * extinction;",
        "  gl_FragColor = vec4(fog_color, fog);",
        "}",
    ]);
    lines.join("\n")
}

#[cfg(test)]
mod tests;
