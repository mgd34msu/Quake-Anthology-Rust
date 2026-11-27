// SPDX-License-Identifier: GPL-2.0-or-later
//! Patch collision (`world/collision/q3/patch.ts`), translated from
//! id Software's `cm_patch.c` + `cm_polylib.c`. Bezier control points are
//! f32 (as in the collision grid); math intermediates stay f64.

use quake_contracts::math::{vec3, Bounds, Vec3};

use crate::q3_clip_models::CollisionDebugSurface;
use crate::q3_polylib::{winding_bounds, CollisionWinding, CollisionWindingLibrary};

const EPSILON: f64 = 0.1; // Math.fround(0.1) in the TS donor
const MAX_GRID: usize = 129;
const MAX_PATCH_PLANES: usize = 2048;
const MAX_FACETS: usize = 1024;

fn at<T>(values: &[T], index: usize) -> &T {
    values
        .get(index)
        .unwrap_or_else(|| panic!("patch index {index} out of range"))
}

fn f32r(x: f64) -> f64 {
    (x as f32) as f64
}

fn v3(x: f64, y: f64, z: f64) -> Vec3 {
    vec3(x as f32, y as f32, z as f32)
}

/// `dot3Double` (`patchDot`).
fn pdot(a: Vec3, b: Vec3) -> f64 {
    a.x as f64 * b.x as f64 + a.y as f64 * b.y as f64 + a.z as f64 * b.z as f64
}

/// `cross3Stored` (`patchCross`).
fn pcross(a: Vec3, b: Vec3) -> Vec3 {
    v3(
        a.y as f64 * b.z as f64 - a.z as f64 * b.y as f64,
        a.z as f64 * b.x as f64 - a.x as f64 * b.z as f64,
        a.x as f64 * b.y as f64 - a.y as f64 * b.x as f64,
    )
}

/// `normalize3Stored` (`normalizePatchVector`): zero returns the input.
fn pnorm(value: Vec3) -> Vec3 {
    let length = (pdot(value, value)).sqrt();
    if length == 0.0 {
        value
    } else {
        v3(
            value.x as f64 * (1.0 / length),
            value.y as f64 * (1.0 / length),
            value.z as f64 * (1.0 / length),
        )
    }
}

/// f32-rounded `dot3`.
fn dot3(a: Vec3, b: Vec3) -> f64 {
    f32r(
        f32r(f32r(a.x as f64 * b.x as f64) + f32r(a.y as f64 * b.y as f64))
            + f32r(a.z as f64 * b.z as f64),
    )
}

/// f32-rounded `length3`.
fn length3(value: Vec3) -> f64 {
    f32r(dot3(value, value).sqrt())
}

fn sub(a: Vec3, b: Vec3) -> Vec3 {
    v3(
        a.x as f64 - b.x as f64,
        a.y as f64 - b.y as f64,
        a.z as f64 - b.z as f64,
    )
}

fn add(a: Vec3, b: Vec3) -> Vec3 {
    v3(
        a.x as f64 + b.x as f64,
        a.y as f64 + b.y as f64,
        a.z as f64 + b.z as f64,
    )
}

fn scale(a: Vec3, s: f64) -> Vec3 {
    v3(a.x as f64 * s, a.y as f64 * s, a.z as f64 * s)
}

fn lerp(from: Vec3, to: Vec3, fraction: f64) -> Vec3 {
    v3(
        from.x as f64 + fraction * (to.x as f64 - from.x as f64),
        from.y as f64 + fraction * (to.y as f64 - from.y as f64),
        from.z as f64 + fraction * (to.z as f64 - from.z as f64),
    )
}

fn negate(plane: &GeneratedPatchPlane) -> GeneratedPatchPlane {
    GeneratedPatchPlane {
        normal: scale(plane.normal, -1.0),
        distance: -plane.distance,
    }
}

fn curve_midpoint(a: Vec3, b: Vec3, c: Vec3) -> Vec3 {
    v3(
        0.5 * (0.5 * (a.x as f64 + b.x as f64) + 0.5 * (b.x as f64 + c.x as f64)),
        0.5 * (0.5 * (a.y as f64 + b.y as f64) + 0.5 * (b.y as f64 + c.y as f64)),
        0.5 * (0.5 * (a.z as f64 + b.z as f64) + 0.5 * (b.z as f64 + c.z as f64)),
    )
}

fn from_points(a: Vec3, b: Vec3, c: Vec3) -> Option<(Vec3, f64)> {
    let normal = pnorm(pcross(sub(c, a), sub(b, a)));
    if length3(normal) == 0.0 {
        None
    } else {
        Some((normal, f32r(pdot(a, normal))))
    }
}

fn close_points(a: Vec3, b: Vec3) -> bool {
    (a.x as f64 - b.x as f64).abs() <= EPSILON
        && (a.y as f64 - b.y as f64).abs() <= EPSILON
        && (a.z as f64 - b.z as f64).abs() <= EPSILON
}

fn plane_equal(a: &GeneratedPatchPlane, b: &GeneratedPatchPlane) -> bool {
    (a.normal.x as f64 - b.normal.x as f64).abs() < 0.0001
        && (a.normal.y as f64 - b.normal.y as f64).abs() < 0.0001
        && (a.normal.z as f64 - b.normal.z as f64).abs() < 0.0001
        && (a.distance - b.distance).abs() < 0.02
}

fn normal_signbits(normal: Vec3) -> usize {
    usize::from(normal.x < 0.0)
        | (usize::from(normal.y < 0.0) << 1)
        | (usize::from(normal.z < 0.0) << 2)
}

/// `GeneratedPatchPlane` in `patch.ts`: geometry plus the source signbits.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GeneratedPatchPlane {
    pub normal: Vec3,
    pub distance: f64,
}

impl GeneratedPatchPlane {
    fn signbits(&self) -> usize {
        normal_signbits(self.normal)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PatchBorder {
    /// Plane index, or -1 for a null border.
    pub plane: isize,
    pub inward: bool,
    pub no_adjust: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PatchFacet {
    pub surface: isize,
    pub borders: Vec<PatchBorder>,
}

pub struct PatchCollide {
    pub planes: Vec<GeneratedPatchPlane>,
    pub facets: Vec<PatchFacet>,
    pub bounds: Bounds,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PatchShape {
    Point {
        mins: Vec3,
        extents: Vec3,
    },
    Box {
        mins: Vec3,
        extents: Vec3,
    },
    Capsule {
        extents: Vec3,
        radius: f64,
        offset: Vec3,
    },
}

/// Subdivision over one axis of the column grid (`subdivide` closure).
fn subdivide(columns: &mut Vec<Vec<Vec3>>) {
    let mut i = 0usize;
    while i + 2 < columns.len() {
        let (a, b, c) = {
            let a = columns[i].clone();
            let b = columns[i + 1].clone();
            let c = columns[i + 2].clone();
            (a, b, c)
        };
        let needed = a.iter().enumerate().any(|(y, p)| {
            length3(sub(curve_midpoint(*p, b[y], c[y]), lerp(*p, c[y], 0.5))) >= 16.0
        });
        if !needed {
            columns.remove(i + 1);
            i += 1;
            continue;
        }
        if columns.len() + 2 > MAX_GRID {
            panic!("collision subdivision exceeds MAX_GRID_SIZE");
        }
        let first = a
            .iter()
            .enumerate()
            .map(|(y, p)| lerp(*p, b[y], 0.5))
            .collect::<Vec<_>>();
        let last = b
            .iter()
            .enumerate()
            .map(|(y, p)| lerp(*p, c[y], 0.5))
            .collect::<Vec<_>>();
        let mid = a
            .iter()
            .enumerate()
            .map(|(y, p)| curve_midpoint(*p, b[y], c[y]))
            .collect::<Vec<_>>();
        columns.splice(i + 1..=i + 1, [first, mid, last]);
        // TS: i is unchanged after the splice; remnants are re-checked.
    }
    let mut i = 0usize;
    while i + 1 < columns.len() {
        let dup = columns[i]
            .iter()
            .zip(columns[i + 1].iter())
            .all(|(p, q)| close_points(*p, *q));
        if dup {
            columns.remove(i + 1);
        } else {
            i += 1;
        }
    }
}

/// `generatePatchCollide` in `patch.ts` (no debug surface).
pub fn generate_patch_collide(width: usize, height: usize, points: &[Vec3]) -> PatchCollide {
    generate_patch_collide_with_debug(width, height, points, None)
}

/// `generatePatchCollide` in `patch.ts` with an optional debug surface
/// (`debug: CollisionDebugSurface | null` in TS).
pub fn generate_patch_collide_with_debug(
    width: usize,
    height: usize,
    points: &[Vec3],
    mut debug: Option<&mut CollisionDebugSurface>,
) -> PatchCollide {
    if width <= 2 || height <= 2 {
        panic!("CM_GeneratePatchFacets: bad parameters: ({width}, {height}, managed points)");
    }
    if width.is_multiple_of(2) || height.is_multiple_of(2) {
        panic!("CM_GeneratePatchFacets: even sizes are invalid for quadratic meshes");
    }
    if width > MAX_GRID || height > MAX_GRID {
        panic!("CM_GeneratePatchFacets: source is > MAX_GRID_SIZE");
    }
    if points.len() != width * height {
        panic!("collision patch requires a complete control grid");
    }
    for p in points {
        if !p.x.is_finite() || !p.y.is_finite() || !p.z.is_finite() {
            panic!("nonfinite patch control point");
        }
    }
    let mut columns: Vec<Vec<Vec3>> = (0..width)
        .map(|x| (0..height).map(|y| points[y * width + x]).collect())
        .collect();
    let wrapped = |columns: &[Vec<Vec3>]| -> bool {
        let first = at(columns, 0);
        let last = at(columns, columns.len() - 1);
        first
            .iter()
            .zip(last.iter())
            .all(|(p, q)| close_points(*p, *q))
    };
    let wrap_height = wrapped(&columns);
    subdivide(&mut columns);
    // Transpose: rows become columns.
    let transposed: Vec<Vec<Vec3>> = (0..height)
        .map(|y| columns.iter().map(|column| column[y]).collect())
        .collect();
    columns = transposed;
    let wrap_width = wrapped(&columns);
    subdivide(&mut columns);
    let width = columns.len();
    let height = at(&columns, 0).len();
    let bounds = winding_bounds(&columns.iter().flatten().copied().collect::<Vec<_>>());
    // `patch.ts:231-232`: `(c_totalPatchBlocks + (width - 1) * (height - 1)) | 0`
    // with the post-subdivision dimensions, then
    // `debug?.windings ?? new CollisionWindingLibrary()`: generation winds
    // on the debug surface's library so allocations route through the host
    // memory. The library is swapped out of the surface for the duration of
    // generation (so `make_facet` can still borrow the surface for its
    // print/record hooks) and restored below.
    let mut windings = CollisionWindingLibrary::default();
    if let Some(d) = debug.as_deref_mut() {
        d.c_total_patch_blocks = d
            .c_total_patch_blocks
            .wrapping_add(((width - 1) * (height - 1)) as i32);
        std::mem::swap(&mut d.windings, &mut windings);
    }
    let mut planes: Vec<GeneratedPatchPlane> = Vec::new();
    let find_plane = |a: Vec3, b: Vec3, c: Vec3, planes: &mut Vec<GeneratedPatchPlane>| -> isize {
        let Some((normal, distance)) = from_points(a, b, c) else {
            return -1;
        };
        let found = planes.iter().position(|existing| {
            pdot(normal, existing.normal) >= 0.0
                && [a, b, c].iter().all(|point| {
                    (f32r(pdot(*point, existing.normal) - existing.distance)).abs() <= EPSILON
                })
        });
        if let Some(found) = found {
            return found as isize;
        }
        if planes.len() == MAX_PATCH_PLANES {
            panic!("MAX_PATCH_PLANES");
        }
        planes.push(GeneratedPatchPlane { normal, distance });
        planes.len() as isize - 1
    };
    let p = |columns: &[Vec<Vec3>], x: usize, y: usize| -> Vec3 { *at(at(columns, x), y) };
    let mut grid_planes: Vec<Vec<[isize; 2]>> = Vec::with_capacity(width - 1);
    for x in 0..width - 1 {
        let mut row = Vec::with_capacity(height - 1);
        for y in 0..height - 1 {
            row.push([
                find_plane(
                    p(&columns, x, y),
                    p(&columns, x + 1, y),
                    p(&columns, x + 1, y + 1),
                    &mut planes,
                ),
                find_plane(
                    p(&columns, x + 1, y + 1),
                    p(&columns, x, y + 1),
                    p(&columns, x, y),
                    &mut planes,
                ),
            ]);
        }
        grid_planes.push(row);
    }
    let gp =
        |x: usize, y: usize, triangle: usize| -> isize { at(at(&grid_planes, x), y)[triangle] };
    let edge_plane =
        |x: usize, y: usize, edge: usize, planes: &mut Vec<GeneratedPatchPlane>| -> isize {
            let (a, b, base, triangle): (Vec3, Vec3, Vec3, usize) = match edge {
                0 => (
                    p(&columns, x, y),
                    p(&columns, x + 1, y),
                    p(&columns, x, y),
                    0,
                ),
                1 => (
                    p(&columns, x + 1, y),
                    p(&columns, x + 1, y + 1),
                    p(&columns, x + 1, y),
                    0,
                ),
                2 => (
                    p(&columns, x + 1, y + 1),
                    p(&columns, x, y + 1),
                    p(&columns, x, y + 1),
                    1,
                ),
                3 => (
                    p(&columns, x, y + 1),
                    p(&columns, x, y),
                    p(&columns, x, y),
                    1,
                ),
                4 => (
                    p(&columns, x + 1, y + 1),
                    p(&columns, x, y),
                    p(&columns, x + 1, y + 1),
                    0,
                ),
                5 => (
                    p(&columns, x, y),
                    p(&columns, x + 1, y + 1),
                    p(&columns, x, y),
                    1,
                ),
                _ => panic!("unknown patch edge"),
            };
            let mut plane_index = gp(x, y, triangle);
            if plane_index == -1 {
                plane_index = gp(x, y, if triangle == 0 { 1 } else { 0 });
            }
            if plane_index == -1 {
                return -1;
            }
            let normal = at(planes, plane_index as usize).normal;
            find_plane(a, b, add(base, scale(normal, 4.0)), planes)
        };
    let mut facets: Vec<PatchFacet> = Vec::new();
    for x in 0..width - 1 {
        for y in 0..height - 1 {
            let first = gp(x, y, 0);
            let second = gp(x, y, 1);
            let mut top = if y > 0 {
                gp(x, y - 1, 1)
            } else if wrap_height {
                gp(x, height - 2, 1)
            } else {
                -1
            };
            let mut bottom = if y < height - 2 {
                gp(x, y + 1, 0)
            } else if wrap_height {
                gp(x, 0, 0)
            } else {
                -1
            };
            let mut left = if x > 0 {
                gp(x - 1, y, 0)
            } else if wrap_width {
                gp(width - 2, y, 0)
            } else {
                -1
            };
            let mut right = if x < width - 2 {
                gp(x + 1, y, 1)
            } else if wrap_width {
                gp(0, y, 1)
            } else {
                -1
            };
            let no_top = top == first;
            let no_bottom = bottom == second;
            let no_left = left == second;
            let no_right = right == first;
            if top == -1 || top == first {
                top = edge_plane(x, y, 0, &mut planes);
            }
            if bottom == -1 || bottom == second {
                bottom = edge_plane(x, y, 2, &mut planes);
            }
            if left == -1 || left == second {
                left = edge_plane(x, y, 3, &mut planes);
            }
            if right == -1 || right == first {
                right = edge_plane(x, y, 1, &mut planes);
            }
            if facets.len() == MAX_FACETS {
                panic!("MAX_FACETS");
            }
            let block = [
                p(&columns, x, y),
                p(&columns, x + 1, y),
                p(&columns, x + 1, y + 1),
                p(&columns, x, y + 1),
            ];
            if first == second {
                if first != -1 {
                    make_facet(
                        first,
                        &[top, right, bottom, left],
                        &[no_top, no_right, no_bottom, no_left],
                        &block,
                        &block,
                        &mut planes,
                        &mut windings,
                        &mut facets,
                        debug.as_deref_mut(),
                    );
                }
            } else {
                make_facet(
                    first,
                    &[
                        top,
                        right,
                        if second != -1 {
                            second
                        } else if bottom != -1 {
                            bottom
                        } else {
                            edge_plane(x, y, 4, &mut planes)
                        },
                    ],
                    &[no_top, no_right, false],
                    &[
                        p(&columns, x, y),
                        p(&columns, x + 1, y),
                        p(&columns, x + 1, y + 1),
                    ],
                    &block,
                    &mut planes,
                    &mut windings,
                    &mut facets,
                    debug.as_deref_mut(),
                );
                if facets.len() == MAX_FACETS {
                    panic!("MAX_FACETS");
                }
                make_facet(
                    second,
                    &[
                        bottom,
                        left,
                        if first != -1 {
                            first
                        } else if top != -1 {
                            top
                        } else {
                            edge_plane(x, y, 5, &mut planes)
                        },
                    ],
                    &[no_bottom, no_left, false],
                    &[
                        p(&columns, x + 1, y + 1),
                        p(&columns, x, y + 1),
                        p(&columns, x, y),
                    ],
                    &block,
                    &mut planes,
                    &mut windings,
                    &mut facets,
                    debug.as_deref_mut(),
                );
            }
        }
    }
    // Restore the winding library into the debug surface (see the swap near
    // the top) so its host memory and winding counters survive generation,
    // as with the shared `debug.windings` object in TS.
    if let Some(d) = debug {
        std::mem::swap(&mut d.windings, &mut windings);
    }
    PatchCollide {
        planes,
        facets,
        bounds: Bounds {
            min: sub(bounds.min, vec3(1.0, 1.0, 1.0)),
            max: add(bounds.max, vec3(1.0, 1.0, 1.0)),
        },
    }
}

#[allow(clippy::too_many_arguments)]
fn make_facet(
    surface: isize,
    raw_borders: &[isize],
    no_adjust: &[bool],
    vertices: &[Vec3],
    block: &[Vec3; 4],
    planes: &mut Vec<GeneratedPatchPlane>,
    windings: &mut CollisionWindingLibrary,
    facets: &mut Vec<PatchFacet>,
    mut debug: Option<&mut CollisionDebugSurface>,
) {
    let mut borders: Vec<PatchBorder> = Vec::new();
    for (border_index, index) in raw_borders.iter().enumerate() {
        if *index == -1 {
            borders.push(PatchBorder {
                plane: -1,
                inward: false,
                no_adjust: no_adjust[border_index],
            });
            continue;
        }
        let plane = at(planes, *index as usize);
        let ds: Vec<f64> = vertices
            .iter()
            .map(|point| f32r(pdot(*point, plane.normal) - plane.distance))
            .collect();
        let front = ds.iter().any(|d| *d > EPSILON);
        let back = ds.iter().any(|d| *d < -EPSILON);
        if !front && !back {
            borders.push(PatchBorder {
                plane: -1,
                inward: false,
                no_adjust: no_adjust[border_index],
            });
            continue;
        }
        // `patch.ts:327`: `debug?.recordMixedBorder(block)` when the border
        // plane cuts through both sides of the facet vertices.
        if front && back {
            if let Some(d) = debug.as_deref_mut() {
                d.record_mixed_border(*block);
            }
        }
        borders.push(PatchBorder {
            plane: *index,
            inward: front && !back,
            no_adjust: no_adjust[border_index],
        });
    }
    if surface == -1 {
        return;
    }
    let surface_plane = *at(planes, surface as usize);
    let mut winding: Option<CollisionWinding> =
        Some(windings.base_for_plane(&surface_plane.to_plane()));
    for border in borders.iter() {
        let Some(w) = winding.take() else { break };
        // CM_ValidateFacet leaves this allocation live when a border is invalid.
        if border.plane == -1 {
            return;
        }
        let clip_plane = at(planes, border.plane as usize);
        let clip_plane = if border.inward {
            *clip_plane
        } else {
            negate(clip_plane)
        };
        let chopped = windings.chop_in_place(w, &clip_plane.to_plane(), EPSILON);
        match chopped {
            Some(w) => winding = Some(w),
            None => break,
        }
    }
    let Some(mut winding) = winding.take() else {
        return;
    };
    let bounds = windings.bounds(&winding);
    windings.free(&mut winding);
    let delta = sub(bounds.max, bounds.min);
    if delta.x as f64 > 65535.0
        || delta.y as f64 > 65535.0
        || delta.z as f64 > 65535.0
        || bounds.min.x as f64 >= 65535.0
        || bounds.min.y as f64 >= 65535.0
        || bounds.min.z as f64 >= 65535.0
        || bounds.max.x as f64 <= -65535.0
        || bounds.max.y as f64 <= -65535.0
        || bounds.max.z as f64 <= -65535.0
    {
        return;
    }
    // CM_AddFacetBevels starts a second winding after validation frees the first.
    let mut winding: Option<CollisionWinding> =
        Some(windings.base_for_plane(&surface_plane.to_plane()));
    for border in borders.iter() {
        let Some(w) = winding.take() else { break };
        if border.plane == surface {
            winding = Some(w);
            continue;
        }
        let clip_plane = at(planes, border.plane as usize);
        let clip_plane = if border.inward {
            *clip_plane
        } else {
            negate(clip_plane)
        };
        let chopped = windings.chop_in_place(w, &clip_plane.to_plane(), EPSILON);
        match chopped {
            Some(w) => winding = Some(w),
            None => break,
        }
    }
    let Some(mut winding) = winding.take() else {
        facets.push(PatchFacet { surface, borders });
        return;
    };
    let bevel_bounds = windings.bounds(&winding);
    let winding_points: Vec<Vec3> = winding.points().to_vec();
    let duplicate = |plane: &GeneratedPatchPlane,
                     planes: &[GeneratedPatchPlane],
                     borders: &[PatchBorder]|
     -> bool {
        let mut indices = vec![surface];
        indices.extend(borders.iter().map(|b| b.plane));
        indices.iter().any(|index| {
            let existing = at(planes, *index as usize);
            plane_equal(existing, plane) || plane_equal(existing, &negate(plane))
        })
    };
    let axes = [
        vec3(1.0, 0.0, 0.0),
        vec3(0.0, 1.0, 0.0),
        vec3(0.0, 0.0, 1.0),
    ];
    for axis in axes {
        for direction in [-1.0f64, 1.0] {
            let normal = scale(axis, direction);
            let distance = if direction == 1.0 {
                dot3(normal, bevel_bounds.max)
            } else {
                dot3(normal, bevel_bounds.min)
            };
            let plane = GeneratedPatchPlane { normal, distance };
            if !duplicate(&plane, planes, &borders) {
                borders.push(find_plane2(&plane, planes));
            }
        }
    }
    for j in 0..winding_points.len() {
        let difference = sub(
            winding_points[j],
            winding_points[(j + 1) % winding_points.len()],
        );
        if length3(difference) < 0.5 {
            continue;
        }
        let mut edge = pnorm(difference);
        for axis in axes {
            let component = dot3(edge, axis);
            if (component - 1.0).abs() < 0.0001 {
                edge = axis;
                break;
            }
            if (component + 1.0).abs() < 0.0001 {
                edge = scale(axis, -1.0);
                break;
            }
        }
        if edge.x == 1.0
            || edge.x == -1.0
            || edge.y == 1.0
            || edge.y == -1.0
            || edge.z == 1.0
            || edge.z == -1.0
        {
            continue;
        }
        for axis in axes {
            for direction in [-1.0f64, 1.0] {
                let raw_normal = pcross(edge, scale(axis, direction));
                if length3(raw_normal) < 0.5 {
                    continue;
                }
                let normal = pnorm(raw_normal);
                let plane = GeneratedPatchPlane {
                    normal,
                    distance: f32r(pdot(winding_points[j], normal)),
                };
                if winding_points
                    .iter()
                    .any(|point| f32r(pdot(*point, normal) - plane.distance) > EPSILON)
                    || duplicate(&plane, planes, &borders)
                {
                    continue;
                }
                let border = find_plane2(&plane, planes);
                let clip_plane = at(planes, border.plane as usize);
                let clip_plane = if border.inward {
                    *clip_plane
                } else {
                    negate(clip_plane)
                };
                let winding_copy = windings.copy(&winding);
                let clipped = windings.chop_in_place(winding_copy, &clip_plane.to_plane(), EPSILON);
                if clipped.is_none() {
                    continue;
                }
                let mut clipped = clipped.unwrap();
                windings.free(&mut clipped);
                borders.push(border);
            }
        }
    }
    windings.free(&mut winding);
    borders.push(PatchBorder {
        plane: surface,
        inward: true,
        no_adjust: false,
    });
    if borders.len() > 27 {
        panic!("collision patch exceeds facet border storage");
    }
    facets.push(PatchFacet { surface, borders });
}

impl GeneratedPatchPlane {
    fn to_plane(self) -> quake_contracts::math::Plane {
        quake_contracts::math::Plane {
            normal: self.normal,
            distance: self.distance as f32,
        }
    }
}

fn find_plane2(plane: &GeneratedPatchPlane, planes: &mut Vec<GeneratedPatchPlane>) -> PatchBorder {
    for (index, existing) in planes.iter().enumerate() {
        if plane_equal(existing, plane) {
            return PatchBorder {
                plane: index as isize,
                inward: false,
                no_adjust: false,
            };
        }
        if plane_equal(existing, &negate(plane)) {
            return PatchBorder {
                plane: index as isize,
                inward: true,
                no_adjust: false,
            };
        }
    }
    if planes.len() == MAX_PATCH_PLANES {
        panic!("MAX_PATCH_PLANES");
    }
    planes.push(*plane);
    PatchBorder {
        plane: planes.len() as isize - 1,
        inward: false,
        no_adjust: false,
    }
}

fn box_offset(plane: &GeneratedPatchPlane, normal: Vec3, mins: Vec3, extents: Vec3) -> f64 {
    let signbits = plane.signbits();
    // cm_trace.c's eight centered-box corners, indexed by the original
    // plane's stored signs.
    pdot(
        vec3(
            if signbits & 1 != 0 { extents.x } else { mins.x },
            if signbits & 2 != 0 { extents.y } else { mins.y },
            if signbits & 4 != 0 { extents.z } else { mins.z },
        ),
        normal,
    )
}

fn expanded(
    source: &GeneratedPatchPlane,
    shape: &PatchShape,
    border: Option<&PatchBorder>,
) -> GeneratedPatchPlane {
    let plane = if border.is_some_and(|b| b.inward) {
        negate(source)
    } else {
        *source
    };
    let n = plane.normal;
    match *shape {
        PatchShape::Point { .. } => plane,
        PatchShape::Capsule { radius, offset, .. } => {
            let offset = radius + dot3(n, offset).abs();
            GeneratedPatchPlane {
                normal: n,
                distance: f32r(plane.distance + offset),
            }
        }
        PatchShape::Box { mins, extents } => {
            let offset = box_offset(source, n, mins, extents);
            GeneratedPatchPlane {
                normal: n,
                distance: f32r(
                    plane.distance
                        + if border.is_none() {
                            -offset
                        } else {
                            offset.abs()
                        },
                ),
            }
        }
    }
}

/// `positionInPatch` in `patch.ts`.
pub fn position_in_patch(patch: &PatchCollide, start: Vec3, shape: &PatchShape) -> bool {
    if matches!(shape, PatchShape::Point { .. }) {
        return false;
    }
    patch.facets.iter().any(|facet| {
        let surface = expanded(at(&patch.planes, facet.surface as usize), shape, None);
        if dot3(start, surface.normal) > surface.distance {
            return false;
        }
        facet.borders.iter().all(|border| {
            let plane = expanded(
                at(&patch.planes, border.plane as usize),
                shape,
                Some(border),
            );
            dot3(start, plane.normal) <= plane.distance
        })
    })
}

pub struct PatchTraceHit {
    pub fraction: f64,
    pub normal: Vec3,
    pub distance: f64,
}

/// `tracePatch` in `patch.ts`.
pub fn trace_patch(
    patch: &PatchCollide,
    start: Vec3,
    end: Vec3,
    shape: &PatchShape,
) -> Option<PatchTraceHit> {
    trace_patch_max(patch, start, end, shape, 1.0)
}

pub fn trace_patch_with_debug(
    patch: &PatchCollide,
    start: Vec3,
    end: Vec3,
    shape: &PatchShape,
    debug: Option<&mut CollisionDebugSurface>,
) -> Option<PatchTraceHit> {
    trace_patch_max_with_debug(patch, start, end, shape, 1.0, debug)
}

pub fn trace_patch_max(
    patch: &PatchCollide,
    start: Vec3,
    end: Vec3,
    shape: &PatchShape,
    max_fraction: f64,
) -> Option<PatchTraceHit> {
    trace_patch_max_with_debug(patch, start, end, shape, max_fraction, None)
}

/// `tracePatch` in `patch.ts` with an optional debug surface
/// (`debug: CollisionDebugSurface | null` in TS).
pub fn trace_patch_max_with_debug(
    patch: &PatchCollide,
    start: Vec3,
    end: Vec3,
    shape: &PatchShape,
    max_fraction: f64,
    mut debug: Option<&mut CollisionDebugSurface>,
) -> Option<PatchTraceHit> {
    let (mins, extents) = match *shape {
        PatchShape::Point { mins, extents } => (mins, extents),
        PatchShape::Capsule { extents, .. } => (vec3(0.0, 0.0, 0.0), extents),
        PatchShape::Box { mins, extents } => (mins, extents),
    };
    if matches!(shape, PatchShape::Point { .. }) {
        let relationships: Vec<(bool, f64)> = patch
            .planes
            .iter()
            .map(|plane| {
                let offset = box_offset(plane, plane.normal, mins, extents);
                let d1 = f32r(dot3(start, plane.normal) - plane.distance + offset);
                let d2 = f32r(dot3(end, plane.normal) - plane.distance + offset);
                let crossing = if d1 == d2 {
                    99999.0
                } else {
                    f32r(d1 / (d1 - d2))
                };
                (d1 > 0.0, if crossing <= 0.0 { 99999.0 } else { crossing })
            })
            .collect();
        let mut result: Option<PatchTraceHit> = None;
        let mut fraction = max_fraction;
        for facet in patch.facets.iter() {
            let surface = at(&relationships, facet.surface as usize);
            if !surface.0 || surface.1 > fraction {
                continue;
            }
            if !facet.borders.iter().all(|border| {
                let side = at(&relationships, border.plane as usize);
                if side.0 != border.inward {
                    side.1 <= surface.1
                } else {
                    side.1 >= surface.1
                }
            }) {
                continue;
            }
            // `patch.ts:522`: `debug?.recordTrace(patch, facet, true)`.
            if let Some(d) = debug.as_deref_mut() {
                d.record_trace(patch, facet, true);
            }
            let plane = at(&patch.planes, facet.surface as usize);
            let offset = box_offset(plane, plane.normal, mins, extents);
            let d1 = f32r(dot3(start, plane.normal) - plane.distance + offset);
            let d2 = f32r(dot3(end, plane.normal) - plane.distance + offset);
            fraction = (f32r((d1 - 0.125) / (d1 - d2))).max(0.0);
            result = Some(PatchTraceHit {
                fraction,
                normal: plane.normal,
                distance: plane.distance,
            });
        }
        return result;
    }
    let mut result: Option<PatchTraceHit> = None;
    let mut fraction = max_fraction;
    for facet in patch.facets.iter() {
        let mut enter = -1.0f64;
        let mut leave = 1.0f64;
        let mut hit_index = -1isize;
        let mut best: Option<GeneratedPatchPlane> = None;
        let mut clip = |plane: &GeneratedPatchPlane, index: isize| -> bool {
            let d1 = f32r(dot3(start, plane.normal) - plane.distance);
            let d2 = f32r(dot3(end, plane.normal) - plane.distance);
            if d1 > 0.0 && (d2 >= 0.125 || d2 >= d1) {
                return false;
            }
            if d1 <= 0.0 && d2 <= 0.0 {
                return true;
            }
            if d1 > d2 {
                let f = f32r((d1 - 0.125) / (d1 - d2)).max(0.0);
                if f > enter {
                    enter = f;
                    hit_index = index;
                    best = Some(match *shape {
                        PatchShape::Capsule { offset, .. } => GeneratedPatchPlane {
                            normal: plane.normal,
                            distance: f32r(plane.distance - dot3(plane.normal, offset).abs()),
                        },
                        _ => *plane,
                    });
                }
            } else {
                leave = leave.min(f32r((d1 + 0.125) / (d1 - d2)).min(1.0));
            }
            true
        };
        if !clip(
            &expanded(at(&patch.planes, facet.surface as usize), shape, None),
            -1,
        ) {
            continue;
        }
        let mut valid = true;
        for (index, border) in facet.borders.iter().enumerate() {
            let plane = at(&patch.planes, border.plane as usize);
            if !clip(&expanded(plane, shape, Some(border)), index as isize) {
                valid = false;
                break;
            }
        }
        if valid
            && hit_index != facet.borders.len() as isize - 1
            && enter < leave
            && enter >= 0.0
            && enter < fraction
        {
            if let Some(best) = best {
                // `patch.ts:563`: `debug?.recordTrace(patch, facet, false)`.
                if let Some(d) = debug.as_deref_mut() {
                    d.record_trace(patch, facet, false);
                }
                fraction = enter;
                result = Some(PatchTraceHit {
                    fraction: enter,
                    normal: best.normal,
                    distance: best.distance,
                });
            }
        }
    }
    result
}
