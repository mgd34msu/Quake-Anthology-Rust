// SPDX-License-Identifier: GPL-2.0-or-later
//! Bezier patch LOD preparation, stitching and selection (port of
//! `src/render/scene/patch-lod.ts`, translated from id Software's
//! renderer/tr_bsp.c and tr_surface.c), including `insertPatchStrip` and
//! `createMesh` from `src/render/scene/patch.ts`.
//!
//! `PatchMesh` is staged on the vertex/row layout the LOD core touches;
//! the BSP record allocation (`TemporaryPatchMesh`, `AllocatedPatchMesh`)
//! is carried as `is_temporary` plus the `PatchGrid` LOD volume it
//! resets (`patch_grid_from_mesh`). The binary `srfGridMesh_t` block
//! layout itself has no in-crate host and is not reproduced; the
//! observable `TemporaryPatchMesh` behaviors — bounds/origin/radius
//! computation, `replace` preserving the LOD volume, and the pinned
//! `moveToHunk` height-array self-copy — are ported as value
//! operations below.

use quake_contracts::math::{Vec2, Vec3, Vec4};
use quake_core::math::{
    add3, cross3, dot3, length3, normalize3, normalize3_or_zero, scale3, sub3, vec3,
};

/// `Q3BspVertex` in `contracts/scene.ts` (staged vertex layout).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BspVertex {
    pub position: Vec3,
    pub tex_coord: Vec2,
    pub lightmap_coord: Vec2,
    pub normal: Vec3,
    pub color: Vec4,
}

/// `PatchMesh` in `render/scene/patch.ts` (staged).
#[derive(Clone, Debug, PartialEq)]
pub struct PatchMesh {
    pub width: i64,
    pub height: i64,
    pub vertices: Vec<BspVertex>,
    pub indices: Vec<i64>,
    pub width_lod_error: Vec<f64>,
    pub height_lod_error: Vec<f64>,
    /// `mesh instanceof TemporaryPatchMesh` in the TS.
    pub is_temporary: bool,
}

/// `PatchGrid` in `render/scene/patch-lod.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct PatchGrid {
    pub mesh: PatchMesh,
    pub lod_origin: Vec3,
    pub lod_radius: f64,
}

fn vec2(x: f64, y: f64) -> Vec2 {
    Vec2 {
        x: x as f32,
        y: y as f32,
    }
}

fn at<T>(values: &[T], index: i64) -> Result<&T, String> {
    values
        .get(index as usize)
        .filter(|_| index >= 0)
        .ok_or_else(|| format!("patch LOD index {index} outside {}", values.len()))
}

/// `midpoint` in `render/scene/patch.ts`.
fn midpoint(a: &BspVertex, b: &BspVertex) -> BspVertex {
    // TS `>> 1` is ToInt32 + arithmetic shift; color inputs are small positives.
    let avg = |x: f32, y: f32| ((f64::from(x) + f64::from(y)) as i64) >> 1;
    BspVertex {
        position: scale3(add3(a.position, b.position), 0.5),
        normal: normalize3(add3(a.normal, b.normal)),
        tex_coord: vec2(
            (f64::from(a.tex_coord.x) + f64::from(b.tex_coord.x)) as f32 as f64 * 0.5,
            (f64::from(a.tex_coord.y) + f64::from(b.tex_coord.y)) as f32 as f64 * 0.5,
        ),
        lightmap_coord: vec2(
            (f64::from(a.lightmap_coord.x) + f64::from(b.lightmap_coord.x)) as f32 as f64 * 0.5,
            (f64::from(a.lightmap_coord.y) + f64::from(b.lightmap_coord.y)) as f32 as f64 * 0.5,
        ),
        color: Vec4 {
            x: avg(a.color.x, b.color.x) as f32,
            y: avg(a.color.y, b.color.y) as f32,
            z: avg(a.color.z, b.color.z) as f32,
            w: avg(a.color.w, b.color.w) as f32,
        },
    }
}

/// `createPatchGrid` in `render/scene/patch-lod.ts`.
pub fn create_patch_grid(mesh: PatchMesh, bounds_min: Vec3, bounds_max: Vec3) -> PatchGrid {
    let lod_origin = scale3(add3(bounds_min, bounds_max), 0.5);
    let lod_radius = f64::from(length3(sub3(bounds_min, lod_origin)));
    PatchGrid {
        mesh,
        lod_origin,
        lod_radius,
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum Direction {
    Width,
    Height,
}

struct Edge {
    direction: Direction,
    boundary: i64,
    count: i64,
    offset: i64,
    stride: i64,
}

fn edges_for(mesh: &PatchMesh) -> [Edge; 4] {
    let width = mesh.width;
    let height = mesh.height;
    [
        Edge {
            direction: Direction::Width,
            boundary: 0,
            count: width,
            offset: 0,
            stride: 1,
        },
        Edge {
            direction: Direction::Width,
            boundary: height - 1,
            count: width,
            offset: (height - 1) * width,
            stride: 1,
        },
        Edge {
            direction: Direction::Height,
            boundary: 0,
            count: height,
            offset: 0,
            stride: width,
        },
        Edge {
            direction: Direction::Height,
            boundary: width - 1,
            count: height,
            offset: width - 1,
            stride: width,
        },
    ]
}

fn edge_point<'x>(mesh: &'x PatchMesh, edge: &Edge, index: i64) -> Result<&'x Vec3, String> {
    let vertex = at(&mesh.vertices, edge.offset + edge.stride * index)?;
    Ok(&vertex.position)
}

fn matches(a: &Vec3, b: &Vec3) -> bool {
    (f64::from(((a.x - b.x) as f64) as f32)).abs() <= 0.1
        && (f64::from(((a.y - b.y) as f64) as f32)).abs() <= 0.1
        && (f64::from(((a.z - b.z) as f64) as f32)).abs() <= 0.1
}

fn merged(mesh: &PatchMesh, edge: &Edge) -> bool {
    for i in 1..edge.count - 1 {
        for j in i + 1..edge.count - 1 {
            if matches(
                edge_point(mesh, edge, i).unwrap(),
                edge_point(mesh, edge, j).unwrap(),
            ) {
                return true;
            }
        }
    }
    false
}

/// `insertPatchStrip` in `render/scene/patch.ts`. Error kind: RangeError.
pub fn insert_patch_strip(
    mesh: &PatchMesh,
    direction: Direction,
    index: i64,
    edge: i64,
    position: Vec3,
    lod_error: f64,
) -> Result<PatchMesh, String> {
    let width = mesh.width + i64::from(direction == Direction::Width);
    let height = mesh.height + i64::from(direction == Direction::Height);
    let old_size = if direction == Direction::Width {
        mesh.width
    } else {
        mesh.height
    };
    let edge_size = if direction == Direction::Width {
        mesh.height
    } else {
        mesh.width
    };
    if width > 65 || height > 65 || index < 1 || index >= old_size || edge < 0 || edge >= edge_size
    {
        return Err("invalid patch insertion".to_string());
    }
    let mut rows: Vec<Vec<BspVertex>> = Vec::with_capacity(height as usize);
    for y in 0..height {
        let mut row: Vec<BspVertex> = Vec::with_capacity(width as usize);
        for x in 0..width {
            let coordinate = if direction == Direction::Width { x } else { y };
            if coordinate != index {
                let old_x = x - i64::from(direction == Direction::Width && x > index);
                let old_y = y - i64::from(direction == Direction::Height && y > index);
                row.push(*at(&mesh.vertices, old_y * mesh.width + old_x)?);
                continue;
            }
            let next = y * mesh.width + x;
            let previous = next
                - if direction == Direction::Width {
                    1
                } else {
                    mesh.width
                };
            let mut point = midpoint(at(&mesh.vertices, previous)?, at(&mesh.vertices, next)?);
            if (if direction == Direction::Width { y } else { x }) == edge {
                point.position = position;
            }
            row.push(point);
        }
        rows.push(row);
    }
    let mut width_error = mesh.width_lod_error.clone();
    let mut height_error = mesh.height_lod_error.clone();
    if direction == Direction::Width {
        width_error.insert(index as usize, lod_error);
    } else {
        height_error.insert(index as usize, lod_error);
    }
    let mut result = create_mesh(rows, &width_error, &height_error);
    // `mesh.replace(result)` mutates the temporary block in TS; the value
    // the value caller observes is the created mesh.
    result.is_temporary = mesh.is_temporary;
    Ok(result)
}

/// `createMesh` in `render/scene/patch.ts` (normal recomputation included).
fn create_mesh(rows: Vec<Vec<BspVertex>>, width_error: &[f64], height_error: &[f64]) -> PatchMesh {
    let width = i64::try_from(rows[0].len()).unwrap_or(0);
    let height = i64::try_from(rows.len()).unwrap_or(0);
    let wrap_width = rows.iter().all(|row| {
        let delta = sub3(row[0].position, row[row.len() - 1].position);
        dot3(delta, delta) <= 1.0
    });
    let wrap_height = rows[0].iter().enumerate().all(|(x, point)| {
        let delta = sub3(point.position, rows[rows.len() - 1][x].position);
        dot3(delta, delta) <= 1.0
    });
    const NEIGHBORS: [(i64, i64); 8] = [
        (0, 1),
        (1, 1),
        (1, 0),
        (1, -1),
        (0, -1),
        (-1, -1),
        (-1, 0),
        (-1, 1),
    ];
    let mut vertices: Vec<BspVertex> = Vec::with_capacity(rows.len() * rows[0].len());
    for y in 0..height {
        for x in 0..width {
            let point = rows[y as usize][x as usize];
            let around: Vec<Option<Vec3>> = NEIGHBORS
                .iter()
                .map(|(dx, dy)| {
                    for distance in 1..=3 {
                        let mut nx = x + dx * distance;
                        let mut ny = y + dy * distance;
                        if wrap_width {
                            if nx < 0 {
                                nx += width - 1;
                            } else if nx >= width {
                                nx = 1 + nx - width;
                            }
                        }
                        if wrap_height {
                            if ny < 0 {
                                ny += height - 1;
                            } else if ny >= height {
                                ny = 1 + ny - height;
                            }
                        }
                        if nx < 0 || nx >= width || ny < 0 || ny >= height {
                            break;
                        }
                        let delta = sub3(rows[ny as usize][nx as usize].position, point.position);
                        if length3(delta) != 0.0 {
                            return Some(normalize3_or_zero(delta));
                        }
                    }
                    None
                })
                .collect();
            let mut normal = vec3(0.0, 0.0, 0.0);
            for k in 0..8 {
                let a = around[k];
                let b = around[(k + 1) & 7];
                if let (Some(a), Some(b)) = (a, b) {
                    let cross = cross3(b, a);
                    if length3(cross) != 0.0 {
                        normal = add3(normal, normalize3_or_zero(cross));
                    }
                }
            }
            vertices.push(BspVertex {
                position: point.position,
                tex_coord: point.tex_coord,
                lightmap_coord: point.lightmap_coord,
                normal: normalize3_or_zero(normal),
                color: point.color,
            });
        }
    }
    let mut indices: Vec<i64> = Vec::new();
    for y in 0..height - 1 {
        for x in 0..width - 1 {
            let a = y * width + x;
            let b = a + width;
            indices.extend([a, b, a + 1, a + 1, b, b + 1]);
        }
    }
    PatchMesh {
        width,
        height,
        vertices,
        indices,
        width_lod_error: width_error.to_vec(),
        height_lod_error: height_error.to_vec(),
        is_temporary: false,
    }
}

/// `transpose` in `render/scene/patch.ts`.
fn transpose(rows: &[Vec<BspVertex>]) -> Vec<Vec<BspVertex>> {
    let height = rows.len();
    let width = rows[0].len();
    (0..width)
        .map(|x| (0..height).map(|y| rows[y][x]).collect())
        .collect()
}

/// `tessellatePatch` in `render/scene/patch.ts`: adaptive quadratic
/// (tr_curve) subdivision with linear-column removal.
pub fn tessellate_patch(
    points: &[BspVertex],
    width: i64,
    height: i64,
    subdivisions: f64,
) -> Result<PatchMesh, String> {
    if width < 3
        || height < 3
        || width > 65
        || height > 65
        || width * height > 1024
        || width % 2 != 1
        || height % 2 != 1
        || points.len() != (width * height) as usize
        || !subdivisions.is_finite()
    {
        return Err("invalid quadratic patch dimensions or subdivision threshold".to_owned());
    }
    let mut rows: Vec<Vec<BspVertex>> = (0..height as usize)
        .map(|y| points[y * width as usize..(y + 1) * width as usize].to_vec())
        .collect();
    let mut errors: Vec<Vec<f64>> = Vec::new();
    for _ in 0..2 {
        let mut error = vec![0.0f64; 65];
        let mut x = 0usize;
        while x + 2 < rows[0].len() {
            let mut maximum = 0.0f32;
            for row in &rows {
                let a = row[x].position;
                let b = row[x + 1].position;
                let c = row[x + 2].position;
                // fround((a + 2b + c) * 0.25 - a) is the curve deviation.
                let curve = sub3(scale3(add3(add3(a, scale3(b, 2.0)), c), 0.25), a);
                let line = normalize3(sub3(c, a));
                let distance = sub3(curve, scale3(line, dot3(curve, line)));
                maximum = maximum.max(dot3(distance, distance));
            }
            maximum = maximum.sqrt();
            if maximum < 0.1 {
                error[x + 1] = 999.0;
            } else if (rows[0].len() as i64) + 2 > 65 || maximum <= subdivisions as f32 {
                error[x + 1] = (1.0 / maximum) as f64;
            } else {
                error[x + 2] = (1.0 / maximum) as f64;
                for row in &mut rows {
                    let previous = midpoint(&row[x], &row[x + 1]);
                    let next = midpoint(&row[x + 1], &row[x + 2]);
                    let third = midpoint(&previous, &next);
                    row.splice(x + 1..x + 2, [previous, third, next]);
                }
                // TS does x -= 2 then x += 2 in the loop head; net
                // effect: re-examine the previous pair after insertion.
                if x >= 2 {
                    x -= 2;
                } else {
                    x = 0;
                }
            }
            x += 2;
        }
        errors.push(error);
        rows = transpose(&rows);
    }
    let mut width = rows[0].len() as i64;
    let mut height = rows.len() as i64;
    #[allow(clippy::needless_range_loop)]
    for x in 0..width as usize {
        for y in (1..height as usize).step_by(2) {
            let point = rows[y][x];
            rows[y][x] = midpoint(
                &midpoint(&point, &rows[y + 1][x]),
                &midpoint(&point, &rows[y - 1][x]),
            );
        }
    }
    for row in &mut rows {
        for x in (1..row.len()).step_by(2) {
            let point = row[x];
            row[x] = midpoint(
                &midpoint(&point, &row[x + 1]),
                &midpoint(&point, &row[x - 1]),
            );
        }
    }
    let mut width_error = errors[0].to_vec();
    let mut height_error = errors[1].to_vec();
    let mut x = 1usize;
    while x < (width as usize - 1) {
        if width_error[x] == 999.0 {
            for row in &mut rows {
                row.remove(x);
            }
            width_error.remove(x);
            width -= 1;
            continue;
        }
        x += 1;
    }
    let mut y = 1usize;
    while y < (height as usize - 1) {
        if height_error[y] == 999.0 {
            rows.remove(y);
            height_error.remove(y);
            height -= 1;
            continue;
        }
        y += 1;
    }
    if height > width {
        rows = transpose(&rows);
        let old_width = width;
        let old_width_error = width_error;
        width = height;
        height = old_width;
        width_error = height_error[..width as usize].to_vec();
        width_error.reverse();
        height_error = old_width_error[..height as usize].to_vec();
    }
    Ok(create_mesh(
        rows,
        &width_error[..width as usize],
        &height_error[..height as usize],
    ))
}

/// `stitch` in `render/scene/patch-lod.ts`.
fn stitch(source: &PatchMesh, target: &PatchMesh) -> Option<PatchMesh> {
    let target_edges = edges_for(target);
    for reversed in [false, true] {
        for source_edge in edges_for(source) {
            if merged(source, &source_edge) {
                continue;
            }
            let mut k = if reversed { source_edge.count - 1 } else { 0 };
            loop {
                let next = k + if reversed { -2 } else { 2 };
                let middle = k + if reversed { -1 } else { 1 };
                // TS loop condition: reversed ? k > 1 : k < count - 2.
                let in_range = if reversed {
                    k > 1
                } else {
                    k < source_edge.count - 2
                };
                if !in_range {
                    break;
                }
                for target_edge in &target_edges {
                    if target_edge.count >= 65 {
                        continue;
                    }
                    for l in 0..target_edge.count - 1 {
                        let a = edge_point(target, target_edge, l).unwrap();
                        let b = edge_point(target, target_edge, l + 1).unwrap();
                        if !matches(edge_point(source, &source_edge, k).unwrap(), a)
                            || !matches(edge_point(source, &source_edge, next).unwrap(), b)
                        {
                            continue;
                        }
                        if (f64::from(a.x - b.x)).abs() < 0.01
                            && (f64::from(a.y - b.y)).abs() < 0.01
                            && (f64::from(a.z - b.z)).abs() < 0.01
                        {
                            continue;
                        }
                        let error_index = if reversed && k + 1 == source_edge.count {
                            middle
                        } else {
                            k + 1
                        };
                        let error = *source_edge_error(source, &source_edge, error_index).unwrap();
                        return Some(
                            insert_patch_strip(
                                target,
                                target_edge.direction,
                                l + 1,
                                target_edge.boundary,
                                *edge_point(source, &source_edge, middle).unwrap(),
                                error,
                            )
                            .unwrap(),
                        );
                    }
                }
                k += if reversed { -2 } else { 2 };
            }
        }
    }
    None
}

fn source_edge_error<'x>(source: &'x PatchMesh, edge: &Edge, index: i64) -> Option<&'x f64> {
    let errors = match edge.direction {
        Direction::Width => &source.width_lod_error,
        Direction::Height => &source.height_lod_error,
    };
    errors.get(index as usize)
}

struct Pending {
    mesh: PatchMesh,
    lod_origin: Vec3,
    lod_radius: f64,
    lod_fixed: i64,
    lod_stitched: bool,
}

/// `preparePatchGrids` in `render/scene/patch-lod.ts`.
pub fn prepare_patch_grids(
    input: Vec<PatchGrid>,
    on_stitched: &mut impl FnMut(i64),
    on_replaced: &mut impl FnMut(usize, &PatchGrid),
) -> Vec<PatchGrid> {
    let mut grids: Vec<Pending> = input
        .into_iter()
        .map(|grid| Pending {
            mesh: grid.mesh,
            lod_origin: grid.lod_origin,
            lod_radius: grid.lod_radius,
            lod_fixed: 0,
            lod_stitched: false,
        })
        .collect();
    let mut stitch_count = 0i64;
    loop {
        let mut visited = false;
        for i in 0..grids.len() {
            if grids[i].lod_stitched {
                continue;
            }
            grids[i].lod_stitched = true;
            visited = true;
            let group_origin = grids[i].lod_origin;
            let group_radius = grids[i].lod_radius;
            for j in 0..grids.len() {
                let same = {
                    let target = &grids[j];
                    target.lod_radius == group_radius
                        && target.lod_origin.x == group_origin.x
                        && target.lod_origin.y == group_origin.y
                        && target.lod_origin.z == group_origin.z
                };
                if !same {
                    continue;
                }
                loop {
                    let mesh = stitch(&grids[i].mesh, &grids[j].mesh);
                    let Some(mesh) = mesh else { break };
                    let temporary = mesh.is_temporary;
                    grids[j].mesh = mesh;
                    if !temporary {
                        grids[j].lod_fixed = 0;
                        grids[j].lod_stitched = false;
                    }
                    let replaced = PatchGrid {
                        mesh: grids[j].mesh.clone(),
                        lod_origin: grids[j].lod_origin,
                        lod_radius: grids[j].lod_radius,
                    };
                    on_replaced(j, &replaced);
                    stitch_count += 1;
                }
            }
        }
        if !visited {
            break;
        }
    }
    on_stitched(stitch_count);

    fn synchronize(grids: &mut [Pending], start: usize, source_index: usize) {
        let (source_origin, source_radius) = (
            grids[source_index].lod_origin,
            grids[source_index].lod_radius,
        );
        for j in start..grids.len() {
            if grids[j].lod_fixed == 2 {
                continue;
            }
            let same = grids[j].lod_radius == source_radius
                && grids[j].lod_origin.x == source_origin.x
                && grids[j].lod_origin.y == source_origin.y
                && grids[j].lod_origin.z == source_origin.z;
            if !same {
                continue;
            }
            let mut touch = false;
            let source_edges = edges_for(&grids[source_index].mesh);
            let target_edges = edges_for(&grids[j].mesh);
            for source_edge in &source_edges {
                if merged(&grids[source_index].mesh, source_edge) {
                    continue;
                }
                for k in 1..source_edge.count - 1 {
                    for target_edge in &target_edges {
                        if merged(&grids[j].mesh, target_edge) {
                            continue;
                        }
                        for l in 1..target_edge.count - 1 {
                            if !matches(
                                edge_point(&grids[source_index].mesh, source_edge, k).unwrap(),
                                edge_point(&grids[j].mesh, target_edge, l).unwrap(),
                            ) {
                                continue;
                            }
                            let value =
                                *source_edge_error(&grids[source_index].mesh, source_edge, k)
                                    .unwrap();
                            match target_edge.direction {
                                Direction::Width => {
                                    grids[j].mesh.width_lod_error[l as usize] = value
                                }
                                Direction::Height => {
                                    grids[j].mesh.height_lod_error[l as usize] = value
                                }
                            }
                            touch = true;
                        }
                    }
                }
            }
            if touch {
                grids[j].lod_fixed = 2;
                synchronize(grids, start, j);
            }
        }
    }

    for i in 0..grids.len() {
        if grids[i].lod_fixed != 0 {
            continue;
        }
        grids[i].lod_fixed = 2;
        synchronize(&mut grids, i + 1, i);
    }
    grids
        .into_iter()
        .map(|grid| PatchGrid {
            mesh: grid.mesh,
            lod_origin: grid.lod_origin,
            lod_radius: grid.lod_radius,
        })
        .collect()
}

/// Stitch adjacent Q3 Bezier patch LOD grids in the same LOD group
/// (`R_StitchAllPatches` + `R_FixSharedVertexLodError`) so shared edges match
/// vertex-for-vertex with zero T-junction seam cracks.
pub fn stitch_patch_lods(grids: Vec<PatchGrid>) -> Vec<PatchGrid> {
    if grids.len() < 2 {
        return grids;
    }
    prepare_patch_grids(grids, &mut |_| {}, &mut |_, _| {})
}

/// `selectPatchLod` in `render/scene/patch-lod.ts`.
pub fn select_patch_lod(
    grid: &PatchGrid,
    world_lod_origin: Vec3,
    view_origin: Vec3,
    view_forward: Vec3,
    lod_curve_error: f64,
) -> PatchMesh {
    let mut distance: f64 = f64::from(dot3(sub3(world_lod_origin, view_origin), view_forward));
    if distance < 0.0 {
        distance = -distance;
    }
    distance = f64::from((distance - grid.lod_radius) as f32);
    if distance < 1.0 {
        distance = 1.0;
    }
    let error = if lod_curve_error < 0.0 {
        0.0
    } else {
        f64::from((lod_curve_error / distance) as f32)
    };
    let mesh = &grid.mesh;
    let selected = |errors: &[f64]| -> Vec<i64> {
        let mut result = vec![0];
        for i in 1..(errors.len() as i64 - 1) {
            let candidate = errors[i as usize];
            if candidate <= error {
                result.push(i);
            }
        }
        result.push(errors.len() as i64 - 1);
        result
    };
    let columns = selected(&mesh.width_lod_error);
    let rows = selected(&mesh.height_lod_error);
    if columns.len() as i64 == mesh.width && rows.len() as i64 == mesh.height {
        return mesh.clone();
    }
    let mut vertices: Vec<BspVertex> = Vec::new();
    for y in &rows {
        for x in &columns {
            vertices.push(mesh.vertices[(y * mesh.width + x) as usize]);
        }
    }
    let mut indices: Vec<i64> = Vec::new();
    for y in 0..rows.len() as i64 - 1 {
        for x in 0..columns.len() as i64 - 1 {
            let a = y * columns.len() as i64 + x;
            let b = a + columns.len() as i64;
            indices.extend([a, b, a + 1, a + 1, b, b + 1]);
        }
    }
    PatchMesh {
        width: columns.len() as i64,
        height: rows.len() as i64,
        vertices,
        indices,
        width_lod_error: columns
            .iter()
            .map(|x| mesh.width_lod_error[*x as usize])
            .collect(),
        height_lod_error: rows
            .iter()
            .map(|y| mesh.height_lod_error[*y as usize])
            .collect(),
        is_temporary: mesh.is_temporary,
    }
}

/// `TemporaryPatchMesh.create` bounds sweep in `render/scene/patch.ts`:
/// the `99999`/`-99999` sentinel min/max over every vertex position.
pub fn patch_mesh_min_max(vertices: &[BspVertex]) -> (Vec3, Vec3) {
    let mut minimum = vec3(99999.0, 99999.0, 99999.0);
    let mut maximum = vec3(-99999.0, -99999.0, -99999.0);
    for vertex in vertices {
        let point = vertex.position;
        if point.x < minimum.x {
            minimum.x = point.x;
        }
        if point.y < minimum.y {
            minimum.y = point.y;
        }
        if point.z < minimum.z {
            minimum.z = point.z;
        }
        if point.x > maximum.x {
            maximum.x = point.x;
        }
        if point.y > maximum.y {
            maximum.y = point.y;
        }
        if point.z > maximum.z {
            maximum.z = point.z;
        }
    }
    (minimum, maximum)
}

/// `TemporaryPatchMesh.create` LOD volume: `origin = (min + max) * 0.5`,
/// `radius = length(min - origin)`, then `setLodVolume(origin, radius)`.
pub fn patch_mesh_lod_volume(vertices: &[BspVertex]) -> (Vec3, f64) {
    let (minimum, maximum) = patch_mesh_min_max(vertices);
    let origin = scale3(add3(minimum, maximum), 0.5);
    let radius = f64::from(length3(sub3(minimum, origin)));
    (origin, radius)
}

/// `TemporaryPatchMesh.create` + `createPatchGrid` in value form: a
/// `PatchGrid` whose LOD volume is recomputed from the mesh bounds
/// (`setLodVolume` in the TS `TemporaryPatchMesh` constructor path).
pub fn patch_grid_from_mesh(mesh: PatchMesh) -> PatchGrid {
    let (minimum, maximum) = patch_mesh_min_max(&mesh.vertices);
    create_patch_grid(mesh, minimum, maximum)
}

/// `TemporaryPatchMesh.replace` in `render/scene/patch.ts`: the
/// replacement keeps the old LOD volume, not the new mesh's bounds
/// volume.
pub fn replace_patch_grid_volume(old: &PatchGrid, new_mesh: PatchMesh) -> PatchGrid {
    PatchGrid {
        mesh: new_mesh,
        lod_origin: old.lod_origin,
        lod_radius: old.lod_radius,
    }
}

/// `TemporaryPatchMesh.moveToHunk` in `render/scene/patch.ts`, pinned
/// source behavior: pinned `tr_bsp.c` self-copies the old height error
/// array, so the hunk height array stays zeroed while vertices and the
/// width error array are copied. Returns the moved mesh as a
/// non-temporary `PatchMesh`.
pub fn move_patch_mesh_to_hunk(mesh: &PatchMesh) -> PatchMesh {
    PatchMesh {
        width: mesh.width,
        height: mesh.height,
        vertices: mesh.vertices.clone(),
        indices: mesh.indices.clone(),
        width_lod_error: mesh.width_lod_error.clone(),
        height_lod_error: vec![0.0; mesh.height as usize],
        is_temporary: false,
    }
}

/// `PatchMemoryProfile` in `render/scene/patch.ts` (allocator seam).
#[derive(Clone, Debug, PartialEq)]
pub enum PatchMemoryProfile {
    Diagnostic,
    SourceZone,
}

/// `PatchAllocator`/`PatchAllocation` in `render/scene/patch.ts`.
pub trait PatchAllocator {
    fn allocate_patch(&mut self, bytes: usize) -> Vec<u8>;
}

/// Diagnostic profile allocator: adapts the TS diagnostic path (fresh
/// `Uint8Array` per block). Byte contents are the caller's to fill.
pub struct DiagnosticPatchAllocator;

impl PatchAllocator for DiagnosticPatchAllocator {
    fn allocate_patch(&mut self, bytes: usize) -> Vec<u8> {
        vec![0u8; bytes]
    }
}

/// `temporaryBlock` grid size in `render/scene/patch.ts`:
/// `92 + width * height * 44` bytes for the `srfGridMesh_t` block.
pub fn patch_grid_block_bytes(width: i64, height: i64) -> usize {
    92 + (width * height * 44) as usize
}
