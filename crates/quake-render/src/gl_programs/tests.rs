use crate::gl_programs::*;
use crate::submissions::{
    AlphaTest, BatchFog, BatchLighting, BlendEnvironment, FogEffect, Q2FragmentLight,
    Q2ShadowProjection, Q2WorldPass,
};
use quake_contracts::math::{Vec3, Vec4};
use std::rc::Rc;

#[test]
fn mode_tables() {
    assert_eq!(alpha_mode(AlphaTest::None), 0);
    assert_eq!(alpha_mode(AlphaTest::Gt0), 1);
    assert_eq!(alpha_mode(AlphaTest::Lt128), 2);
    assert_eq!(alpha_mode(AlphaTest::Ge128), 3);
    assert_eq!(secondary_mode(None), 0);
    assert_eq!(secondary_mode(Some(BlendEnvironment::Modulate)), 1);
    assert_eq!(secondary_mode(Some(BlendEnvironment::Add)), 2);
    assert_eq!(secondary_mode(Some(BlendEnvironment::Replace)), 3);
}

#[test]
fn finite_uniforms_gates_the_midpoint() {
    finite_uniforms(&[0.0, 1.5, -2.0]).expect("finite");
    let err = finite_uniforms(&[3.5e38]).unwrap_err();
    assert_eq!(
        err,
        "RangeError: OpenGL lighting uniforms must be finite float32 values"
    );
    let err = finite_uniforms(&[f64::NAN]).unwrap_err();
    assert_eq!(
        err,
        "RangeError: OpenGL lighting uniforms must be finite float32 values"
    );
}

#[test]
fn fog_mode_matrix() {
    let state = stage_uniforms(None, AlphaTest::None, &BatchLighting::Vertex, false, &None)
        .expect("vertex");
    assert_eq!(state.fog_mode, 0);
    assert_eq!(state.lighting_mode, 0);
    let constant = stage_uniforms(
        None,
        AlphaTest::None,
        &BatchLighting::Vertex,
        false,
        &Some(BatchFog::Constant {
            color: Vec3 {
                x: 0.1,
                y: 0.2,
                z: 0.3,
            },
            amount: 0.4,
        }),
    )
    .expect("constant");
    assert_eq!(constant.fog_mode, 2);
    assert_eq!(constant.fog_amount, 0.4);
    assert_eq!(constant.fog_color.z, 0.3);
    for (effect, mode) in [
        (FogEffect::None, 0),
        (FogEffect::Color, 1),
        (FogEffect::Rgb, 3),
        (FogEffect::Alpha, 4),
        (FogEffect::Rgba, 5),
        (FogEffect::Overlay, 6),
    ] {
        let state = stage_uniforms(
            None,
            AlphaTest::Gt0,
            &BatchLighting::Vertex,
            true,
            &Some(BatchFog::Exp2 {
                effect: Some(effect),
                color: Vec3::default(),
                density: 0.25,
            }),
        )
        .expect("exp2");
        assert_eq!(state.fog_mode, mode);
        assert_eq!(state.fog_amount, 0.25);
        assert!(state.luminance_alpha);
        assert_eq!(state.alpha_mode, 1);
    }
}

#[test]
fn lighting_mode_matrix() {
    for (pass, mode) in [
        (Q2WorldPass::Lightmap, 1),
        (Q2WorldPass::Texture, 2),
        (Q2WorldPass::MaterialLightmap, 4),
        (Q2WorldPass::Model, 5),
    ] {
        let state = stage_uniforms(
            None,
            AlphaTest::None,
            &BatchLighting::Q2World {
                pass,
                atlas: None,
                lights: Rc::new(vec![]),
                world_positions: vec![],
                normals: vec![],
                shade_scale: None,
            },
            false,
            &None,
        )
        .expect("world");
        assert_eq!(state.lighting_mode, mode);
        assert_eq!(state.light_count, 0);
    }
}

#[test]
fn light_cap_and_radius_gates_verbatim() {
    let many: Vec<Q2FragmentLight> = (0..9)
        .map(|_| Q2FragmentLight {
            origin: Vec3::default(),
            radius: 1.0,
            color: Vec3 {
                x: 1.0,
                y: 1.0,
                z: 1.0,
            },
            scale: 1.0,
            cone: None,
            fraction: None,
            shadow: Q2ShadowProjection::None,
        })
        .collect();
    let err = stage_uniforms(
        None,
        AlphaTest::None,
        &BatchLighting::Q2World {
            pass: Q2WorldPass::Texture,
            atlas: None,
            lights: Rc::new(many),
            world_positions: vec![],
            normals: vec![],
            shade_scale: None,
        },
        false,
        &None,
    )
    .unwrap_err();
    assert_eq!(
        err,
        "RangeError: Q2 fragment lighting accepts at most eight selected lights per draw"
    );
    let flat = Q2FragmentLight {
        origin: Vec3::default(),
        radius: 0.0,
        color: Vec3 {
            x: 1.0,
            y: 1.0,
            z: 1.0,
        },
        scale: 1.0,
        cone: None,
        fraction: None,
        shadow: Q2ShadowProjection::None,
    };
    let err = stage_uniforms(
        None,
        AlphaTest::None,
        &BatchLighting::Q2World {
            pass: Q2WorldPass::Texture,
            atlas: None,
            lights: Rc::new(vec![flat]),
            world_positions: vec![Vec3::default()],
            normals: vec![Vec3::default()],
            shade_scale: None,
        },
        false,
        &None,
    )
    .unwrap_err();
    assert_eq!(err, "RangeError: Q2 fragment light radius must be positive");
    let mut shadowed = Q2FragmentLight {
        origin: Vec3::default(),
        radius: 1.0,
        color: Vec3 {
            x: 1.0,
            y: 1.0,
            z: 1.0,
        },
        scale: 1.0,
        cone: None,
        fraction: None,
        shadow: Q2ShadowProjection::Point {
            atlas_rect: Vec4 {
                x: 0.0,
                y: 0.0,
                z: 0.5,
                w: 0.5,
            },
        },
    };
    shadowed.shadow = Q2ShadowProjection::Point {
        atlas_rect: Vec4 {
            x: 0.0,
            y: 0.0,
            z: 0.5,
            w: 0.5,
        },
    };
    let err = stage_uniforms(
        None,
        AlphaTest::None,
        &BatchLighting::Q2World {
            pass: Q2WorldPass::Texture,
            atlas: None,
            lights: Rc::new(vec![shadowed]),
            world_positions: vec![Vec3::default()],
            normals: vec![Vec3::default()],
            shade_scale: None,
        },
        false,
        &None,
    )
    .unwrap_err();
    assert_eq!(err, "Q2 shadow receiver is missing its atlas");
}

#[test]
fn stage_shaders_match_oracle_byte_for_byte() {
    assert_eq!(
        crate::gl_programs::STAGE_VERTEX_SHADER,
        "#version 120
varying vec4 vertexColor;
varying vec2 coordinates0;
varying vec2 coordinates1;
varying vec3 worldPosition;
varying vec3 worldNormal;
void main() {
  gl_Position = gl_ModelViewProjectionMatrix * gl_Vertex;
  gl_ClipVertex = gl_ModelViewMatrix * gl_Vertex;
  vertexColor = clamp(gl_Color, 0.0, 1.0);
  coordinates0 = gl_MultiTexCoord0.xy;
  coordinates1 = gl_MultiTexCoord1.xy;
  worldPosition = gl_MultiTexCoord2.xyz;
  worldNormal = gl_MultiTexCoord3.xyz;
}
"
    );
    assert_eq!(crate::gl_programs::stage_fragment_shader(), "#version 120
uniform sampler2D primaryTexture;
uniform sampler2D secondaryTexture;
uniform int secondaryMode;
uniform int alphaMode;
uniform int u_fog_mode;
uniform vec3 u_fog_color;
uniform float u_fog_amount;
varying vec4 vertexColor;
varying vec2 coordinates0;
varying vec2 coordinates1;
varying vec3 worldPosition;
varying vec3 worldNormal;
uniform int u_lighting_mode;
uniform int u_luminance_alpha;
uniform int u_light_count;
uniform sampler2D u_shadow_map;
uniform float u_shadow_texel;
uniform float u_shadow_near;
uniform vec3 u_light_pos[8];
uniform float u_light_radius[8];
uniform vec3 u_light_color[8];
uniform float u_light_scale[8];
uniform vec3 u_light_cone_dir[8];
uniform float u_light_cone_cos[8];
uniform mat4 u_light_matrix[8];
uniform vec4 u_light_atlas[8];
uniform float u_light_shadow[8];
uniform vec3 u_light_frac[8];
uniform float u_shade_scale;
#define SHADOW_NEAR u_shadow_near
#define SHADOW_CUBE_COLS 3.0
#define SHADOW_CUBE_ROWS 2.0
vec3 dynamicLights() {
  vec3 shade = vec3(0.0);
  for (int i = 0; i < 8; i++) {
    if (i >= u_light_count) break;
    if (u_light_scale[i] == 0.0 || all(equal(u_light_color[i], vec3(0.0)))) continue;
    vec3 lightPosition = u_light_pos[i];
    float cone = u_light_cone_cos[i];
    if (cone == 0.0) lightPosition += worldNormal * 16.0;
    vec3 towardLight = lightPosition - worldPosition;
    float distance = length(towardLight);
    float radius = u_light_radius[i] + 64.0;
    float falloff = max(radius - distance - 64.0, 0.0) / radius;
    vec3 direction = towardLight / max(distance, 1.0);
    float lambert = u_light_color[i].r < 0.0 ? 1.0 : max(dot(worldNormal, direction), 0.0);
    vec3 result = u_light_color[i] * u_light_scale[i] * falloff * lambert;
    if (cone != 0.0) {
      float magnitude = -dot(direction, u_light_cone_dir[i]);
      result *= cone >= 1.0 ? 0.0 : max(1.0 - (1.0 - magnitude) / (1.0 - cone), 0.0);
    }
    if (u_light_shadow[i] != 0.0) {
      float lit = 1.0;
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
      }
      result *= lit;
    }
    shade += result;
  }
  return shade;
}
vec4 modelShadow(vec4 texel) {
  vec3 shade = vertexColor.rgb * u_shade_scale;
  vec3 keep = vec3(1.0);
  for (int i = 0; i < 8; i++) {
    if (i >= u_light_count) break;
    if (all(equal(u_light_frac[i], vec3(0.0)))) continue;
    if (u_light_shadow[i] != 0.0) {
      float lit = 1.0;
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
      }
      keep -= u_light_frac[i] * (1.0 - lit);
    }
  }
  shade *= max(keep, vec3(0.0));
  return vec4(texel.rgb * min(shade, vec3(1.0)), texel.a * vertexColor.a);
}
void main() {
  vec4 texel = texture2D(primaryTexture, coordinates0);
  if (u_luminance_alpha != 0) texel.rgb *= (texel.r + texel.g + texel.b) / 3.0 * vertexColor.a;
  vec4 color = clamp(texel * vertexColor, 0.0, 1.0);
  if (u_lighting_mode == 1) color = vec4(texel.rgb + dynamicLights(), 1.0);
  else if (u_lighting_mode == 2) color.rgb += dynamicLights();
  else if (u_lighting_mode == 3) color = modelShadow(texel);
  else if (u_lighting_mode == 4) color = vec4((texel.rgb + dynamicLights()) * vertexColor.rgb, texel.a * vertexColor.a);
  else if (u_lighting_mode == 5) {
    color = u_shade_scale > 0.0 ? modelShadow(texel) : texel * vertexColor;
    color.rgb += texel.rgb * dynamicLights();
  }
  if (secondaryMode != 0) {
    vec4 second = texture2D(secondaryTexture, coordinates1);
    if (secondaryMode == 1) color *= second;
    else if (secondaryMode == 2) color = vec4(color.rgb + second.rgb, color.a * second.a);
    else color = second;
    color = clamp(color, 0.0, 1.0);
  }
  float fogAmount = u_fog_mode == 2 ? u_fog_amount : 0.0;
  if (u_fog_mode != 0 && u_fog_mode != 2) {
    float distance = u_fog_amount / (64.0 * gl_FragCoord.w);
    fogAmount = 1.0 - exp(-distance * distance);
  }
  if (u_fog_mode != 0) color.rgb = clamp(color.rgb, 0.0, 1.0);
  if (u_fog_mode == 1 || u_fog_mode == 2) color.rgb = mix(color.rgb, u_fog_color, fogAmount);
  if (u_fog_mode == 3 || u_fog_mode == 5) color.rgb *= 1.0 - fogAmount;
  if (u_fog_mode == 4 || u_fog_mode == 5) color.a *= 1.0 - fogAmount;
  if (u_fog_mode == 6) color = vec4(u_fog_color, color.a * fogAmount);
  if (alphaMode == 1 && color.a <= 0.0) discard;
  if (alphaMode == 2 && color.a >= 0.5) discard;
  if (alphaMode == 3 && color.a < 0.5) discard;
  gl_FragColor = color;
}
");
}

use crate::gl::{GlCommand, GlDevice, RecordingGlDevice};

#[test]
fn stage_program_compiles_and_caches_uniforms() {
    let mut device = RecordingGlDevice::new();
    let mut stage = StageProgram::new(&mut device).expect("compile");
    assert_eq!(stage.program_id(), 1);
    assert_eq!(stage.depth_program_id(), 2);
    // Two programs compile: one CreateProgram per stage/depth pair.
    assert_eq!(device.count_where(|command| matches!(command, GlCommand::CreateProgram(_))), 2);
    stage
        .use_stage(&mut device, None, AlphaTest::None, &BatchLighting::Vertex, false, &None)
        .expect("use vertex");
    // Sampler bindings (ctor) + fog/secondary/alpha/luminance/lighting/count.
    assert_eq!(device.count_where(|command| matches!(command, GlCommand::Uniform1i { .. })), 9);
    stage
        .use_stage(&mut device, None, AlphaTest::None, &BatchLighting::Vertex, false, &None)
        .expect("use again");
    // Unchanged values are not re-uploaded.
    assert_eq!(device.count_where(|command| matches!(command, GlCommand::Uniform1i { .. })), 9);
    stage.use_depth(&mut device);
    stage.restore(&mut device, 7);
    assert_eq!(
        device.commands().iter().rev().find(|command| matches!(command, GlCommand::UseProgram(_))),
        Some(&GlCommand::UseProgram(7))
    );
}

#[test]
fn stage_program_uploads_light_uniforms() {
    let mut device = RecordingGlDevice::new();
    let mut stage = StageProgram::new(&mut device).expect("compile");
    device.clear();
    let light = Q2FragmentLight {
        origin: Vec3 { x: 10.0, y: 20.0, z: 30.0 },
        radius: 200.0,
        color: Vec3 { x: 1.0, y: 0.5, z: 0.25 },
        scale: 2.0,
        cone: None,
        fraction: None,
        shadow: Q2ShadowProjection::None,
    };
    let lighting = BatchLighting::Q2World {
        pass: Q2WorldPass::Lightmap,
        atlas: None,
        lights: Rc::new(vec![light]),
        world_positions: vec![],
        normals: vec![],
        shade_scale: None,
    };
    stage
        .use_stage(&mut device, None, AlphaTest::None, &lighting, false, &None)
        .expect("use lights");
    // UseProgram first, then the per-light position vec3.
    let commands = device.commands();
    let use_program = commands
        .iter()
        .position(|command| matches!(command, GlCommand::UseProgram(1)))
        .expect("stage program");
    let color = commands
        .iter()
        .position(|command| matches!(
            command,
            GlCommand::Uniform3f { x: 1.0, y: 0.5, z: 0.25, .. }
        ))
        .expect("light color");
    assert!(use_program < color);
    assert!(commands.iter().any(|command| matches!(
        command,
        GlCommand::Uniform1i { value: 1, .. }
    )));
    stage.close(&mut device);
    assert!(matches!(device.commands().last(), Some(GlCommand::DeleteProgram(2))));
}
