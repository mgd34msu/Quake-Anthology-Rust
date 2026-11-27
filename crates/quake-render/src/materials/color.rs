// SPDX-License-Identifier: GPL-2.0-or-later
//! Stage color evaluation (port of `src/materials/color.ts`).
//! ComputeColors, R_BindAnimatedImage and entity lighting from Q3 renderer.

use crate::materials::deform::RendererNoise;
use crate::materials::geometry::MaterialVertex;
use crate::materials::material::AlphaGenerator;
use crate::materials::material::{
    evaluate_waveform, ColorGenerator, ShaderStage, SourceColorGenerator, Waveform,
};
use crate::materials::q3_lighting::EntityLighting;
use crate::vmath::{Vec3f64, Vec4f64};
use quake_core::renderer_math::inverse_sqrt32;

/// `StageColorContext` in `materials/color.ts`.
#[derive(Clone)]
pub struct StageColorContext<'a> {
    pub time: f64,
    pub identity_light: f64,
    pub entity_rgba: Vec4f64,
    pub lighting: Option<EntityLighting>,
    pub view_origin: Vec3f64,
    pub local_view_origin: Vec3f64,
    pub noise: &'a RendererNoise,
    pub previous_color: Vec4f64,
}

fn fround(value: f64) -> f64 {
    value as f32 as f64
}

fn byte(value: f64) -> Result<i64, String> {
    let integer = value.trunc();
    if !integer.is_finite() || integer < -2147483648.0 || integer > 2147483647.0 {
        return Err(
            "Shader color reaches undefined source float-to-integer conversion".to_string(),
        );
    }
    Ok((integer as i64) & 255)
}

fn normalized_byte(value: f64) -> Result<i64, String> {
    byte(fround(fround(value) * 255.0))
}

fn wave_byte(value: f64) -> Result<i64, String> {
    normalized_byte(value.clamp(0.0, 1.0))
}

fn dot3(a: Vec3f64, b: Vec3f64) -> f64 {
    fround(fround(fround(a.x * b.x) + fround(a.y * b.y)) + fround(a.z * b.z))
}

fn sub3(a: Vec3f64, b: Vec3f64) -> Vec3f64 {
    Vec3f64 {
        x: fround(a.x - b.x),
        y: fround(a.y - b.y),
        z: fround(a.z - b.z),
    }
}

fn scale3(value: Vec3f64, scale: f64) -> Vec3f64 {
    Vec3f64 {
        x: fround(value.x * scale),
        y: fround(value.y * scale),
        z: fround(value.z * scale),
    }
}

fn vec3(x: f64, y: f64, z: f64) -> Vec3f64 {
    Vec3f64 {
        x: fround(x),
        y: fround(y),
        z: fround(z),
    }
}

fn normalize_fast3(value: Vec3f64) -> Vec3f64 {
    let length = inverse_sqrt32(dot3(value, value) as f32) as f64;
    scale3(value, length)
}

/// `evaluateStageColor` in `materials/color.ts`.
pub fn evaluate_stage_color(
    stage: &ShaderStage,
    vertex: &MaterialVertex,
    context: &StageColorContext,
    skip_alpha: bool,
    source_rgb: Option<SourceColorGenerator>,
) -> Result<Vec4f64, String> {
    let color = evaluate_stage_rgb_color(stage, vertex, context, source_rgb)?;
    if skip_alpha {
        Ok(color)
    } else {
        let with_previous = StageColorContext {
            previous_color: color,
            ..context.clone()
        };
        evaluate_stage_alpha(stage, vertex, &with_previous, source_rgb)
    }
}

fn waveform_color(
    wave: &Waveform,
    time: f64,
    identity_light: f64,
    noise: &RendererNoise,
) -> Result<Vec4f64, String> {
    let glow = if wave.kind == WaveKind::Noise {
        fround(
            wave.base
                + fround(
                    noise.sample(
                        0.0,
                        0.0,
                        0.0,
                        fround(fround(time + wave.phase) * wave.frequency),
                    ) * wave.amplitude,
                ),
        )
    } else if wave.kind == WaveKind::None {
        fround(wave.base * identity_light)
    } else {
        fround(evaluate_waveform(wave, time)? * identity_light)
    };
    let color = wave_byte(glow)? as f64 / 255.0;
    Ok(Vec4f64 {
        x: color,
        y: color,
        z: color,
        w: 1.0,
    })
}

fn evaluate_stage_rgb_color(
    stage: &ShaderStage,
    vertex: &MaterialVertex,
    context: &StageColorContext,
    source_rgb: Option<SourceColorGenerator>,
) -> Result<Vec4f64, String> {
    let identity_light = context.identity_light;
    let entity_rgba = context.entity_rgba;
    let red;
    let green;
    let blue;
    let mut alpha = normalized_byte(context.previous_color.w)?;
    if source_rgb == Some(SourceColorGenerator::Bad) {
        let value = normalized_byte(identity_light)?;
        red = value;
        green = value;
        blue = value;
        alpha = value;
    } else {
        match &stage.rgb_gen {
            ColorGenerator::Identity => {
                red = 255;
                green = 255;
                blue = 255;
                alpha = 255;
            }
            ColorGenerator::IdentityLighting => {
                let value = normalized_byte(identity_light)?;
                red = value;
                green = value;
                blue = value;
                alpha = value;
            }
            ColorGenerator::Entity => {
                red = entity_rgba.x as i64;
                green = entity_rgba.y as i64;
                blue = entity_rgba.z as i64;
                alpha = entity_rgba.w as i64;
            }
            ColorGenerator::OneMinusEntity => {
                red = 255 - entity_rgba.x as i64;
                green = 255 - entity_rgba.y as i64;
                blue = 255 - entity_rgba.z as i64;
                alpha = 255 - entity_rgba.w as i64;
            }
            ColorGenerator::Vertex => {
                red = byte(fround(vertex.color.x * identity_light))?;
                green = byte(fround(vertex.color.y * identity_light))?;
                blue = byte(fround(vertex.color.z * identity_light))?;
                alpha = vertex.color.w as i64;
            }
            ColorGenerator::ExactVertex => {
                red = vertex.color.x as i64;
                green = vertex.color.y as i64;
                blue = vertex.color.z as i64;
                alpha = vertex.color.w as i64;
            }
            ColorGenerator::OneMinusVertex => {
                red = byte(fround((255.0 - vertex.color.x) * identity_light))?;
                green = byte(fround((255.0 - vertex.color.y) * identity_light))?;
                blue = byte(fround((255.0 - vertex.color.z) * identity_light))?;
            }
            ColorGenerator::Const { color } => {
                red = normalized_byte(color.x)?;
                green = normalized_byte(color.y)?;
                blue = normalized_byte(color.z)?;
                alpha = if let AlphaGenerator::Const { alpha: const_alpha } = &stage.alpha_gen {
                    byte(const_alpha * 255.0)?
                } else {
                    0
                };
            }
            ColorGenerator::Wave { wave } => {
                return waveform_color(wave, context.time, identity_light, context.noise);
            }
            ColorGenerator::LightingDiffuse => {
                if let Some(lighting) = &context.lighting {
                    let color = diffuse_color(vertex.normal, lighting);
                    red = color.x as i64;
                    green = color.y as i64;
                    blue = color.z as i64;
                    alpha = if dot3(vertex.normal, lighting.light_dir) <= 0.0 {
                        (lighting.ambient_light_int >> 24) as i64
                    } else {
                        255
                    };
                } else {
                    // World/bmodel surfaces referencing a `lightingDiffuse` shader have no
                    // entity light-grid sample; fall back gracefully to identity-lit white.
                    let value = normalized_byte(identity_light)?;
                    red = value;
                    green = value;
                    blue = value;
                    alpha = 255;
                }
            }
        }
    }
    Ok(Vec4f64 {
        x: (byte(red as f64)?) as f64 / 255.0,
        y: (byte(green as f64)?) as f64 / 255.0,
        z: (byte(blue as f64)?) as f64 / 255.0,
        w: (byte(alpha as f64)?) as f64 / 255.0,
    })
}

fn evaluate_stage_alpha(
    stage: &ShaderStage,
    vertex: &MaterialVertex,
    context: &StageColorContext,
    source_rgb: Option<SourceColorGenerator>,
) -> Result<Vec4f64, String> {
    let identity_light = context.identity_light;
    let entity_rgba = context.entity_rgba;
    let mut alpha = normalized_byte(context.previous_color.w)?;
    match &stage.alpha_gen {
        AlphaGenerator::Identity => {
            if source_rgb == Some(SourceColorGenerator::Bad)
                || (stage.rgb_gen != ColorGenerator::Identity
                    && (stage.rgb_gen != ColorGenerator::Vertex || identity_light != 1.0))
            {
                alpha = 255;
            }
        }
        AlphaGenerator::Entity => {
            // ParseStage compares alphaGen to CGEN_IDENTITY (2), which is AGEN_ENTITY.
            if source_rgb.is_some()
                || (stage.rgb_gen != ColorGenerator::Identity
                    && stage.rgb_gen != ColorGenerator::LightingDiffuse)
            {
                alpha = entity_rgba.w as i64;
            }
        }
        AlphaGenerator::OneMinusEntity => {
            alpha = 255 - entity_rgba.w as i64;
        }
        AlphaGenerator::Vertex => {
            alpha = vertex.color.w as i64;
        }
        AlphaGenerator::OneMinusVertex => {
            alpha = 255 - vertex.color.w as i64;
        }
        AlphaGenerator::Const { alpha: const_alpha } => {
            alpha = byte(const_alpha * 255.0)?;
        }
        AlphaGenerator::Wave { wave } => {
            let value = if wave.kind == WaveKind::Noise {
                fround(
                    wave.base
                        + fround(
                            context.noise.sample(
                                0.0,
                                0.0,
                                0.0,
                                fround(fround(context.time + wave.phase) * wave.frequency),
                            ) * wave.amplitude,
                        ),
                )
            } else if wave.kind == WaveKind::None {
                fround(wave.base)
            } else {
                evaluate_waveform(wave, context.time)?
            };
            alpha = wave_byte(value)?;
        }
        AlphaGenerator::Portal { range } => {
            if !range.is_finite() || *range <= 0.0 {
                alpha = 255;
            } else {
                let delta = sub3(vertex.position, context.view_origin);
                let ratio = fround(fround(dot3(delta, delta).sqrt()) / *range);
                alpha = if ratio.is_finite() {
                    wave_byte(ratio)?
                } else {
                    255
                };
            }
        }
        AlphaGenerator::LightingSpecular => {
            alpha = specular_alpha(vertex.position, vertex.normal, context.local_view_origin);
        }
    }
    Ok(Vec4f64 {
        x: context.previous_color.x,
        y: context.previous_color.y,
        z: context.previous_color.z,
        w: (byte(alpha as f64)?) as f64 / 255.0,
    })
}

/// `animatedPictureIndex` in `materials/color.ts`.
/// Keep animation phase aligned with the renderer's 1024-entry waveform table.
pub fn animated_picture_index(time: f64, frequency: f64, count: i64) -> Result<i64, String> {
    if count < 1 {
        return Err("Animated picture needs registered frames".to_string());
    }
    if !time.is_finite() || !frequency.is_finite() {
        return Err(
            "Animated picture index reaches undefined source float-to-int conversion".to_string(),
        );
    }
    let raw = time * frequency;
    let wrapped = raw.rem_euclid(count as f64);
    let value = fround(fround(wrapped) * 1024.0).trunc();
    let index = (value as i64) >> 10;
    Ok(index.rem_euclid(count))
}

/// `diffuseColor` in `materials/color.ts`.
/// RB_CalcDiffuseColor outputs unsigned bytes, including source truncation.
pub fn diffuse_color(normal: Vec3f64, lighting: &EntityLighting) -> Vec3f64 {
    let incoming = dot3(normal, lighting.light_dir);
    if incoming <= 0.0 {
        let packet = lighting.ambient_light_int;
        return Vec3f64 {
            x: (packet & 255) as f64,
            y: ((packet >> 8) & 255) as f64,
            z: ((packet >> 16) & 255) as f64,
        };
    }
    let component = |ambient: f64, directed: f64| -> f64 {
        (fround(ambient + fround(incoming * directed))
            .trunc()
            .min(255.0) as i64
            & 255) as f64
    };
    Vec3f64 {
        x: component(lighting.ambient_light.x, lighting.directed_light.x),
        y: component(lighting.ambient_light.y, lighting.directed_light.y),
        z: component(lighting.ambient_light.z, lighting.directed_light.z),
    }
}

/// `specularAlpha` in `materials/color.ts`.
/// The stock specular helper uses this fixed local light, not entity dynamic lights.
pub fn specular_alpha(position: Vec3f64, normal: Vec3f64, viewer_origin: Vec3f64) -> i64 {
    let light = normalize_fast3(sub3(
        Vec3f64 {
            x: -960.0,
            y: 1980.0,
            z: 96.0,
        },
        position,
    ));
    let d = dot3(normal, light);
    let reflected = vec3(
        fround(fround(normal.x * 2.0) * d) - light.x,
        fround(fround(normal.y * 2.0) * d) - light.y,
        fround(fround(normal.z * 2.0) * d) - light.z,
    );
    let viewer = sub3(viewer_origin, position);
    let mut l =
        fround(dot3(reflected, viewer) * (inverse_sqrt32(dot3(viewer, viewer) as f32) as f64));
    if l < 0.0 {
        return 0;
    }
    l = fround(l * l);
    l = fround(l * l);
    fround(l * 255.0).trunc().min(255.0) as i64
}

use crate::materials::material::WaveKind;
