// SPDX-License-Identifier: GPL-2.0-or-later
//! CPU line rasterization: OpenGL 2.1 sections 3.4.1/3.4.2 aliased lines.
//! Port of `src/render/cpu/lines.ts`.
//!
//! `CpuVertex` stages the `render/cpu/lighting.ts` vertex (which
//! extends `MultitextureVertex` with world position/normal). All math
//! is f64 (JS doubles); the staged `Vec2`/`Vec3`/`Vec4` are f32 and are
//! widened on read, exactly as TS values flow through.

use quake_contracts::math::{Vec2, Vec3, Vec4};

/// `CpuVertex` in `render/cpu/lighting.ts` (staged locally until
/// `lighting.ts` lands).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CpuVertex {
    pub position: Vec4,
    pub tex_coord: Vec2,
    pub color: Vec4,
    pub tex_coord2: Vec2,
    pub world_position: Vec3,
    pub world_normal: Vec3,
}

/// `LineTextureDerivative` in `render/cpu/lines.ts`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LineTextureDerivative {
    pub ds_per_pixel: f64,
    pub dt_per_pixel: f64,
}

/// `LineScissor` in `render/cpu/lines.ts`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LineScissor {
    pub min_x: i32,
    pub min_y: i32,
    pub max_x: i32,
    pub max_y: i32,
}

/// `LineFragment` in `render/cpu/lines.ts`.
#[derive(Debug, Clone, PartialEq)]
pub struct LineFragment {
    pub x: i32,
    pub y: i32,
    pub depth: f64,
    pub eye_depth: f64,
    pub world_position: Vec3,
    pub world_normal: Vec3,
    pub color: Vec4,
    pub tex_coord: Vec2,
    pub tex_coord2: Vec2,
    pub tex_coord_derivative: LineTextureDerivative,
    pub tex_coord2_derivative: LineTextureDerivative,
}

fn p4(v: Vec4) -> (f64, f64, f64, f64) {
    (v.x as f64, v.y as f64, v.z as f64, v.w as f64)
}

fn interpolate(a: &CpuVertex, b: &CpuVertex, t: f64) -> CpuVertex {
    let mix = |x: f64, y: f64| x * (1.0 - t) + y * t;
    let coordinate = |x: f64, y: f64| x + (y - x) * t;
    let (apos, bpos) = (a.position, b.position);
    let (awp, bwp) = (a.world_position, b.world_position);
    let (awn, bwn) = (a.world_normal, b.world_normal);
    let (acol, bcol) = (a.color, b.color);
    CpuVertex {
        position: Vec4 {
            x: mix(apos.x as f64, bpos.x as f64) as f32,
            y: mix(apos.y as f64, bpos.y as f64) as f32,
            z: mix(apos.z as f64, bpos.z as f64) as f32,
            w: mix(apos.w as f64, bpos.w as f64) as f32,
        },
        world_position: Vec3 {
            x: mix(awp.x as f64, bwp.x as f64) as f32,
            y: mix(awp.y as f64, bwp.y as f64) as f32,
            z: mix(awp.z as f64, bwp.z as f64) as f32,
        },
        world_normal: Vec3 {
            x: mix(awn.x as f64, bwn.x as f64) as f32,
            y: mix(awn.y as f64, bwn.y as f64) as f32,
            z: mix(awn.z as f64, bwn.z as f64) as f32,
        },
        color: Vec4 {
            x: mix(acol.x as f64, bcol.x as f64) as f32,
            y: mix(acol.y as f64, bcol.y as f64) as f32,
            z: mix(acol.z as f64, bcol.z as f64) as f32,
            w: mix(acol.w as f64, bcol.w as f64) as f32,
        },
        tex_coord: Vec2 {
            x: coordinate(a.tex_coord.x as f64, b.tex_coord.x as f64) as f32,
            y: coordinate(a.tex_coord.y as f64, b.tex_coord.y as f64) as f32,
        },
        tex_coord2: Vec2 {
            x: coordinate(a.tex_coord2.x as f64, b.tex_coord2.x as f64) as f32,
            y: coordinate(a.tex_coord2.y as f64, b.tex_coord2.y as f64) as f32,
        },
    }
}

fn clip(a: CpuVertex, b: CpuVertex) -> Option<(CpuVertex, CpuVertex)> {
    let magnitude = (p4(a.position).0.abs())
        .max(p4(a.position).1.abs())
        .max(p4(a.position).2.abs())
        .max(p4(a.position).3.abs())
        .max(p4(b.position).0.abs())
        .max(p4(b.position).1.abs())
        .max(p4(b.position).2.abs())
        .max(p4(b.position).3.abs());
    let (mut a, mut b) = (a, b);
    if magnitude > f64::MAX / 4.0 {
        let rescale = |vertex: CpuVertex| -> CpuVertex {
            let (x, y, z, w) = p4(vertex.position);
            CpuVertex {
                position: Vec4 {
                    x: (x / magnitude) as f32,
                    y: (y / magnitude) as f32,
                    z: (z / magnitude) as f32,
                    w: (w / magnitude) as f32,
                },
                ..vertex
            }
        };
        a = rescale(a);
        b = rescale(b);
    }
    let mut begin = 0.0f64;
    let mut end = 1.0f64;
    let distance = |p: Vec4| -> [f64; 6] {
        let (x, y, z, w) = p4(p);
        [w + x, w - x, w + y, w - y, w + z, w - z]
    };
    let da = distance(a.position);
    let db = distance(b.position);
    for plane in 0..6 {
        let (x, y) = (da[plane], db[plane]);
        if x < 0.0 && y < 0.0 {
            return None;
        }
        if (x < 0.0) != (y < 0.0) {
            let scale = x.abs().max(y.abs());
            let crossing = x / scale / (x / scale - y / scale);
            if x < 0.0 {
                begin = begin.max(crossing);
            } else {
                end = end.min(crossing);
            }
        }
    }
    if begin >= end {
        return None;
    }
    let start = interpolate(&a, &b, begin);
    let finish = interpolate(&a, &b, end);
    if start.position.w <= 0.0 || finish.position.w <= 0.0 {
        None
    } else {
        Some((start, finish))
    }
}

fn exits_diamond(ax: f64, ay: f64, bx: f64, by: f64, x: f64, y: f64) -> bool {
    let mut enter = 0.0f64;
    let mut exit = 1.0f64;
    for sx in [-1.0f64, 1.0] {
        for sy in [-1.0f64, 1.0] {
            let a = 0.5 - sx * (ax - x) - sy * (ay - y);
            let b = 0.5 - sx * (bx - x) - sy * (by - y);
            if a <= 0.0 && b <= 0.0 {
                return false;
            }
            if (a <= 0.0) != (b <= 0.0) {
                let t = a / (a - b);
                if a <= 0.0 {
                    enter = enter.max(t);
                } else {
                    exit = exit.min(t);
                }
            }
        }
    }
    enter < exit && exit < 1.0
}

/// `rasterizeAliasedLine` in `render/cpu/lines.ts`.
/// `width`/`height` are the framebuffer dimensions; `scissor` is the
/// framebuffer-space scissor box in window coordinates.
pub fn rasterize_aliased_line<E: FnMut(LineFragment)>(
    first: &CpuVertex,
    second: &CpuVertex,
    width: i32,
    height: i32,
    line_width: f64,
    scissor: &LineScissor,
    emit: &mut E,
) {
    if scissor.min_x > scissor.max_x || scissor.min_y > scissor.max_y {
        return;
    }
    let Some((a, b)) = clip(*first, *second) else {
        return;
    };
    let ax = ((a.position.x as f64 / a.position.w as f64 + 1.0) * width as f64) / 2.0;
    let ay = ((a.position.y as f64 / a.position.w as f64 + 1.0) * height as f64) / 2.0;
    let bx = ((b.position.x as f64 / b.position.w as f64 + 1.0) * width as f64) / 2.0;
    let by = ((b.position.y as f64 / b.position.w as f64 + 1.0) * height as f64) / 2.0;
    let (dx, dy) = (bx - ax, by - ay);
    let length_squared = dx * dx + dy * dy;
    if length_squared == 0.0 {
        return;
    }
    let length = length_squared.sqrt();
    let inverse_wa = 1.0 / a.position.w as f64;
    let inverse_wb = 1.0 / b.position.w as f64;
    let delta = (
        b.tex_coord.x as f64 - a.tex_coord.x as f64,
        b.tex_coord.y as f64 - a.tex_coord.y as f64,
    );
    let delta2 = (
        b.tex_coord2.x as f64 - a.tex_coord2.x as f64,
        b.tex_coord2.y as f64 - a.tex_coord2.y as f64,
    );
    let x_major = dx.abs() >= dy.abs();
    let thickness = (1.0f64).max((line_width + 0.5).floor() as f64) as i32;
    let shift = (thickness - 1) as f64 / 2.0;
    // The spec's endpoint perturbation chooses boundary ownership consistently.
    let pa_x = ax - if x_major { 0.0 } else { shift } - 1.0e-5;
    let pa_y = ay - if x_major { shift } else { 0.0 } - 1.0e-10;
    let pb_x = bx - if x_major { 0.0 } else { shift } - 1.0e-5;
    let pb_y = by - if x_major { shift } else { 0.0 } - 1.0e-10;
    let (major_a, major_b) = if x_major { (pa_x, pb_x) } else { (pa_y, pb_y) };
    let (minor_a, minor_b) = if x_major { (pa_y, pb_y) } else { (pa_x, pb_x) };
    let bottom = height - 1 - scissor.max_y;
    let top = height - 1 - scissor.min_y;
    let (major_min, major_max) = if x_major {
        (scissor.min_x, scissor.max_x)
    } else {
        (bottom, top)
    };
    let (minor_min, minor_max) = if x_major {
        (bottom, top)
    } else {
        (scissor.min_x, scissor.max_x)
    };
    let mut major = major_min.max(major_a.min(major_b).floor() as i32);
    let major_end = major_max.min(major_a.max(major_b).floor() as i32);
    while major <= major_end {
        let fraction = (major as f64 + 0.5 - major_a) / (major_b - major_a);
        let minor_center = (minor_a + (minor_b - minor_a) * fraction).floor() as i32;
        let mut minor = minor_center - 1;
        while minor <= minor_center + 1 {
            let (x, y) = if x_major {
                (major, minor)
            } else {
                (minor, major)
            };
            if !exits_diamond(pa_x, pa_y, pb_x, pb_y, x as f64 + 0.5, y as f64 + 0.5) {
                minor += 1;
                continue;
            }
            // Wide-line fragments replicate one base fragment, including
            // its attributes.
            let (base_x, base_y) = if x_major {
                (x as f64, y as f64 + shift)
            } else {
                (x as f64 + shift, y as f64)
            };
            let t = ((base_x + 0.5 - ax) * dx + (base_y + 0.5 - ay) * dy) / length_squared;
            let t = t.max(0.0).min(1.0);
            let inverse_w = (1.0 - t) / a.position.w as f64 + t / b.position.w as f64;
            let value = |left: f64, right: f64| -> f64 {
                ((left * (1.0 - t)) / a.position.w as f64 + (right * t) / b.position.w as f64)
                    / inverse_w
            };
            let residual = (
                (delta.0 * t) / b.position.w as f64 / inverse_w,
                (delta.1 * t) / b.position.w as f64 / inverse_w,
            );
            let residual2 = (
                (delta2.0 * t) / b.position.w as f64 / inverse_w,
                (delta2.1 * t) / b.position.w as f64 / inverse_w,
            );
            let tex_coord = Vec2 {
                x: (a.tex_coord.x as f64 + residual.0) as f32,
                y: (a.tex_coord.y as f64 + residual.1) as f32,
            };
            let tex_coord2 = Vec2 {
                x: (a.tex_coord2.x as f64 + residual2.0) as f32,
                y: (a.tex_coord2.y as f64 + residual2.1) as f32,
            };
            // OpenGL 2.1 equation 3.22: differentiate the perspective
            // quotient along this clipped segment, then normalize by its
            // window-space length. Keep the first endpoint's common
            // offset out of the quotient derivative.
            let derivative = |difference: f64, quotient: f64| -> f64 {
                (difference * inverse_wb - quotient * (inverse_wb - inverse_wa))
                    / inverse_w
                    / length
            };
            let tex_coord_derivative = LineTextureDerivative {
                ds_per_pixel: derivative(delta.0, residual.0),
                dt_per_pixel: derivative(delta.1, residual.1),
            };
            let tex_coord2_derivative = LineTextureDerivative {
                ds_per_pixel: derivative(delta2.0, residual2.0),
                dt_per_pixel: derivative(delta2.1, residual2.1),
            };
            let world_pos = |k: usize| -> f64 {
                let av = [a.world_position.x, a.world_position.y, a.world_position.z][k] as f64;
                let bv = [b.world_position.x, b.world_position.y, b.world_position.z][k] as f64;
                value(av, bv)
            };
            let world_nrm = |k: usize| -> f64 {
                let av = [a.world_normal.x, a.world_normal.y, a.world_normal.z][k] as f64;
                let bv = [b.world_normal.x, b.world_normal.y, b.world_normal.z][k] as f64;
                value(av, bv)
            };
            let mut actual_minor = minor_min.max(minor);
            let actual_end = minor_max.min(minor + thickness - 1);
            while actual_minor <= actual_end {
                let (actual_x, actual_y) = if x_major {
                    (major, actual_minor)
                } else {
                    (actual_minor, major)
                };
                emit(LineFragment {
                    x: actual_x,
                    y: height - 1 - actual_y,
                    eye_depth: (1.0 / inverse_w).abs(),
                    world_position: Vec3 {
                        x: world_pos(0) as f32,
                        y: world_pos(1) as f32,
                        z: world_pos(2) as f32,
                    },
                    world_normal: Vec3 {
                        x: world_nrm(0) as f32,
                        y: world_nrm(1) as f32,
                        z: world_nrm(2) as f32,
                    },
                    depth: ((((1.0 - t) * a.position.z as f64) / a.position.w as f64
                        + (t * b.position.z as f64) / b.position.w as f64)
                        * 0.5)
                        + 0.5,
                    color: Vec4 {
                        x: value(a.color.x as f64, b.color.x as f64) as f32,
                        y: value(a.color.y as f64, b.color.y as f64) as f32,
                        z: value(a.color.z as f64, b.color.z as f64) as f32,
                        w: value(a.color.w as f64, b.color.w as f64) as f32,
                    },
                    tex_coord,
                    tex_coord2,
                    tex_coord_derivative,
                    tex_coord2_derivative,
                });
                actual_minor += 1;
            }
            minor += 1;
        }
        major += 1;
    }
}

#[cfg(test)]
mod tests;
