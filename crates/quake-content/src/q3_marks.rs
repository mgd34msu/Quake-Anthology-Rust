// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 marks kernels. Pure core of
//! `src/content/q3/presentation/marks.ts` (cg_marks.c): mark pool limits,
//! texture mapping scale, and fade windows.

use crate::q3_ref_entity::SceneShader;

pub const MAX_MARK_POLYS: usize = 256;
pub const MAX_MARK_POLY_VERTICES: usize = 10;
pub const MAX_MARK_FRAGMENTS: usize = 128;
pub const MAX_MARK_POINTS: usize = 384;
pub const MARK_TOTAL_TIME: i32 = 10000;
pub const MARK_FADE_TIME: i32 = 1000;
pub const ENERGY_FADE_BASE: i32 = 450;
pub const ENERGY_FADE_TIME: i32 = 3000;
pub const ENERGY_FADE_THRESHOLD: i32 = 255;
pub const PROJECTION_DEPTH: f64 = 20.0;

pub fn f(x: f64) -> f64 {
    (x as f32) as f64 as f32 as f64
}

/// Texture scale: 0.5 / radius.
pub fn mark_scale(radius: f64) -> f64 {
    f(0.5 / radius)
}

/// Texture coordinate: 0.5 + dot * scale.
pub fn tex_coord(dot: f64, scale: f64) -> f64 {
    f(0.5 + f(dot * scale))
}

/// Byte modulation: trunc(value * 255) & 255.
pub fn modulate_byte(value: f64) -> i32 {
    (f(value * 255.0) as i32) & 255
}

/// Energy fade value over age: trunc(450 - 450 * (age / 3000)).
pub fn energy_fade(age: i32) -> i32 {
    let age_f = f(age.wrapping_sub(0) as f64);
    f(f(450.0) - f(450.0 * f(age_f / 3000.0))) as i32
}

/// Energy fade applies while below the 255 threshold.
pub fn energy_fade_applies(fade: i32) -> bool {
    fade < ENERGY_FADE_THRESHOLD
}

/// Trailing fade value over remaining time: trunc(255 * remaining / 1000).
pub fn trail_fade(remaining: i32) -> i32 {
    (255 * remaining) / MARK_FADE_TIME
}

/// Mark expiry time for a stored mark.
pub fn mark_expiry(stored_time: i32) -> i32 {
    stored_time.wrapping_add(MARK_TOTAL_TIME)
}

/// Whether a stored mark has expired.
pub fn mark_expired(stored_time: i32, now: i32) -> bool {
    now > mark_expiry(stored_time)
}

// --- Live layer: ImpactMarkSystem ---
// Port of `ImpactMarkSystem` in `src/content/q3/presentation/marks.ts`:
// stored-mark pool with energy fade, trailing fade, and expiry sweeps.
// The BSP projector is the host seam.

/// One emitted polygon vertex (tex coords precomputed).
#[derive(Clone, Debug, PartialEq)]
pub struct MarkVertex {
    pub position: [f64; 3],
    pub tex: [f64; 2],
    pub color: [i32; 4],
}

/// One emitted polygon.
#[derive(Clone, Debug, PartialEq)]
pub struct MarkPoly {
    pub shader: Option<String>,
    pub vertices: Vec<MarkVertex>,
}

/// BSP mark projector seam (`BspMarkProjector` in TS).
pub trait MarkProjector {
    /// Returns fragment vertex rings for the projected quad.
    fn mark_fragments(&self, corners: &[[f64; 3]; 4]) -> Vec<Vec<[f64; 3]>>;
}

/// `ImpactMarkOptions` seam.
pub trait MarkOptions {
    fn clock(&self) -> i32;
    fn enabled(&self) -> bool;
    fn energy_shader(&self) -> Option<String>;
}

/// `ImpactMarkOptions` in `marks.ts`: host callbacks for the mark system.
/// `clock` is signed 32-bit milliseconds; `energy_shader` is the
/// `SceneShader | null` energy-shader gate.
pub trait ImpactMarkOptions {
    fn clock(&self) -> i32;
    fn enabled(&self) -> bool;
    fn energy_shader(&self) -> Option<SceneShader>;
}

/// `ImpactMarkRequest` in `marks.ts`: one impact-mark request
/// (`shader` is the `SceneShader | null` mark shader, held as a name).
#[derive(Clone, Debug)]
pub struct ImpactMarkRequest {
    pub shader: Option<String>,
    pub origin: [f64; 3],
    pub direction: [f64; 3],
    pub orientation: f64,
    pub color: [f64; 4],
    pub alpha_fade: bool,
    pub radius: f64,
    pub temporary: bool,
}

/// One stored mark.
#[derive(Clone, Debug)]
pub struct StoredMark {
    pub time: i32,
    pub shader: Option<String>,
    pub alpha_fade: bool,
    pub color: [f64; 4],
    pub vertices: Vec<MarkVertex>,
}

/// `ImpactMarkSystem` live state.
#[derive(Debug, Default)]
pub struct ImpactMarkSystem {
    stored: Vec<StoredMark>,
}

impl ImpactMarkSystem {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn reset(&mut self) {
        self.stored.clear();
    }

    pub fn active_mark_count(&self) -> usize {
        self.stored.len()
    }

    fn now<O: MarkOptions>(&self, options: &O) -> Result<i32, String> {
        let time = options.clock();
        if !(-2147483648..=2147483647).contains(&time) {
            return Err("mark clock must be signed 32-bit milliseconds".to_string());
        }
        Ok(time)
    }

    fn finite(value: f64) -> Result<f64, String> {
        let r = f(value);
        if !r.is_finite() {
            return Err("mark coordinate must be finite float32".to_string());
        }
        Ok(r)
    }

    fn unit_color(value: f64) -> Result<f64, String> {
        let r = Self::finite(value)?;
        if r < 0.0 || r > 1.0 {
            return Err("mark colors must be in [0, 1]".to_string());
        }
        Ok(r)
    }

    /// `impactMark` — projects the quad and stores (or emits when
    /// temporary) the fragments.
    pub fn impact_mark<P: MarkProjector, O: MarkOptions>(
        &mut self,
        projector: &P,
        options: &O,
        shader: Option<String>,
        origin: [f64; 3],
        direction: [f64; 3],
        orientation: f64,
        color: [f64; 4],
        alpha_fade: bool,
        radius: f64,
        temporary: bool,
    ) -> Result<Vec<MarkPoly>, String> {
        if !options.enabled() {
            return Ok(Vec::new());
        }
        let radius = Self::finite(radius)?;
        if radius <= 0.0 {
            return Err("CG_ImpactMark called with <= 0 radius".to_string());
        }
        let origin = [
            Self::finite(origin[0])?,
            Self::finite(origin[1])?,
            Self::finite(origin[2])?,
        ];
        let direction = [
            Self::finite(direction[0])?,
            Self::finite(direction[1])?,
            Self::finite(direction[2])?,
        ];
        // Zero normal projects nowhere (Q3_VM behavior).
        let dot =
            direction[0] * direction[0] + direction[1] * direction[1] + direction[2] * direction[2];
        if dot == 0.0 {
            return Ok(Vec::new());
        }
        let len = dot.sqrt();
        let normal = [direction[0] / len, direction[1] / len, direction[2] / len];
        let orientation = Self::finite(orientation)?;
        // Perp axis + rotate (matches qvmRotatePointAroundVector inputs).
        let axis2 = rotate_around(normal, perpendicular(normal), orientation);
        let axis1 = cross(normal, axis2);
        let scale = f(0.5 / radius);
        let corner = |first: f64, second: f64| -> [f64; 3] {
            [
                f(f(origin[0] + f(first * f(radius * axis1[0])))
                    + f(second * f(radius * axis2[0]))),
                f(f(origin[1] + f(first * f(radius * axis1[1])))
                    + f(second * f(radius * axis2[1]))),
                f(f(origin[2] + f(first * f(radius * axis1[2])))
                    + f(second * f(radius * axis2[2]))),
            ]
        };
        let corners = [
            corner(-1.0, -1.0),
            corner(1.0, -1.0),
            corner(1.0, 1.0),
            corner(-1.0, 1.0),
        ];
        let fragments = projector.mark_fragments(&corners);
        let color = [
            Self::unit_color(color[0])?,
            Self::unit_color(color[1])?,
            Self::unit_color(color[2])?,
            Self::unit_color(color[3])?,
        ];
        let modulate = [
            modulate_byte(color[0]),
            modulate_byte(color[1]),
            modulate_byte(color[2]),
            modulate_byte(color[3]),
        ];
        let mut temporary_out: Vec<MarkPoly> = Vec::new();
        let now = self.now(options)?;
        for fragment in fragments {
            let capped: Vec<[f64; 3]> = fragment.into_iter().take(MAX_MARK_POLY_VERTICES).collect();
            if capped.len() > MAX_MARK_POINTS {
                continue;
            }
            let vertices: Vec<MarkVertex> = capped
                .iter()
                .map(|point| {
                    let delta = [
                        point[0] - origin[0],
                        point[1] - origin[1],
                        point[2] - origin[2],
                    ];
                    MarkVertex {
                        position: *point,
                        tex: [
                            tex_coord(
                                delta[0] * axis1[0] + delta[1] * axis1[1] + delta[2] * axis1[2],
                                scale,
                            ),
                            tex_coord(
                                delta[0] * axis2[0] + delta[1] * axis2[1] + delta[2] * axis2[2],
                                scale,
                            ),
                        ],
                        color: modulate,
                    }
                })
                .collect();
            if temporary {
                temporary_out.push(MarkPoly {
                    shader: shader.clone(),
                    vertices,
                });
                continue;
            }
            if self.stored.len() == MAX_MARK_POLYS {
                let oldest_time = self.stored.last().map(|m| m.time).unwrap_or(0);
                // Stop at the list boundary (source frees the same-time group).
                while self.stored.last().map(|m| m.time) == Some(oldest_time) {
                    self.stored.pop();
                }
                if self.stored.len() >= MAX_MARK_POLYS {
                    continue;
                }
            }
            self.stored.insert(
                0,
                StoredMark {
                    time: now,
                    shader: shader.clone(),
                    alpha_fade,
                    color,
                    vertices,
                },
            );
        }
        Ok(temporary_out)
    }

    /// `impactMark` with the request struct (`impact_mark`'s fields
    /// bundled, matching the TS call shape).
    pub fn impact_mark_request<P: MarkProjector, O: MarkOptions>(
        &mut self,
        projector: &P,
        options: &O,
        request: &ImpactMarkRequest,
    ) -> Result<Vec<MarkPoly>, String> {
        self.impact_mark(
            projector,
            options,
            request.shader.clone(),
            request.origin,
            request.direction,
            request.orientation,
            request.color,
            request.alpha_fade,
            request.radius,
            request.temporary,
        )
    }

    /// `addMarks` — swept, faded live polygons.
    pub fn add_marks<O: MarkOptions>(&mut self, options: &O) -> Result<Vec<MarkPoly>, String> {
        if !options.enabled() {
            return Ok(Vec::new());
        }
        let now = self.now(options)?;
        let energy_shader = options.energy_shader();
        let mut output: Vec<MarkPoly> = Vec::new();
        let mut index = 0usize;
        while index < self.stored.len() {
            let (expires, shader_is_energy) = {
                let mark = &self.stored[index];
                (
                    mark.time.wrapping_add(MARK_TOTAL_TIME),
                    mark.shader.is_some() && mark.shader == energy_shader,
                )
            };
            if now > expires {
                self.stored.remove(index);
                continue;
            }
            if shader_is_energy {
                let (stored_time, first_color_x) = {
                    let mark = &self.stored[index];
                    (
                        mark.time,
                        mark.vertices.first().map(|v| v.color[0]).unwrap_or(0),
                    )
                };
                let fade = energy_fade(now.wrapping_sub(stored_time));
                if energy_fade_applies(fade) && first_color_x != 0 {
                    fade_mark_rgb(&mut self.stored[index], fade.max(0));
                }
            }
            let remaining = expires.wrapping_sub(now);
            if remaining < MARK_FADE_TIME {
                let fade = trail_fade(remaining);
                if self.stored[index].alpha_fade {
                    for vertex in &mut self.stored[index].vertices {
                        vertex.color[3] = fade & 255;
                    }
                } else {
                    fade_mark_rgb(&mut self.stored[index], fade);
                }
            }
            let mark = &self.stored[index];
            output.push(MarkPoly {
                shader: mark.shader.clone(),
                vertices: mark.vertices.clone(),
            });
            index += 1;
        }
        Ok(output)
    }
}

fn fade_mark_rgb(mark: &mut StoredMark, fade: i32) {
    let scale = fade as f64;
    let color = [
        (mark.color[0] * scale) as i32 & 255,
        (mark.color[1] * scale) as i32 & 255,
        (mark.color[2] * scale) as i32 & 255,
    ];
    for vertex in &mut mark.vertices {
        vertex.color[0] = color[0];
        vertex.color[1] = color[1];
        vertex.color[2] = color[2];
    }
}

fn perpendicular(v: [f64; 3]) -> [f64; 3] {
    let raw = if v[0].abs() <= v[1].abs() && v[0].abs() <= v[2].abs() {
        [f(0.0), f(-v[2]), f(v[1])]
    } else if v[1].abs() <= v[2].abs() {
        [f(-v[2]), f(0.0), f(v[0])]
    } else {
        [f(-v[1]), f(v[0]), f(0.0)]
    };
    let len = (raw[0] * raw[0] + raw[1] * raw[1] + raw[2] * raw[2]).sqrt();
    if len > 0.0 {
        [f(raw[0] / len), f(raw[1] / len), f(raw[2] / len)]
    } else {
        raw
    }
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        f(a[1] * b[2] - a[2] * b[1]),
        f(a[2] * b[0] - a[0] * b[2]),
        f(a[0] * b[1] - a[1] * b[0]),
    ]
}

fn rotate_around(axis: [f64; 3], point: [f64; 3], degrees: f64) -> [f64; 3] {
    let radians = f(degrees * f(std::f64::consts::PI) / 180.0);
    let cos = f(f(radians).cos());
    let sin = f(f(radians).sin());
    let dot = axis[0] * point[0] + axis[1] * point[1] + axis[2] * point[2];
    let cross_v = cross(axis, point);
    [
        f(f(point[0] * cos) + f(cross_v[0] * sin) + f(axis[0] * dot * f(1.0 - cos))),
        f(f(point[1] * cos) + f(cross_v[1] * sin) + f(axis[1] * dot * f(1.0 - cos))),
        f(f(point[2] * cos) + f(cross_v[2] * sin) + f(axis[2] * dot * f(1.0 - cos))),
    ]
}
