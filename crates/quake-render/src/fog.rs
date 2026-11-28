// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 fog fades and Q2 global/height fog.
//! Port of `src/materials/legacy-fog.ts`. TS numbers are IEEE-754 doubles,
//! so the fog math is carried in f64 throughout (`Vec3f64`).

use quake_formats::entities::{parse_q1_entities, Q1Entity};

pub use crate::vmath::Vec3f64;

fn clamp(value: f64) -> f64 {
    // JS `Math.min(1, Math.max(0, value))`; NaN propagates.
    if value < 0.0 {
        0.0
    } else if value > 1.0 {
        1.0
    } else {
        // JS prints -0 as 0 too.
        value + 0.0
    }
}

fn mix(a: Vec3f64, b: Vec3f64, fraction: f64) -> Vec3f64 {
    Vec3f64 {
        x: a.x + (b.x - a.x) * fraction,
        y: a.y + (b.y - a.y) * fraction,
        z: a.z + (b.z - a.z) * fraction,
    }
}

/// `Q1Fog` in `materials/legacy-fog.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q1Fog {
    pub density: f64,
    pub color: Vec3f64,
}

/// `Q1FogTransition` in `materials/legacy-fog.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q1FogTransition {
    pub previous: Q1Fog,
    pub target: Q1Fog,
    pub start: f64,
    pub duration: f64,
}

/// `Q1FogState` in `materials/legacy-fog.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q1FogState {
    previous: Q1Fog,
    target: Q1Fog,
    start: f64,
    duration: f64,
}

impl Default for Q1FogState {
    fn default() -> Self {
        Self::new()
    }
}

impl Q1FogState {
    pub fn new() -> Self {
        Self {
            previous: Q1Fog {
                density: 0.0,
                color: Vec3f64 {
                    x: 0.3,
                    y: 0.3,
                    z: 0.3,
                },
            },
            target: Q1Fog {
                density: 0.0,
                color: Vec3f64 {
                    x: 0.3,
                    y: 0.3,
                    z: 0.3,
                },
            },
            start: 0.0,
            duration: 0.0,
        }
    }

    /// `Q1FogState.update`.
    pub fn update(&mut self, value: &Q1Fog, time: f64, duration: f64) {
        self.previous = self.sample(time);
        self.target = Q1Fog {
            density: value.density.max(0.0),
            color: Vec3f64 {
                x: clamp(value.color.x),
                y: clamp(value.color.y),
                z: clamp(value.color.z),
            },
        };
        self.start = time;
        self.duration = duration.max(0.0);
    }

    /// `Q1FogState.capture`.
    pub fn capture(&self) -> Q1FogTransition {
        Q1FogTransition {
            previous: self.previous.clone(),
            target: self.target.clone(),
            start: self.start,
            duration: self.duration,
        }
    }

    /// `Q1FogState.install`.
    pub fn install(&mut self, transition: &Q1FogTransition) {
        self.previous = transition.previous.clone();
        self.target = transition.target.clone();
        self.start = transition.start;
        self.duration = transition.duration;
    }

    /// `Q1FogState.sample`.
    pub fn sample(&self, time: f64) -> Q1Fog {
        let fraction = if self.duration == 0.0 {
            1.0
        } else {
            clamp((time - self.start) / self.duration)
        };
        Q1Fog {
            density: self.previous.density
                + (self.target.density - self.previous.density) * fraction,
            color: mix(self.previous.color, self.target.color, fraction),
        }
    }
}

/// One worldspawn parser shared by simulation retention and seat
/// initialization (`q1WorldFog` in `materials/legacy-fog.ts`), extended
/// with Rerelease DOPA / MG1 `"fog_info_entity"` / `"info_fog"` support.
pub fn q1_world_fog(entities: &str) -> Result<Q1FogTransition, String> {
    let mut state = Q1FogState::new();
    let parsed = parse_q1_entities(entities)?;
    let Some(world) = parsed.first() else {
        return Ok(state.capture());
    };
    let world: &Q1Entity = world;
    let mut has_direct_fog = false;
    let mut fog_info_target: Option<String> = None;
    for property in &world.properties {
        let trimmed_key = property.key.trim_end();
        if trimmed_key.eq_ignore_ascii_case("fog_info_entity") {
            let target = property.value.trim();
            if !target.is_empty() {
                fog_info_target = Some(target.to_string());
            }
            continue;
        }
        if trimmed_key.strip_prefix('_').unwrap_or(trimmed_key) != "fog" {
            continue;
        }
        has_direct_fog = true;
        let mut defaults = [0.0f64, 0.3, 0.3, 0.3];
        for (index, token) in property.value.split_whitespace().take(4).enumerate() {
            match token.parse::<f64>() {
                Ok(value) if value.is_finite() => defaults[index] = value,
                _ => break,
            }
        }
        state.update(
            &Q1Fog {
                density: defaults[0],
                color: Vec3f64 {
                    x: defaults[1],
                    y: defaults[2],
                    z: defaults[3],
                },
            },
            0.0,
            0.0,
        );
    }
    if fog_info_target.is_some() || !has_direct_fog {
        fn prop_val<'a>(ent: &'a Q1Entity, name: &str) -> Option<&'a str> {
            ent.properties
                .iter()
                .rev()
                .find(|p| p.key.trim_end().eq_ignore_ascii_case(name))
                .map(|p| p.value.as_str())
        }
        fn is_info_fog(ent: &Q1Entity) -> bool {
            prop_val(ent, "classname")
                .map(|v| v.trim() == "info_fog")
                .unwrap_or(false)
        }
        let info_fog = match fog_info_target.as_deref() {
            Some(target) => parsed
                .iter()
                .skip(1)
                .find(|ent| {
                    is_info_fog(ent)
                        && prop_val(ent, "targetname")
                            .map(|v| v.trim() == target)
                            .unwrap_or(false)
                })
                .or_else(|| {
                    if !has_direct_fog {
                        parsed.iter().skip(1).find(|ent| is_info_fog(ent))
                    } else {
                        None
                    }
                }),
            None => parsed.iter().skip(1).find(|ent| is_info_fog(ent)),
        };
        if let Some(ent) = info_fog {
            let density = match prop_val(ent, "fog_density") {
                Some(raw) => match raw.trim().parse::<f64>() {
                    Ok(value) if value.is_finite() && value != 0.0 => value,
                    Ok(0.0) => 0.05,
                    _ => 0.05,
                },
                None => 0.05,
            };
            let mut rgb = [0.3f64, 0.3, 0.3];
            if let Some(raw_color) = prop_val(ent, "fog_color") {
                for (index, token) in raw_color.split_whitespace().take(3).enumerate() {
                    match token.parse::<f64>() {
                        Ok(value) if value.is_finite() => rgb[index] = value,
                        _ => break,
                    }
                }
                if rgb[0] > 1.0 || rgb[1] > 1.0 || rgb[2] > 1.0 {
                    rgb[0] /= 255.0;
                    rgb[1] /= 255.0;
                    rgb[2] /= 255.0;
                }
            }
            state.update(
                &Q1Fog {
                    density,
                    color: Vec3f64 {
                        x: rgb[0],
                        y: rgb[1],
                        z: rgb[2],
                    },
                },
                0.0,
                0.0,
            );
        }
    }
    Ok(state.capture())
}

/// `globalFogAmount` in `materials/legacy-fog.ts`.
pub fn global_fog_amount(density_scaled: f64, frag_depth: f64) -> f64 {
    let d = density_scaled * frag_depth;
    1.0 - (-(d * d)).exp()
}

/// `heightFogFraction` in `materials/legacy-fog.ts`.
/// Preserve q2repro's second subtraction of start in its authored height ramp.
pub fn height_fog_fraction(world_z: f64, start: f64, end: f64) -> f64 {
    if end == start {
        0.0
    } else {
        clamp((world_z - start - start) / (end - start))
    }
}

/// `heightFogDirZ` in `materials/legacy-fog.ts`.
pub fn height_fog_dir_z(direction_z: f64) -> f64 {
    // JS `Math.sign` maps 0 (and -0) to 0; Rust `signum` maps them to ±1.
    let sign = if direction_z > 0.0 {
        1.0
    } else if direction_z < 0.0 {
        -1.0
    } else {
        0.0
    };
    direction_z + 0.00001 * (1.0 - sign * sign)
}

/// `heightFogExtinction` in `materials/legacy-fog.ts`.
pub fn height_fog_extinction(
    view_z: f64,
    world_z: f64,
    start: f64,
    falloff: f64,
    direction_z: f64,
) -> f64 {
    let density = ((-falloff * (view_z - start)).exp() - (-falloff * (world_z - start)).exp())
        / (falloff * direction_z);
    1.0 - clamp((-density).exp())
}

/// `heightFogAmount` in `materials/legacy-fog.ts`.
pub fn height_fog_amount(density: f64, depth: f64, extinction: f64) -> f64 {
    (1.0 - (-(density * depth)).exp()) * extinction
}

/// Q2 fog parameters (`Extract<SceneFog, { kind: "q2" }>` in
/// `contracts/render.ts`), f64 flavor.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2Fog {
    pub color: Vec3f64,
    pub density: f64,
    pub sky_factor: f64,
    pub height_start_color: Vec3f64,
    pub height_start_distance: f64,
    pub height_end_color: Vec3f64,
    pub height_end_distance: f64,
    pub height_density: f64,
    pub height_falloff: f64,
}

/// `q2FogColor` in `materials/legacy-fog.ts`.
/// CPU fragment and GL shader implementations consume the same source terms.
pub fn q2_fog_color(
    color: Vec3f64,
    fog: &Q2Fog,
    point: Vec3f64,
    view: Vec3f64,
    depth: f64,
    sky: bool,
) -> Vec3f64 {
    let mut result = mix(
        color,
        fog.color,
        global_fog_amount(fog.density / 64.0, depth),
    );
    if fog.height_density > 0.0 && fog.height_falloff > 0.0 {
        let dx = point.x - view.x;
        let dy = point.y - view.y;
        let dz = point.z - view.z;
        let distance = (dx * dx + dy * dy + dz * dz).sqrt();
        let direction_z = height_fog_dir_z(if distance == 0.0 { 0.0 } else { dz / distance });
        let extinction = height_fog_extinction(
            view.z,
            point.z,
            fog.height_start_distance,
            fog.height_falloff,
            direction_z,
        );
        let amount = height_fog_amount(fog.height_density, depth, extinction);
        let height_color = mix(
            fog.height_start_color,
            fog.height_end_color,
            height_fog_fraction(point.z, fog.height_start_distance, fog.height_end_distance),
        );
        result = mix(
            result,
            Vec3f64 {
                x: height_color.x * extinction,
                y: height_color.y * extinction,
                z: height_color.z * extinction,
            },
            amount,
        );
    }
    if sky {
        result = mix(result, fog.color, fog.sky_factor);
    }
    result
}

/// `q1FogColor` in `materials/legacy-fog.ts`.
/// Q1 fog divides its wire density by 64 before the fixed-function EXP2 curve (`vkquake/Quake/gl_fog.c`).
pub fn q1_fog_color(color: Vec3f64, fog: &Q1Fog, depth: f64) -> Vec3f64 {
    mix(
        color,
        fog.color,
        global_fog_amount(fog.density / 64.0, depth),
    )
}

#[cfg(test)]
mod rerelease_fog_tests {
    use super::*;

    #[test]
    fn q1_world_fog_resolves_rerelease_info_fog_and_normalizes_byte_rgb() {
        let entities = r#"
{
"classname" "worldspawn"
"fog_info_entity" "dopa_fog"
}
{
"classname" "info_fog"
"targetname" "dopa_fog"
"fog_density" "0.08"
"fog_color" "65 130 255"
}
"#;
        let fog = q1_world_fog(entities).expect("valid entities").target;
        assert!((fog.density - 0.08).abs() < 1e-9);
        assert!((fog.color.x - 65.0 / 255.0).abs() < 1e-9);
        assert!((fog.color.y - 130.0 / 255.0).abs() < 1e-9);
        assert!((fog.color.z - 1.0).abs() < 1e-9);

        let unit_entities = r#"
{
"classname" "worldspawn"
}
{
"classname" "info_fog"
"fog_density" "0.12"
"fog_color" "0.25 0.5 0.75"
}
"#;
        let unit_fog = q1_world_fog(unit_entities).expect("valid entities").target;
        assert!((unit_fog.density - 0.12).abs() < 1e-9);
        assert!((unit_fog.color.x - 0.25).abs() < 1e-9);
        assert!((unit_fog.color.y - 0.5).abs() < 1e-9);
        assert!((unit_fog.color.z - 0.75).abs() < 1e-9);
    }
}
