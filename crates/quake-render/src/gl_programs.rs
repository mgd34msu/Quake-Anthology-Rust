// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 texture environments via the Q2 rerelease compatibility GLSL
//! submission convention. Port of `src/render/gl/programs.ts` (embedded
//! shader sources and the `StageProgram.use` uniform derivation).
//!
//! `compileProgram`/`StageProgram` (GL symbol calls, uniform location
//! caching, program lifetime) are staged out until the GL symbols land.

use crate::gl::GlDevice;
use crate::gl_shadow_shader::{shadow_factor_lines, ShadowReceiver};
use crate::submissions::{
    AlphaTest, BatchFog, BatchLighting, BlendEnvironment, Q2FragmentLight, Q2ModelShadowLight,
    Q2ShadowProjection, Q2WorldPass,
};
use quake_contracts::math::{Mat4, Vec3, Vec4};
use std::collections::HashMap;

/// `stageVertexShader` in `render/gl/programs.ts`.
pub const STAGE_VERTEX_SHADER: &str = "#version 120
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
";

/// `stageFragmentShader` in `render/gl/programs.ts`.
pub fn stage_fragment_shader() -> String {
    let mut lines: Vec<String> = vec![
        "#version 120",
        "uniform sampler2D primaryTexture;",
        "uniform sampler2D secondaryTexture;",
        "uniform int secondaryMode;",
        "uniform int alphaMode;",
        "uniform int u_fog_mode;",
        "uniform vec3 u_fog_color;",
        "uniform float u_fog_amount;",
        "varying vec4 vertexColor;",
        "varying vec2 coordinates0;",
        "varying vec2 coordinates1;",
        "varying vec3 worldPosition;",
        "varying vec3 worldNormal;",
        "uniform int u_lighting_mode;",
        "uniform int u_luminance_alpha;",
        "uniform int u_light_count;",
        "uniform sampler2D u_shadow_map;",
        "uniform float u_shadow_texel;",
        "uniform float u_shadow_near;",
        "uniform vec3 u_light_pos[8];",
        "uniform float u_light_radius[8];",
        "uniform vec3 u_light_color[8];",
        "uniform float u_light_scale[8];",
        "uniform vec3 u_light_cone_dir[8];",
        "uniform float u_light_cone_cos[8];",
        "uniform mat4 u_light_matrix[8];",
        "uniform vec4 u_light_atlas[8];",
        "uniform float u_light_shadow[8];",
        "uniform vec3 u_light_frac[8];",
        "uniform float u_shade_scale;",
        "#define SHADOW_NEAR u_shadow_near",
        "#define SHADOW_CUBE_COLS 3.0",
        "#define SHADOW_CUBE_ROWS 2.0",
        "vec3 dynamicLights() {",
        "  vec3 shade = vec3(0.0);",
        "  for (int i = 0; i < 8; i++) {",
        "    if (i >= u_light_count) break;",
        "    if (u_light_scale[i] == 0.0 || all(equal(u_light_color[i], vec3(0.0)))) continue;",
        "    vec3 lightPosition = u_light_pos[i];",
        "    float cone = u_light_cone_cos[i];",
        "    if (cone == 0.0) lightPosition += worldNormal * 16.0;",
        "    vec3 towardLight = lightPosition - worldPosition;",
        "    float distance = length(towardLight);",
        "    float radius = u_light_radius[i] + 64.0;",
        "    float falloff = max(radius - distance - 64.0, 0.0) / radius;",
        "    vec3 direction = towardLight / max(distance, 1.0);",
        "    float lambert = u_light_color[i].r < 0.0 ? 1.0 : max(dot(worldNormal, direction), 0.0);",
        "    vec3 result = u_light_color[i] * u_light_scale[i] * falloff * lambert;",
        "    if (cone != 0.0) {",
        "      float magnitude = -dot(direction, u_light_cone_dir[i]);",
        "      result *= cone >= 1.0 ? 0.0 : max(1.0 - (1.0 - magnitude) / (1.0 - cone), 0.0);",
        "    }",
        "    if (u_light_shadow[i] != 0.0) {",
    ]
    .into_iter()
    .map(str::to_string)
    .collect();
    lines.extend(shadow_factor_lines(ShadowReceiver::World));
    lines.extend(
        [
            "      result *= lit;",
            "    }",
            "    shade += result;",
            "  }",
            "  return shade;",
            "}",
            "vec4 modelShadow(vec4 texel) {",
            "  vec3 shade = vertexColor.rgb * u_shade_scale;",
            "  vec3 keep = vec3(1.0);",
            "  for (int i = 0; i < 8; i++) {",
            "    if (i >= u_light_count) break;",
            "    if (all(equal(u_light_frac[i], vec3(0.0)))) continue;",
            "    if (u_light_shadow[i] != 0.0) {",
        ]
        .into_iter()
        .map(str::to_string),
    );
    lines.extend(shadow_factor_lines(ShadowReceiver::Model));
    lines.extend(
        [
            "      keep -= u_light_frac[i] * (1.0 - lit);",
            "    }",
            "  }",
            "  shade *= max(keep, vec3(0.0));",
            "  return vec4(texel.rgb * min(shade, vec3(1.0)), texel.a * vertexColor.a);",
            "}",
            "void main() {",
            "  vec4 texel = texture2D(primaryTexture, coordinates0);",
            "  if (u_luminance_alpha != 0) texel.rgb *= (texel.r + texel.g + texel.b) / 3.0 * vertexColor.a;",
            "  vec4 color = clamp(texel * vertexColor, 0.0, 1.0);",
            "  if (u_lighting_mode == 1) color = vec4(texel.rgb + dynamicLights(), 1.0);",
            "  else if (u_lighting_mode == 2) color.rgb += dynamicLights();",
            "  else if (u_lighting_mode == 3) color = modelShadow(texel);",
            "  else if (u_lighting_mode == 4) color = vec4((texel.rgb + dynamicLights()) * vertexColor.rgb, texel.a * vertexColor.a);",
            "  else if (u_lighting_mode == 5) {",
            "    color = u_shade_scale > 0.0 ? modelShadow(texel) : texel * vertexColor;",
            "    color.rgb += texel.rgb * dynamicLights();",
            "  }",
            "  else if (u_lighting_mode == 6) color = clamp(vec4(texel.rgb * vertexColor.rgb * u_shade_scale, texel.a * vertexColor.a), 0.0, 1.0);",
            "  if (secondaryMode != 0) {",
            "    vec4 second = texture2D(secondaryTexture, coordinates1);",
            "    if (secondaryMode == 1) color *= second;",
            "    else if (secondaryMode == 2) color = vec4(color.rgb + second.rgb, color.a * second.a);",
            "    else color = second;",
            "    color = clamp(color, 0.0, 1.0);",
            "  }",
            "  float fogAmount = u_fog_mode == 2 ? u_fog_amount : 0.0;",
            "  if (u_fog_mode != 0 && u_fog_mode != 2) {",
            "    float distance = u_fog_amount / (64.0 * gl_FragCoord.w);",
            "    fogAmount = 1.0 - exp(-distance * distance);",
            "  }",
            "  if (u_fog_mode != 0) color.rgb = clamp(color.rgb, 0.0, 1.0);",
            "  if (u_fog_mode == 1 || u_fog_mode == 2) color.rgb = mix(color.rgb, u_fog_color, fogAmount);",
            "  if (u_fog_mode == 3 || u_fog_mode == 5) color.rgb *= 1.0 - fogAmount;",
            "  if (u_fog_mode == 4 || u_fog_mode == 5) color.a *= 1.0 - fogAmount;",
            "  if (u_fog_mode == 6) color = vec4(u_fog_color, color.a * fogAmount);",
            "  if (alphaMode == 1 && color.a <= 0.0) discard;",
            "  if (alphaMode == 2 && color.a >= 0.5) discard;",
            "  if (alphaMode == 3 && color.a < 0.5) discard;",
            "  gl_FragColor = color;",
            "}",
            "",
        ]
        .into_iter()
        .map(str::to_string),
    );
    lines.join("\n")
}

/// `alphaModes` in `render/gl/programs.ts`.
pub fn alpha_mode(test: AlphaTest) -> i32 {
    match test {
        AlphaTest::None => 0,
        AlphaTest::Gt0 => 1,
        AlphaTest::Lt128 => 2,
        AlphaTest::Ge128 => 3,
    }
}

/// `secondaryModes` in `render/gl/programs.ts`.
pub fn secondary_mode(environment: Option<BlendEnvironment>) -> i32 {
    match environment {
        None => 0,
        Some(BlendEnvironment::Modulate) => 1,
        Some(BlendEnvironment::Add) => 2,
        Some(BlendEnvironment::Replace) => 3,
    }
}

/// `finiteUniforms` in `render/gl/programs.ts`: a value rounds to a
/// finite float32 exactly when its magnitude stays under the float32
/// overflow midpoint; NaN poisons the running maximum.
pub fn finite_uniforms(values: &[f64]) -> Result<(), String> {
    let mut worst = 0.0f64;
    for value in values {
        let magnitude = value.abs();
        if !worst.is_nan() && (magnitude.is_nan() || magnitude > worst) {
            worst = magnitude;
        }
    }
    if worst.is_nan() || worst >= 3.402_823_567_797_336_6e38 {
        return Err(range_error(
            "OpenGL lighting uniforms must be finite float32 values",
        ));
    }
    Ok(())
}

fn range_error(message: &str) -> String {
    format!("RangeError: {message}")
}

/// Per-light uniform slot in `StageProgram.use`.
#[derive(Debug, Clone, PartialEq)]
pub struct LightUniforms {
    pub position: Option<Vec3>,
    pub radius: Option<f32>,
    pub color: Option<Vec3>,
    pub scale: Option<f32>,
    pub cone_cos: f32,
    pub cone_dir: Option<Vec3>,
    pub fraction: Option<Vec3>,
    pub shadow: f32,
    pub atlas_rect: Option<Vec4>,
    pub matrix: Option<Mat4>,
}

impl Default for LightUniforms {
    fn default() -> Self {
        LightUniforms {
            position: None,
            radius: None,
            color: None,
            scale: None,
            cone_cos: 0.0,
            cone_dir: None,
            fraction: None,
            shadow: 0.0,
            atlas_rect: None,
            matrix: None,
        }
    }
}

/// Uniform values derived by `StageProgram.use` (locations and GL
/// uploads are staged out).
#[derive(Debug, Clone, PartialEq)]
pub struct StageUniforms {
    pub fog_mode: i32,
    pub fog_color: Vec3,
    pub fog_amount: f64,
    pub secondary_mode: i32,
    pub alpha_mode: i32,
    pub luminance_alpha: bool,
    pub lighting_mode: i32,
    pub light_count: usize,
    pub shadow_texel: Option<f64>,
    pub shadow_near: Option<f64>,
    pub shade_scale: Option<f64>,
    pub lights: Vec<LightUniforms>,
}

/// `StageProgram.use` value derivation in `render/gl/programs.ts`.
pub fn stage_uniforms(
    environment: Option<BlendEnvironment>,
    alpha_test: AlphaTest,
    lighting: &BatchLighting,
    luminance_alpha: bool,
    fog: &Option<BatchFog>,
) -> Result<StageUniforms, String> {
    let (fog_mode, fog_color, fog_amount) = match fog {
        None => (0i32, Vec3::default(), 0.0f64),
        Some(BatchFog::Constant { color, amount }) => (2, *color, *amount),
        Some(BatchFog::Exp2 {
            effect,
            color,
            density,
        }) => {
            let mode = match effect {
                None => 1,
                Some(crate::submissions::FogEffect::None) => 0,
                Some(crate::submissions::FogEffect::Rgb) => 3,
                Some(crate::submissions::FogEffect::Alpha) => 4,
                Some(crate::submissions::FogEffect::Rgba) => 5,
                Some(crate::submissions::FogEffect::Overlay) => 6,
                Some(crate::submissions::FogEffect::Color) => 1,
            };
            (mode, *color, *density)
        }
    };
    let lighting_mode = match lighting {
        BatchLighting::Vertex => 0,
        BatchLighting::VertexOverbright { .. } => 6,
        BatchLighting::Q2ModelShadow { .. } => 3,
        BatchLighting::Q2World { pass, .. } => match pass {
            Q2WorldPass::Lightmap => 1,
            Q2WorldPass::MaterialLightmap => 4,
            Q2WorldPass::Model => 5,
            Q2WorldPass::Texture => 2,
        },
    };
    let light_count = match lighting {
        BatchLighting::Vertex | BatchLighting::VertexOverbright { .. } => 0,
        BatchLighting::Q2World { lights, .. } => lights.len(),
        BatchLighting::Q2ModelShadow { lights, .. } => lights.len(),
    };
    if light_count > 8 {
        return Err(range_error(
            "Q2 fragment lighting accepts at most eight selected lights per draw",
        ));
    }
    let shadow_texel_near = match lighting {
        BatchLighting::Q2World {
            atlas: Some(atlas), ..
        } => {
            finite_uniforms(&[atlas.texel_size, atlas.near_plane])?;
            if !(atlas.texel_size.is_finite() && atlas.texel_size > 0.0)
                || !(atlas.near_plane.is_finite() && atlas.near_plane > 0.0)
            {
                return Err(range_error(
                    "Q2 shadow atlas texel size and near plane must be positive",
                ));
            }
            Some((atlas.texel_size, atlas.near_plane))
        }
        BatchLighting::Q2ModelShadow { atlas, .. } => {
            finite_uniforms(&[atlas.texel_size, atlas.near_plane])?;
            if !(atlas.texel_size.is_finite() && atlas.texel_size > 0.0)
                || !(atlas.near_plane.is_finite() && atlas.near_plane > 0.0)
            {
                return Err(range_error(
                    "Q2 shadow atlas texel size and near plane must be positive",
                ));
            }
            Some((atlas.texel_size, atlas.near_plane))
        }
        _ => None,
    };
    let has_atlas = match lighting {
        BatchLighting::Q2World { atlas, .. } => atlas.is_some(),
        BatchLighting::Q2ModelShadow { .. } => true,
        BatchLighting::Vertex | BatchLighting::VertexOverbright { .. } => false,
    };
    let shade_scale = match lighting {
        BatchLighting::VertexOverbright { scale } => {
            finite_uniforms(&[*scale])?;
            Some(*scale)
        }
        BatchLighting::Q2ModelShadow { shade_scale, .. } => {
            finite_uniforms(&[*shade_scale])?;
            Some(*shade_scale)
        }
        BatchLighting::Q2World {
            pass: Q2WorldPass::Model,
            shade_scale,
            ..
        } => {
            let scale = shade_scale.unwrap_or(0.0);
            finite_uniforms(&[scale])?;
            Some(scale)
        }
        _ => None,
    };
    let mut light_uniforms = Vec::new();
    match lighting {
        BatchLighting::Vertex | BatchLighting::VertexOverbright { .. } => {}
        BatchLighting::Q2World { lights, .. } => {
            for light in lights.clone().iter() {
                let mut uniforms = derive_common(light, has_atlas)?;
                uniforms.color = Some(light.color);
                uniforms.scale = Some(light.scale as f32);
                uniforms.cone_cos = light
                    .cone
                    .as_ref()
                    .map_or(0.0, |cone| cone.cos_half_angle as f32);
                uniforms.cone_dir = light.cone.as_ref().map(|cone| cone.direction);
                uniforms.fraction = light.fraction;
                if let Some(cone) = &light.cone {
                    finite_uniforms(&[
                        cone.direction.x as f64,
                        cone.direction.y as f64,
                        cone.direction.z as f64,
                        cone.cos_half_angle,
                    ])?;
                }
                derive_light_uniforms_into(light, &mut uniforms, has_atlas)?;
                light_uniforms.push(uniforms);
            }
        }
        BatchLighting::Q2ModelShadow { lights, .. } => {
            for light in lights.clone().iter() {
                let mut uniforms = derive_common_model_light(light, has_atlas)?;
                derive_light_uniforms_into_light(light, &mut uniforms, has_atlas)?;
                light_uniforms.push(uniforms);
            }
        }
    }
    Ok(StageUniforms {
        fog_mode,
        fog_color,
        fog_amount,
        secondary_mode: secondary_mode(environment),
        alpha_mode: alpha_mode(alpha_test),
        luminance_alpha,
        lighting_mode,
        light_count,
        shadow_texel: shadow_texel_near.map(|pair| pair.0),
        shadow_near: shadow_texel_near.map(|pair| pair.1),
        shade_scale,
        lights: light_uniforms,
    })
}

fn derive_common(light: &Q2FragmentLight, _has_atlas: bool) -> Result<LightUniforms, String> {
    finite_uniforms(&[
        light.origin.x as f64,
        light.origin.y as f64,
        light.origin.z as f64,
        light.radius,
    ])?;
    if light.radius <= 0.0 {
        return Err(range_error("Q2 fragment light radius must be positive"));
    }
    finite_uniforms(&[
        light.color.x as f64,
        light.color.y as f64,
        light.color.z as f64,
        light.scale,
    ])?;
    Ok(LightUniforms {
        position: Some(light.origin),
        radius: Some(light.radius as f32),
        ..LightUniforms::default()
    })
}

fn derive_common_model_light(
    light: &Q2ModelShadowLight,
    _has_atlas: bool,
) -> Result<LightUniforms, String> {
    finite_uniforms(&[
        light.origin.x as f64,
        light.origin.y as f64,
        light.origin.z as f64,
        light.radius,
    ])?;
    if light.radius <= 0.0 {
        return Err(range_error("Q2 fragment light radius must be positive"));
    }
    finite_uniforms(&[
        light.fraction.x as f64,
        light.fraction.y as f64,
        light.fraction.z as f64,
    ])?;
    Ok(LightUniforms {
        position: Some(light.origin),
        radius: Some(light.radius as f32),
        fraction: Some(light.fraction),
        ..LightUniforms::default()
    })
}

fn derive_light_uniforms_into(
    light: &Q2FragmentLight,
    uniforms: &mut LightUniforms,
    has_atlas: bool,
) -> Result<(), String> {
    if let Some(fraction) = light.fraction {
        finite_uniforms(&[fraction.x as f64, fraction.y as f64, fraction.z as f64])?;
    }
    derive_shadow_uniforms(&light.shadow, uniforms, has_atlas)
}

fn derive_light_uniforms_into_light(
    light: &Q2ModelShadowLight,
    uniforms: &mut LightUniforms,
    has_atlas: bool,
) -> Result<(), String> {
    derive_shadow_uniforms(&light.shadow, uniforms, has_atlas)
}

fn derive_shadow_uniforms(
    shadow: &Q2ShadowProjection,
    uniforms: &mut LightUniforms,
    has_atlas: bool,
) -> Result<(), String> {
    let (kind, atlas_rect, matrix) = match shadow {
        Q2ShadowProjection::None => (0.0f32, None, None),
        Q2ShadowProjection::Cone { matrix, atlas_rect } => (1.0, Some(*atlas_rect), Some(*matrix)),
        Q2ShadowProjection::Point { atlas_rect } => (2.0, Some(*atlas_rect), None),
    };
    if kind != 0.0 && !has_atlas {
        return Err("Q2 shadow receiver is missing its atlas".to_string());
    }
    uniforms.shadow = kind;
    uniforms.atlas_rect = atlas_rect;
    uniforms.matrix = matrix;
    if let Some(rect) = atlas_rect {
        finite_uniforms(&[rect.x as f64, rect.y as f64, rect.z as f64, rect.w as f64])?;
    }
    if let Some(matrix) = matrix {
        finite_uniforms(&matrix.iter().map(|v| *v as f64).collect::<Vec<_>>())?;
    }
    Ok(())
}

/// Depth-only program vertex source (`StageProgram` constructor).
pub const DEPTH_VERTEX_SHADER: &str = "#version 120
void main() { gl_Position = gl_Vertex; }
";

/// Depth-only program fragment source (`StageProgram` constructor).
pub const DEPTH_FRAGMENT_SHADER: &str = "#version 120
void main() { gl_FragColor = vec4(1.0); }
";

/// `compileProgram` in `render/gl/programs.ts` (creation, compilation and
/// link checks, shader cleanup).
pub fn compile_program(
    device: &mut dyn GlDevice,
    vertex: &str,
    fragment: &str,
) -> Result<u32, String> {
    let mut shaders: Vec<u32> = Vec::new();
    let mut program = 0u32;
    let fail =
        |device: &mut dyn GlDevice, program: u32, shaders: &[u32], message: String| -> String {
            if program != 0 {
                device.delete_program(program);
            }
            for shader in shaders {
                device.delete_shader(*shader);
            }
            message
        };
    for (kind, source) in [(0x8b31, vertex), (0x8b30, fragment)] {
        let shader = device.create_shader(kind);
        if shader == 0 {
            return Err(fail(
                device,
                program,
                &shaders,
                "OpenGL could not allocate a shader".to_string(),
            ));
        }
        shaders.push(shader);
        device.shader_source(shader, source);
        device.compile_shader(shader);
        if !device.get_shader_compile_status(shader) {
            let log = device.get_shader_info_log(shader);
            return Err(fail(
                device,
                program,
                &shaders,
                format!("OpenGL shader compilation failed: {log}"),
            ));
        }
    }
    program = device.create_program();
    if program == 0 {
        return Err(fail(
            device,
            program,
            &shaders,
            "OpenGL could not allocate a program".to_string(),
        ));
    }
    for shader in &shaders {
        device.attach_shader(program, *shader);
    }
    device.link_program(program);
    if !device.get_program_link_status(program) {
        let log = device.get_program_info_log(program);
        return Err(fail(
            device,
            program,
            &shaders,
            format!("OpenGL program link failed: {log}"),
        ));
    }
    for shader in &shaders {
        device.delete_shader(*shader);
    }
    Ok(program)
}

/// `StageProgram` in `render/gl/programs.ts`: compiled stage + depth
/// programs with uniform-location caching and changed-value-only
/// uploads, driven through [`GlDevice`].
pub struct StageProgram {
    program: u32,
    depth_program: u32,
    uniforms: HashMap<String, i32>,
    integers: HashMap<String, i32>,
    scalars: HashMap<String, f32>,
    vectors3: HashMap<String, [f32; 3]>,
    vectors4: HashMap<String, [f32; 4]>,
    matrices: HashMap<String, [f32; 16]>,
    closed: bool,
}

impl StageProgram {
    /// `new StageProgram(context)` in `render/gl/programs.ts`.
    pub fn new(device: &mut dyn GlDevice) -> Result<Self, String> {
        let program = compile_program(device, STAGE_VERTEX_SHADER, &stage_fragment_shader())?;
        let depth_program =
            match compile_program(device, DEPTH_VERTEX_SHADER, DEPTH_FRAGMENT_SHADER) {
                Ok(depth_program) => depth_program,
                Err(error) => {
                    device.delete_program(program);
                    return Err(error);
                }
            };
        let mut stage = StageProgram {
            program,
            depth_program,
            uniforms: HashMap::new(),
            integers: HashMap::new(),
            scalars: HashMap::new(),
            vectors3: HashMap::new(),
            vectors4: HashMap::new(),
            matrices: HashMap::new(),
            closed: false,
        };
        let setup = (|| {
            device.use_program(stage.program);
            stage.set_integer(device, "primaryTexture", 0)?;
            stage.set_integer(device, "secondaryTexture", 1)?;
            stage.set_integer(device, "u_shadow_map", 2)?;
            device.use_program(0);
            Ok::<(), String>(())
        })();
        if let Err(error) = setup {
            device.delete_program(program);
            device.delete_program(depth_program);
            return Err(error);
        }
        Ok(stage)
    }

    /// Compiled stage program id (`program` in TS).
    pub fn program_id(&self) -> u32 {
        self.program
    }

    /// Compiled depth program id (`depthProgram` in TS).
    pub fn depth_program_id(&self) -> u32 {
        self.depth_program
    }

    fn uniform(&mut self, device: &dyn GlDevice, name: &str) -> Result<i32, String> {
        if let Some(location) = self.uniforms.get(name) {
            return Ok(*location);
        }
        let location = device.get_uniform_location(self.program, name);
        if location < 0 {
            return Err(format!("OpenGL stage uniform is missing: {name}"));
        }
        self.uniforms.insert(name.to_string(), location);
        Ok(location)
    }

    fn set_integer(
        &mut self,
        device: &mut dyn GlDevice,
        name: &str,
        value: i32,
    ) -> Result<(), String> {
        let location = self.uniform(device, name)?;
        if self.integers.get(name) == Some(&value) {
            return Ok(());
        }
        device.uniform1i(location, value);
        self.integers.insert(name.to_string(), value);
        Ok(())
    }

    fn set_scalar(
        &mut self,
        device: &mut dyn GlDevice,
        name: &str,
        value: f32,
    ) -> Result<(), String> {
        let location = self.uniform(device, name)?;
        if self
            .scalars
            .get(name)
            .is_some_and(|old| old.to_bits() == value.to_bits())
        {
            return Ok(());
        }
        device.uniform1f(location, value);
        self.scalars.insert(name.to_string(), value);
        Ok(())
    }

    fn set_vector3(
        &mut self,
        device: &mut dyn GlDevice,
        name: &str,
        value: [f32; 3],
    ) -> Result<(), String> {
        let location = self.uniform(device, name)?;
        if self.vectors3.get(name) == Some(&value) {
            return Ok(());
        }
        device.uniform3f(location, value[0], value[1], value[2]);
        self.vectors3.insert(name.to_string(), value);
        Ok(())
    }

    fn set_vector4(
        &mut self,
        device: &mut dyn GlDevice,
        name: &str,
        value: [f32; 4],
    ) -> Result<(), String> {
        let location = self.uniform(device, name)?;
        if self.vectors4.get(name) == Some(&value) {
            return Ok(());
        }
        device.uniform4f(location, value[0], value[1], value[2], value[3]);
        self.vectors4.insert(name.to_string(), value);
        Ok(())
    }

    fn set_matrix(
        &mut self,
        device: &mut dyn GlDevice,
        name: &str,
        value: [f32; 16],
    ) -> Result<(), String> {
        let location = self.uniform(device, name)?;
        if self.matrices.get(name) == Some(&value) {
            return Ok(());
        }
        device.uniform_matrix4fv(location, value);
        self.matrices.insert(name.to_string(), value);
        Ok(())
    }

    /// `StageProgram.use` in `render/gl/programs.ts`.
    pub fn use_stage(
        &mut self,
        device: &mut dyn GlDevice,
        environment: Option<BlendEnvironment>,
        alpha_test: AlphaTest,
        lighting: &BatchLighting,
        luminance_alpha: bool,
        fog: &Option<BatchFog>,
    ) -> Result<(), String> {
        if self.closed {
            return Err("OpenGL stage program is closed".to_string());
        }
        let uniforms = stage_uniforms(environment, alpha_test, lighting, luminance_alpha, fog)?;
        device.use_program(self.program);
        self.set_integer(device, "u_fog_mode", uniforms.fog_mode)?;
        self.set_vector3(
            device,
            "u_fog_color",
            [
                uniforms.fog_color.x,
                uniforms.fog_color.y,
                uniforms.fog_color.z,
            ],
        )?;
        self.set_scalar(device, "u_fog_amount", uniforms.fog_amount as f32)?;
        self.set_integer(device, "secondaryMode", uniforms.secondary_mode)?;
        self.set_integer(device, "alphaMode", uniforms.alpha_mode)?;
        self.set_integer(
            device,
            "u_luminance_alpha",
            if uniforms.luminance_alpha { 1 } else { 0 },
        )?;
        self.set_integer(device, "u_lighting_mode", uniforms.lighting_mode)?;
        if matches!(lighting, BatchLighting::Vertex) {
            self.set_integer(device, "u_light_count", 0)?;
            return Ok(());
        }
        if matches!(lighting, BatchLighting::VertexOverbright { .. }) {
            self.set_integer(device, "u_light_count", 0)?;
            if let Some(scale) = uniforms.shade_scale {
                self.set_scalar(device, "u_shade_scale", scale as f32)?;
            }
            return Ok(());
        }
        self.set_integer(device, "u_light_count", uniforms.light_count as i32)?;
        if let Some(texel) = uniforms.shadow_texel {
            self.set_scalar(device, "u_shadow_texel", texel as f32)?;
        }
        if let Some(near) = uniforms.shadow_near {
            self.set_scalar(device, "u_shadow_near", near as f32)?;
        }
        if let Some(scale) = uniforms.shade_scale {
            self.set_scalar(device, "u_shade_scale", scale as f32)?;
        }
        for (index, light) in uniforms.lights.iter().enumerate() {
            let position = light.position.unwrap_or(Vec3::default());
            self.set_vector3(
                device,
                &format!("u_light_pos[{index}]"),
                [position.x, position.y, position.z],
            )?;
            self.set_scalar(
                device,
                &format!("u_light_radius[{index}]"),
                light.radius.unwrap_or(0.0),
            )?;
            if let Some(color) = light.color {
                self.set_vector3(
                    device,
                    &format!("u_light_color[{index}]"),
                    [color.x, color.y, color.z],
                )?;
                self.set_scalar(
                    device,
                    &format!("u_light_scale[{index}]"),
                    light.scale.unwrap_or(0.0),
                )?;
                self.set_scalar(
                    device,
                    &format!("u_light_cone_cos[{index}]"),
                    light.cone_cos,
                )?;
                let direction = light.cone_dir.unwrap_or(Vec3::default());
                self.set_vector3(
                    device,
                    &format!("u_light_cone_dir[{index}]"),
                    [direction.x, direction.y, direction.z],
                )?;
            }
            let fraction = light.fraction.unwrap_or(Vec3::default());
            self.set_vector3(
                device,
                &format!("u_light_frac[{index}]"),
                [fraction.x, fraction.y, fraction.z],
            )?;
            self.set_scalar(device, &format!("u_light_shadow[{index}]"), light.shadow)?;
            if let Some(rect) = light.atlas_rect {
                self.set_vector4(
                    device,
                    &format!("u_light_atlas[{index}]"),
                    [rect.x, rect.y, rect.z, rect.w],
                )?;
                if let Some(matrix) = light.matrix {
                    self.set_matrix(device, &format!("u_light_matrix[{index}]"), matrix)?;
                }
            }
        }
        Ok(())
    }

    /// `StageProgram.useDepth` in `render/gl/programs.ts`.
    pub fn use_depth(&mut self, device: &mut dyn GlDevice) {
        device.use_program(self.depth_program);
    }

    /// `StageProgram.restore` in `render/gl/programs.ts`.
    pub fn restore(&mut self, device: &mut dyn GlDevice, program: u32) {
        device.use_program(program);
    }

    /// `StageProgram.close` in `render/gl/programs.ts`.
    pub fn close(&mut self, device: &mut dyn GlDevice) {
        if self.closed {
            return;
        }
        device.use_program(0);
        device.delete_program(self.program);
        device.delete_program(self.depth_program);
        self.closed = true;
        self.integers.clear();
        self.scalars.clear();
        self.vectors3.clear();
        self.vectors4.clear();
        self.matrices.clear();
    }
}
