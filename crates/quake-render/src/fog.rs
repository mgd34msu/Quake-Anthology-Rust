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
/// initialization (`q1WorldFog` in `materials/legacy-fog.ts`).
pub fn q1_world_fog(entities: &str) -> Result<Q1FogTransition, String> {
    let mut state = Q1FogState::new();
    let parsed = parse_q1_entities(entities)?;
    let Some(world) = parsed.first() else {
        return Ok(state.capture());
    };
    let world: &Q1Entity = world;
    for property in &world.properties {
        if property
            .key
            .strip_prefix('_')
            .unwrap_or(&property.key)
            .trim_end()
            != "fog"
        {
            continue;
        }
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
/// Quakespasm divides its wire density by 64 before the fixed-function EXP2 curve.
pub fn q1_fog_color(color: Vec3f64, fog: &Q1Fog, depth: f64) -> Vec3f64 {
    mix(
        color,
        fog.color,
        global_fog_amount(fog.density / 64.0, depth),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    mod fog_goldens;

    fn js_num(value: f64) -> String {
        // JS String(number): decimal notation, but scientific notation for
        // |x| < 1e-6 (x != 0) and |x| >= 1e21. Rust {} is shortest
        // round-trip for decimals; {:e} matches JS exponential digits.
        if value != 0.0 && (value.abs() < 1e-6 || value.abs() >= 1e21) {
            format!("{value:e}")
        } else {
            format!("{value}")
        }
    }

    fn vec_str(color: &Vec3f64) -> String {
        format!(
            "({},{},{})",
            js_num(color.x),
            js_num(color.y),
            js_num(color.z)
        )
    }

    /// Oracle observations from `/tmp/fog_golden.ts` (Bun; exact doubles).
    #[test]
    fn fog_matches_oracle() {
        let mut got: Vec<(String, String)> = Vec::new();

        for density in [0.0, 0.04, 0.25, 1.0] {
            for depth in [0.0, 1.0, 7.5, 40.0] {
                got.push((
                    format!("global-{density}-{depth}"),
                    js_num(global_fog_amount(density, depth)),
                ));
            }
        }
        for z in [0.0, 1.0, 20.0, -5.0, 3.0] {
            for start in [0.0, 4.0] {
                for end in [40.0, 4.0, -20.0] {
                    got.push((
                        format!("hfrac-{z}-{start}-{end}"),
                        js_num(height_fog_fraction(z, start, end)),
                    ));
                }
            }
        }
        for dz in [0.0, 1.0, -1.0, 0.5] {
            got.push((format!("hdir-{dz}"), js_num(height_fog_dir_z(dz))));
        }
        for (view_z, world_z, start, falloff) in [
            (0.0, 10.0, 2.0, 0.1),
            (20.0, -5.0, 0.0, 0.05),
            (40.0, 100.0, 10.0, 1.0),
        ] {
            let extinction = height_fog_extinction(view_z, world_z, start, falloff, 0.5);
            got.push((
                format!("hext-{view_z}-{world_z}-{start}-{falloff}"),
                js_num(extinction),
            ));
            got.push((
                format!("hdepth-{view_z}-{world_z}"),
                js_num(height_fog_amount(0.2, view_z + 1.0, extinction)),
            ));
        }

        let q1fog = Q1Fog {
            density: 0.5,
            color: Vec3f64 {
                x: 0.2,
                y: 0.3,
                z: 0.4,
            },
        };
        let base = Vec3f64 {
            x: 0.9,
            y: 0.8,
            z: 0.7,
        };
        for depth in [0.0, 5.0, 20.0] {
            got.push((
                format!("q1color-{depth}"),
                vec_str(&q1_fog_color(base, &q1fog, depth)),
            ));
        }

        let q2fog = Q2Fog {
            color: Vec3f64 {
                x: 0.1,
                y: 0.2,
                z: 0.3,
            },
            density: 0.16,
            sky_factor: 0.5,
            height_start_color: Vec3f64 {
                x: 0.3,
                y: 0.3,
                z: 0.3,
            },
            height_start_distance: 0.0,
            height_end_color: Vec3f64 {
                x: 0.5,
                y: 0.5,
                z: 0.5,
            },
            height_end_distance: 40.0,
            height_density: 0.2,
            height_falloff: 0.1,
        };
        let point = Vec3f64 {
            x: 3.0,
            y: 4.0,
            z: 10.0,
        };
        let view = Vec3f64 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        };
        for sky in [false, true] {
            got.push((
                format!("q2color-sky{sky}"),
                vec_str(&q2_fog_color(base, &q2fog, point, view, 10.0, sky)),
            ));
        }
        let mut flat = q2fog.clone();
        flat.height_density = 0.0;
        for sky in [false, true] {
            got.push((
                format!("q2flat-sky{sky}"),
                vec_str(&q2_fog_color(base, &flat, point, view, 10.0, sky)),
            ));
        }

        let mut state = Q1FogState::new();
        let sample = state.sample(0.0);
        got.push((
            "state-init".to_string(),
            format!("{}:{}", vec_str(&sample.color), js_num(sample.density)),
        ));
        state.update(
            &Q1Fog {
                density: 0.4,
                color: Vec3f64 {
                    x: 0.1,
                    y: 0.2,
                    z: 0.3,
                },
            },
            0.0,
            0.0,
        );
        let sample = state.sample(0.0);
        got.push((
            "state-instant".to_string(),
            format!("{}:{}", vec_str(&sample.color), js_num(sample.density)),
        ));
        state.update(
            &Q1Fog {
                density: 0.8,
                color: Vec3f64 {
                    x: 0.9,
                    y: 0.9,
                    z: 0.9,
                },
            },
            0.0,
            2.0,
        );
        for t in [0.0, 0.5, 1.0, 2.0, 3.0] {
            let sample = state.sample(t);
            got.push((
                format!("state-half-t{t}"),
                format!("{}:{}", vec_str(&sample.color), js_num(sample.density)),
            ));
        }
        state.update(
            &Q1Fog {
                density: 0.2,
                color: Vec3f64 {
                    x: 0.0,
                    y: 0.0,
                    z: 0.0,
                },
            },
            10.0,
            0.0,
        );
        let sample = state.sample(10.0);
        got.push((
            "state-zero-duration".to_string(),
            format!("{}:{}", vec_str(&sample.color), js_num(sample.density)),
        ));
        let capture = state.capture();
        state.update(
            &Q1Fog {
                density: 0.9,
                color: Vec3f64 {
                    x: 1.0,
                    y: 1.0,
                    z: 1.0,
                },
            },
            20.0,
            1.0,
        );
        got.push((
            "state-captured".to_string(),
            format!(
                "{}:{}->{}",
                vec_str(&capture.previous.color),
                js_num(capture.previous.density),
                js_num(capture.target.density)
            ),
        ));
        state.install(&capture);
        let sample = state.sample(20.0);
        got.push((
            "state-installed".to_string(),
            format!("{}:{}", vec_str(&sample.color), js_num(sample.density)),
        ));

        for (name, text) in [
            ("empty", ""),
            ("one", "{ \"classname\" \"worldspawn\" \"fog\" \"0.2 0.1 0.2 0.3\" }"),
            ("two", "{ \"classname\" \"worldspawn\" } { \"classname\" \"info_player_start\" \"origin\" \"0 0 0\" }"),
            ("comments", "// lead comment\n{ \"classname\" \"worldspawn\" } // trail\n"),
            ("unquoted", "{ classname worldspawn }"),
            ("underscore", "{ \"classname\" \"worldspawn\" \"_fog\" \"0.3 0.4 0.5 0.6\" }"),
            ("nofog", "{ \"classname\" \"worldspawn\" \"message\" \"hello there\" }"),
        ] {
            let entities = parse_q1_entities(text).unwrap();
            for entity in &entities {
                got.push((
                    format!("entities-{name}"),
                    entity
                        .properties
                        .iter()
                        .map(|property| format!("{}={}", property.key, property.value))
                        .collect::<Vec<_>>()
                        .join("|"),
                ));
            }
        }

        for (name, text) in [
            ("none", "{ \"classname\" \"worldspawn\" }"),
            ("standard", "{ \"classname\" \"worldspawn\" \"fog\" \"0.5 0.1 0.2 0.3\" }"),
            ("partial", "{ \"classname\" \"worldspawn\" \"fog\" \"0.5\" }"),
            ("underscored", "{ \"classname\" \"worldspawn\" \"_fog\" \"0.25 0.4 0.5 0.6\" }"),
            ("bad", "{ \"classname\" \"worldspawn\" \"fog\" \"0.5 blah 0.2 0.3\" }"),
            ("other-first", "{ \"classname\" \"other\" \"message\" \"x\" } { \"classname\" \"worldspawn\" \"fog\" \"0.75 0.1 0.1 0.1\" }"),
        ] {
            let transition = q1_world_fog(text).unwrap();
            got.push((
                format!("worldfog-{name}"),
                format!(
                    "{}:{}->{}:{}@{}+{}",
                    js_num(transition.previous.density),
                    vec_str(&transition.previous.color),
                    js_num(transition.target.density),
                    vec_str(&transition.target.color),
                    js_num(transition.start),
                    js_num(transition.duration)
                ),
            ));
        }

        let want: Vec<(String, String)> = fog_goldens::FOG_CASES
            .iter()
            .flat_map(|case| {
                case.obs
                    .iter()
                    .map(|o| (o.key.to_string(), o.value.to_string()))
            })
            .collect();
        assert_eq!(got, want);
    }
}
