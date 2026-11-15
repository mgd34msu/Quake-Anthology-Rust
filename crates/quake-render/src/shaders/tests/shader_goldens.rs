// SPDX-License-Identifier: GPL-2.0-or-later
//! Oracle observations generated from the TypeScript tree; do not edit.
#![allow(dead_code)]

pub const OBS: &[(&str, &str)] = &[
    ("fog-uniforms-global", "u_depth,u_far_depth,u_proj,u_fog_color"),
    ("fog-uniforms-height", "u_depth,u_far_depth,u_proj,u_vieworg,u_forward,u_right,u_up,u_tan,u_hf_start,u_hf_end,u_hf_density,u_hf_falloff"),
    ("fog-uniforms-sky", "u_depth,u_far_depth,u_fog_color"),
    ("fog-uniforms-bad", "u_depth,u_far_depth,u_proj,u_vieworg,u_forward,u_right,u_up,u_tan,u_hf_start,u_hf_end,u_hf_density,u_hf_falloff"),
    ("fog-vertex-global", "#version 110
varying vec2 v_tc;
void main() {
  v_tc = gl_MultiTexCoord0.st;
  gl_Position = vec4(gl_Vertex.xy, 0.0, 1.0);
}"),
    ("fog-vertex-height", "#version 110
varying vec2 v_tc;
uniform vec3 u_forward;
uniform vec3 u_right;
uniform vec3 u_up;
uniform vec4 u_tan;
varying vec3 v_ray;
void main() {
  v_tc = gl_MultiTexCoord0.st;
  v_ray = u_forward + u_right * (gl_Vertex.x * u_tan.x) + u_up * (gl_Vertex.y * u_tan.y);
  gl_Position = vec4(gl_Vertex.xy, 0.0, 1.0);
}"),
    ("fog-vertex-sky", "#version 110
varying vec2 v_tc;
void main() {
  v_tc = gl_MultiTexCoord0.st;
  gl_Position = vec4(gl_Vertex.xy, 0.0, 1.0);
}"),
    ("fog-fragment-global", "#version 110
varying vec2 v_tc;
uniform sampler2D u_depth;
uniform float u_far_depth;
uniform vec4 u_proj;
uniform vec4 u_fog_color;
void main() {
  float d = texture2D(u_depth, v_tc).r;
  if (d >= u_far_depth) discard;
  float ndc_z = 2.0 * d - 1.0;
  float w = u_proj.y / (u_proj.x - ndc_z);
  float frag_depth = d * w;
  float dd = u_fog_color.a * frag_depth;
  float fog = 1.0 - exp(-(dd * dd));
  gl_FragColor = vec4(u_fog_color.rgb, fog);
}"),
    ("fog-fragment-height", "#version 110
varying vec2 v_tc;
uniform sampler2D u_depth;
uniform float u_far_depth;
uniform vec4 u_proj;
varying vec3 v_ray;
uniform vec3 u_vieworg;
uniform vec4 u_hf_start;
uniform vec4 u_hf_end;
uniform float u_hf_density;
uniform float u_hf_falloff;
void main() {
  float d = texture2D(u_depth, v_tc).r;
  if (d >= u_far_depth) discard;
  float ndc_z = 2.0 * d - 1.0;
  float w = u_proj.y / (u_proj.x - ndc_z);
  float frag_depth = d * w;
  vec3 v_world_pos = u_vieworg + v_ray * w;
  float dir_z = normalize(v_world_pos - u_vieworg).z;
  float s = sign(dir_z);
  dir_z += 0.00001 * (1.0 - s * s);
  float eye = u_vieworg.z - u_hf_start.w;
  float pos = v_world_pos.z - u_hf_start.w;
  float density = (exp(-u_hf_falloff * eye) - exp(-u_hf_falloff * pos)) / (u_hf_falloff * dir_z);
  float extinction = 1.0 - clamp(exp(-density), 0.0, 1.0);
  float fraction = clamp((pos - u_hf_start.w) / (u_hf_end.w - u_hf_start.w), 0.0, 1.0);
  vec3 fog_color = mix(u_hf_start.rgb, u_hf_end.rgb, fraction) * extinction;
  float fog = (1.0 - exp(-(u_hf_density * frag_depth))) * extinction;
  gl_FragColor = vec4(fog_color, fog);
}"),
    ("fog-fragment-sky", "#version 110
varying vec2 v_tc;
uniform sampler2D u_depth;
uniform float u_far_depth;
uniform vec4 u_fog_color;
void main() {
  float d = texture2D(u_depth, v_tc).r;
  if (d < u_far_depth) discard;
  gl_FragColor = vec4(u_fog_color.rgb, u_fog_color.a);
}"),
    ("fog-fragment-bad", "#version 110
varying vec2 v_tc;
uniform sampler2D u_depth;
uniform float u_far_depth;
uniform vec4 u_proj;
varying vec3 v_ray;
uniform vec3 u_vieworg;
uniform vec4 u_hf_start;
uniform vec4 u_hf_end;
uniform float u_hf_density;
uniform float u_hf_falloff;
void main() {
  float d = texture2D(u_depth, v_tc).r;
  if (d >= u_far_depth) discard;
  float ndc_z = 2.0 * d - 1.0;
  float w = u_proj.y / (u_proj.x - ndc_z);
  float frag_depth = d * w;
  vec3 v_world_pos = u_vieworg + v_ray * w;
  float dir_z = normalize(v_world_pos - u_vieworg).z;
  float s = sign(dir_z);
  dir_z += 0.00001 * (1.0 - s * s);
  float eye = u_vieworg.z - u_hf_start.w;
  float pos = v_world_pos.z - u_hf_start.w;
  float density = (exp(-u_hf_falloff * eye) - exp(-u_hf_falloff * pos)) / (u_hf_falloff * dir_z);
  float extinction = 1.0 - clamp(exp(-density), 0.0, 1.0);
  float fraction = clamp((pos - u_hf_start.w) / (u_hf_end.w - u_hf_start.w), 0.0, 1.0);
  vec3 fog_color = mix(u_hf_start.rgb, u_hf_end.rgb, fraction) * extinction;
  float fog = (1.0 - exp(-(u_hf_density * frag_depth))) * extinction;
  gl_FragColor = vec4(fog_color, fog);
}"),
    ("shadow-world", "      float lit = 1.0;
      vec2 rect_lo = u_light_atlas[i].xy;
      vec2 rect_size = u_light_atlas[i].zw;
      if (u_light_shadow[i] < 1.5) {
        vec4 lpos = u_light_matrix[i] * vec4(worldPosition, 1.0);
        if (lpos.w > 0.0) {
          vec3 lproj = lpos.xyz / lpos.w;
          if (lproj.x >= 0.0 && lproj.x <= 1.0 && lproj.y >= 0.0 && lproj.y <= 1.0 && lproj.z <= 1.0) {
            vec2 base = lproj.xy * rect_size + rect_lo;
            vec2 tap_lo = rect_lo + u_shadow_texel;
            vec2 tap_hi = rect_lo + rect_size - u_shadow_texel;
            lit = 0.0;
            for (int sy = 0; sy < 2; sy++) {
              for (int sx = 0; sx < 2; sx++) {
                vec2 off = (vec2(float(sx), float(sy)) - 0.5) * u_shadow_texel;
                float d = texture2D(u_shadow_map, clamp(base + off, tap_lo, tap_hi)).r;
                lit += (lproj.z - 0.0005) > d ? 0.0 : 1.0;
              }
            }
            lit *= 0.25;
          }
        }
      } else {
        vec3 lvec = worldPosition - u_light_pos[i];
        vec3 lmag = abs(lvec);
        vec3 face_f;
        vec3 face_r;
        vec3 face_u;
        float face;
        if (lmag.x >= lmag.y && lmag.x >= lmag.z) {
          if (lvec.x >= 0.0) { face_f = vec3(1.0, 0.0, 0.0); face_r = vec3(0.0, -1.0, 0.0); face_u = vec3(0.0, 0.0, 1.0); face = 0.0; }
          else { face_f = vec3(-1.0, 0.0, 0.0); face_r = vec3(0.0, 1.0, 0.0); face_u = vec3(0.0, 0.0, 1.0); face = 1.0; }
        } else if (lmag.y >= lmag.z) {
          if (lvec.y >= 0.0) { face_f = vec3(0.0, 1.0, 0.0); face_r = vec3(1.0, 0.0, 0.0); face_u = vec3(0.0, 0.0, 1.0); face = 2.0; }
          else { face_f = vec3(0.0, -1.0, 0.0); face_r = vec3(-1.0, 0.0, 0.0); face_u = vec3(0.0, 0.0, 1.0); face = 3.0; }
        } else {
          if (lvec.z >= 0.0) { face_f = vec3(0.0, 0.0, 1.0); face_r = vec3(0.0, 1.0, 0.0); face_u = vec3(1.0, 0.0, 0.0); face = 4.0; }
          else { face_f = vec3(0.0, 0.0, -1.0); face_r = vec3(0.0, -1.0, 0.0); face_u = vec3(1.0, 0.0, 0.0); face = 5.0; }
        }
        float axial = dot(lvec, face_f);
        if (axial > SHADOW_NEAR) {
          float zfar = max(u_light_radius[i], SHADOW_NEAR * 2.0);
          float pa = (zfar + SHADOW_NEAR) / (SHADOW_NEAR - zfar);
          float pb = (2.0 * zfar * SHADOW_NEAR) / (SHADOW_NEAR - zfar);
          vec2 cell_size = rect_size / vec2(SHADOW_CUBE_COLS, SHADOW_CUBE_ROWS);
          vec2 cell_lo = rect_lo + vec2(mod(face, SHADOW_CUBE_COLS), floor(face / SHADOW_CUBE_COLS)) * cell_size;
          vec2 face_uv = vec2(dot(lvec, face_r), dot(lvec, face_u)) / axial * 0.5 + 0.5;
          vec2 base = cell_lo + face_uv * cell_size;
          vec2 tap_lo = cell_lo + u_shadow_texel;
          vec2 tap_hi = cell_lo + cell_size - u_shadow_texel;
          float face_texels = cell_size.x / u_shadow_texel;
          float bias = 1.0 + axial * (2.0 / face_texels) * 2.0;
          lit = 0.0;
          for (int sy = 0; sy < 2; sy++) {
            for (int sx = 0; sx < 2; sx++) {
              vec2 off = (vec2(float(sx), float(sy)) - 0.5) * u_shadow_texel;
              float d = texture2D(u_shadow_map, clamp(base + off, tap_lo, tap_hi)).r;
              float stored = pb / ((2.0 * d - 1.0) + pa);
              lit += (axial - bias) > stored ? 0.0 : 1.0;
            }
          }
          lit *= 0.25;
        }
      }"),
    ("shadow-model", "      float lit = 1.0;
      vec2 rect_lo = u_light_atlas[i].xy;
      vec2 rect_size = u_light_atlas[i].zw;
      if (u_light_shadow[i] < 1.5) {
        vec4 lpos = u_light_matrix[i] * vec4(worldPosition, 1.0);
        if (lpos.w > 0.0) {
          vec3 lproj = lpos.xyz / lpos.w;
          if (lproj.x >= 0.0 && lproj.x <= 1.0 && lproj.y >= 0.0 && lproj.y <= 1.0 && lproj.z <= 1.0) {
            vec2 base = lproj.xy * rect_size + rect_lo;
            vec2 tap_lo = rect_lo + u_shadow_texel;
            vec2 tap_hi = rect_lo + rect_size - u_shadow_texel;
            lit = 0.0;
            for (int sy = 0; sy < 2; sy++) {
              for (int sx = 0; sx < 2; sx++) {
                vec2 off = (vec2(float(sx), float(sy)) - 0.5) * u_shadow_texel;
                float d = texture2D(u_shadow_map, clamp(base + off, tap_lo, tap_hi)).r;
                lit += (lproj.z - 0.0025) > d ? 0.0 : 1.0;
              }
            }
            lit *= 0.25;
          }
        }
      } else {
        vec3 lvec = worldPosition - u_light_pos[i];
        vec3 lmag = abs(lvec);
        vec3 face_f;
        vec3 face_r;
        vec3 face_u;
        float face;
        if (lmag.x >= lmag.y && lmag.x >= lmag.z) {
          if (lvec.x >= 0.0) { face_f = vec3(1.0, 0.0, 0.0); face_r = vec3(0.0, -1.0, 0.0); face_u = vec3(0.0, 0.0, 1.0); face = 0.0; }
          else { face_f = vec3(-1.0, 0.0, 0.0); face_r = vec3(0.0, 1.0, 0.0); face_u = vec3(0.0, 0.0, 1.0); face = 1.0; }
        } else if (lmag.y >= lmag.z) {
          if (lvec.y >= 0.0) { face_f = vec3(0.0, 1.0, 0.0); face_r = vec3(1.0, 0.0, 0.0); face_u = vec3(0.0, 0.0, 1.0); face = 2.0; }
          else { face_f = vec3(0.0, -1.0, 0.0); face_r = vec3(-1.0, 0.0, 0.0); face_u = vec3(0.0, 0.0, 1.0); face = 3.0; }
        } else {
          if (lvec.z >= 0.0) { face_f = vec3(0.0, 0.0, 1.0); face_r = vec3(0.0, 1.0, 0.0); face_u = vec3(1.0, 0.0, 0.0); face = 4.0; }
          else { face_f = vec3(0.0, 0.0, -1.0); face_r = vec3(0.0, -1.0, 0.0); face_u = vec3(1.0, 0.0, 0.0); face = 5.0; }
        }
        float axial = dot(lvec, face_f);
        if (axial > SHADOW_NEAR) {
          float zfar = max(u_light_radius[i], SHADOW_NEAR * 2.0);
          float pa = (zfar + SHADOW_NEAR) / (SHADOW_NEAR - zfar);
          float pb = (2.0 * zfar * SHADOW_NEAR) / (SHADOW_NEAR - zfar);
          vec2 cell_size = rect_size / vec2(SHADOW_CUBE_COLS, SHADOW_CUBE_ROWS);
          vec2 cell_lo = rect_lo + vec2(mod(face, SHADOW_CUBE_COLS), floor(face / SHADOW_CUBE_COLS)) * cell_size;
          vec2 face_uv = vec2(dot(lvec, face_r), dot(lvec, face_u)) / axial * 0.5 + 0.5;
          vec2 base = cell_lo + face_uv * cell_size;
          vec2 tap_lo = cell_lo + u_shadow_texel;
          vec2 tap_hi = cell_lo + cell_size - u_shadow_texel;
          float face_texels = cell_size.x / u_shadow_texel;
          float bias = 5.0 + axial * (2.0 / face_texels) * 6.0;
          lit = 0.0;
          for (int sy = 0; sy < 2; sy++) {
            for (int sx = 0; sx < 2; sx++) {
              vec2 off = (vec2(float(sx), float(sy)) - 0.5) * u_shadow_texel;
              float d = texture2D(u_shadow_map, clamp(base + off, tap_lo, tap_hi)).r;
              float stored = pb / ((2.0 * d - 1.0) + pa);
              lit += (axial - bias) > stored ? 0.0 : 1.0;
            }
          }
          lit *= 0.25;
        }
      }"),
    ("shadow-count", "64/64"),
];
