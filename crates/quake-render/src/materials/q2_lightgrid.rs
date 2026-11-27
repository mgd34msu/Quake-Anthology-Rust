// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 light-grid sampling (`materials/q2-lightgrid.ts`): BSP lookup of the
//! Q2 light grid, GL_AdjustColor, and trilinear interpolation.
//! Copyright (C) 2003-2006 Andrey Nazarov. GPL-2.0-or-later.
//!
//! All stored values are f32 exactly as the TS `vec3()`/`add3()`/`scale3()`
//! pipeline rounds every vector operation; intermediate scalars that feed
//! a single `fround` (grid-space point, interpolation fractions) are
//! computed in f64 to match the TS double evaluation.

use crate::materials::lighting::Q2LightStyle;
use quake_contracts::math::Vec3;

/// `Q2LightgridChild` in `contracts/scene.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Q2LightgridChild {
    Occluded,
    Leaf { index: i64 },
    Node { index: i64 },
}

/// `Q2LightgridNode` in `contracts/scene.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2LightgridNode {
    pub point: Vec3,
    pub children: [Q2LightgridChild; 8],
}

/// `Q2LightgridSample` in `contracts/scene.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Q2LightgridSample {
    pub style: i64,
    pub rgb: Vec3,
}

/// `Q2LightgridLeaf` in `contracts/scene.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Q2LightgridLeaf {
    pub min: Vec3,
    pub size: Vec3,
    pub first_sample: i64,
    pub point_count: i64,
}

/// `Q2Lightgrid` in `contracts/scene.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2Lightgrid {
    pub spacing: Vec3,
    pub scale: Vec3,
    pub min: Vec3,
    pub size: Vec3,
    pub style_count: i64,
    pub root: Q2LightgridChild,
    pub nodes: Vec<Q2LightgridNode>,
    pub leaves: Vec<Q2LightgridLeaf>,
    pub samples: Vec<Q2LightgridSample>,
}

/// ECMA `ToUint32`.
fn to_uint32(value: f64) -> u32 {
    if !value.is_finite() || value == 0.0 {
        return 0;
    }
    let truncated = value.trunc();
    let remainder = truncated % 4_294_967_296.0;
    let wrapped = if remainder < 0.0 {
        remainder + 4_294_967_296.0
    } else {
        remainder
    };
    wrapped as u32
}

/// `Math.imul` (32-bit signed multiplication, all wrapping).
fn imul(a: f64, b: f64) -> u32 {
    to_uint32(a).wrapping_mul(to_uint32(b))
}

fn fround(value: f64) -> f32 {
    value as f32
}

/// `Math.fround` returning the rounded value as a double (for scalar
/// chains that mirror TS `f()` calls exactly).
fn fr(value: f64) -> f64 {
    value as f32 as f64
}

/// `vec3` in `core/math.ts`.
fn vec3(x: f64, y: f64, z: f64) -> Vec3 {
    Vec3 {
        x: fround(x),
        y: fround(y),
        z: fround(z),
    }
}

/// `add3` in `core/math.ts`.
fn add3(a: Vec3, b: Vec3) -> Vec3 {
    vec3(
        f64::from(a.x) + f64::from(b.x),
        f64::from(a.y) + f64::from(b.y),
        f64::from(a.z) + f64::from(b.z),
    )
}

/// `scale3` in `core/math.ts`.
fn scale3(value: Vec3, scale: f64) -> Vec3 {
    vec3(
        f64::from(value.x) * scale,
        f64::from(value.y) * scale,
        f64::from(value.z) * scale,
    )
}

/// `lookupQ2Lightgrid` in `materials/q2-lightgrid.ts`. The map decoder
/// validates the octree; the source uint32 leaf offset is preserved.
pub fn lookup_q2_lightgrid(grid: &Q2Lightgrid, point: Vec3) -> Option<&[Q2LightgridSample]> {
    let mut child = grid.root;
    loop {
        match child {
            Q2LightgridChild::Occluded => return None,
            Q2LightgridChild::Leaf { index } => {
                let leaf = grid.leaves.get(index as usize)?;
                let x = to_uint32(f64::from(point.x) - f64::from(leaf.min.x));
                let y = to_uint32(f64::from(point.y) - f64::from(leaf.min.y));
                let z = to_uint32(f64::from(point.z) - f64::from(leaf.min.z));
                // `imul(size.x, imul(size.y, z) + y >>> 0) + x`, all as
                // uint32 (`Math.imul` coerces its inputs through `ToUint32`).
                let index = imul(
                    f64::from(leaf.size.x),
                    imul(f64::from(leaf.size.y), f64::from(z)).wrapping_add(y) as f64,
                )
                .wrapping_add(x);
                if (index as f64) >= leaf.point_count as f64 {
                    return None;
                }
                let start = (leaf.first_sample + index as i64 * grid.style_count) as usize;
                let end = start + grid.style_count as usize;
                return Some(
                    &grid.samples[start.min(grid.samples.len())..end.min(grid.samples.len())],
                );
            }
            Q2LightgridChild::Node { index } => {
                let node = grid.nodes.get(index as usize)?;
                let slot = usize::from(f64::from(point.x) >= f64::from(node.point.x)) * 4
                    + usize::from(f64::from(point.y) >= f64::from(node.point.y)) * 2
                    + usize::from(f64::from(point.z) >= f64::from(node.point.z));
                child = *node.children.get(slot)?;
            }
        }
    }
}

/// `Q2LightingAdjustment` in `materials/q2-lightgrid.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Q2LightingAdjustment {
    pub add: f64,
    pub modulate: f64,
    pub saturation: f64,
}

impl Default for Q2LightingAdjustment {
    /// The `q2LightGridPoint` default `{ add: 0, modulate: 1, saturation: 1 }`.
    fn default() -> Self {
        Self {
            add: 0.0,
            modulate: 1.0,
            saturation: 1.0,
        }
    }
}

/// `adjustQ2Lighting` in `materials/q2-lightgrid.ts`.
pub fn adjust_q2_lighting(color: Vec3, adjustment: Q2LightingAdjustment) -> Vec3 {
    // `Math.max(0, f(f(channel + add) * modulate))` per channel.
    let r = fr(fr(f64::from(color.x) + adjustment.add) * adjustment.modulate).max(0.0) as f32;
    let g = fr(fr(f64::from(color.y) + adjustment.add) * adjustment.modulate).max(0.0) as f32;
    let b = fr(fr(f64::from(color.z) + adjustment.add) * adjustment.modulate).max(0.0) as f32;
    if adjustment.saturation == 1.0 {
        return scale3(Vec3 { x: r, y: g, z: b }, f64::from(fround(1.0 / 255.0)));
    }
    let luminance = fr(
        fr(fr(f64::from(r) * fr(0.2126)) + fr(f64::from(g) * fr(0.7152)))
            + fr(f64::from(b) * fr(0.0722)),
    );
    scale3(
        vec3(
            luminance + fr((f64::from(r) - luminance) * fr(adjustment.saturation)),
            luminance + fr((f64::from(g) - luminance) * fr(adjustment.saturation)),
            luminance + fr((f64::from(b) - luminance) * fr(adjustment.saturation)),
        ),
        f64::from(fround(1.0 / 255.0)),
    )
}

/// `q2LightGridPoint` in `materials/q2-lightgrid.ts`. Missing corners
/// take the mean of valid corners before trilinear interpolation.
pub fn q2_light_grid_point(
    grid: &Q2Lightgrid,
    position: Vec3,
    styles: &[Q2LightStyle],
    adjustment: Q2LightingAdjustment,
) -> Option<Vec3> {
    if grid.leaves.is_empty() {
        return None;
    }
    let point = vec3(
        (f64::from(position.x) - f64::from(grid.min.x)) * f64::from(grid.scale.x),
        (f64::from(position.y) - f64::from(grid.min.y)) * f64::from(grid.scale.y),
        (f64::from(position.z) - f64::from(grid.min.z)) * f64::from(grid.scale.z),
    );
    let base = [
        to_uint32(f64::from(point.x).trunc()),
        to_uint32(f64::from(point.y).trunc()),
        to_uint32(f64::from(point.z).trunc()),
    ];
    let mut corners: [Option<Vec3>; 8] = [None; 8];
    let mut average = Vec3 {
        x: 0.0,
        y: 0.0,
        z: 0.0,
    };
    let mut count = 0i64;
    for (i, corner_slot) in corners.iter_mut().enumerate() {
        let corner_point = Vec3 {
            x: base[0].wrapping_add((i & 1) as u32) as f32,
            y: base[1].wrapping_add(((i >> 1) & 1) as u32) as f32,
            z: base[2].wrapping_add(((i >> 2) & 1) as u32) as f32,
        };
        let mut color = Vec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        };
        let mut valid = false;
        if let Some(samples) = lookup_q2_lightgrid(grid, corner_point) {
            for sample in samples {
                if sample.style == 255 {
                    break;
                }
                let Some(style) = styles.get(sample.style as usize) else {
                    break;
                };
                // q2repro white is monochrome intensity; vanilla Q2 white
                // is the RGB sum.
                color = add3(color, scale3(sample.rgb, style.rgb.x));
                valid = true;
            }
        }
        if valid {
            count += 1;
            average = add3(average, color);
            *corner_slot = Some(color);
        }
    }
    if count == 0 {
        return None;
    }
    average = scale3(average, f64::from(fround(1.0 / count as f64)));
    let filled: [Vec3; 8] = corners.map(|corner| corner.unwrap_or(average));
    let interpolate = |a: Vec3, b: Vec3, fraction: f64| {
        add3(
            scale3(a, f64::from(fround(1.0 - fraction))),
            scale3(b, fraction),
        )
    };
    let fx = fround(f64::from(point.x) - base[0] as f64);
    let fy = fround(f64::from(point.y) - base[1] as f64);
    let fz = fround(f64::from(point.z) - base[2] as f64);
    let bottom = interpolate(
        interpolate(filled[0], filled[1], f64::from(fx)),
        interpolate(filled[2], filled[3], f64::from(fx)),
        f64::from(fy),
    );
    let top = interpolate(
        interpolate(filled[4], filled[5], f64::from(fx)),
        interpolate(filled[6], filled[7], f64::from(fx)),
        f64::from(fy),
    );
    Some(adjust_q2_lighting(
        interpolate(bottom, top, f64::from(fz)),
        adjustment,
    ))
}
