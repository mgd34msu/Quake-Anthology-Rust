// SPDX-License-Identifier: GPL-2.0-or-later
//! Area geometry and ordinary reachabilities from id Software's
//! `be_aas_reach.c`. Port of
//! `bots/navigation/aas-reachability-geometry.ts`.

use quake_contracts::math::{vec3, Bounds, Vec3};
use quake_core::math::{add3, cross3, dot3, length3, normalize3, scale3, sub3};

use super::aas::{AasArea, AasAsset, AasFace, AasPlane};
use super::aas_at;
use super::reach_driver::ReachabilityContext;
use super::reach_settings::{aas_stop_event, AasMovementSettings};
use super::travel_type;

fn f(value: f64) -> f64 {
    value as f32 as f64
}

const ZERO: Vec3 = Vec3 {
    x: 0.0,
    y: 0.0,
    z: 0.0,
};
const UP: Vec3 = Vec3 {
    x: 0.0,
    y: 0.0,
    z: 1.0,
};

fn ma(start: Vec3, scale: f32, direction: Vec3) -> Vec3 {
    add3(start, scale3(direction, scale))
}

fn ma_double(start: Vec3, scale: f64, direction: Vec3) -> Vec3 {
    vec3(
        start.x + scale as f32 * direction.x,
        start.y + scale as f32 * direction.y,
        start.z + scale as f32 * direction.z,
    )
}

fn z(point: Vec3, height: f32) -> Vec3 {
    vec3(point.x, point.y, height)
}

/// Checked signed-integer conversion; `RangeError` on failure.
fn source_integer(value: f64) -> Result<i32, String> {
    let integer = value.trunc();
    if !integer.is_finite() || integer < -2147483648.0 || integer > 2147483647.0 {
        return Err(
            "AAS reachability numeric conversion exceeds source signed integer range".to_string(),
        );
    }
    Ok(integer as i64 as i32)
}

/// `|value|` after truncating; `RangeError` when that overflows.
fn integer_abs(value: f64) -> Result<i32, String> {
    let integer = source_integer(value)?;
    if integer == -2147483648 {
        return Err("AAS reachability abs of INT_MIN is undefined".to_string());
    }
    Ok(integer.abs())
}

fn close_bounds(a: Bounds, b: Bounds, vertical: bool) -> bool {
    for axis in 0..3 {
        if !vertical && axis == 2 {
            continue;
        }
        let (a_min, a_max, b_min, b_max) = match axis {
            0 => (a.min.x, a.max.x, b.min.x, b.max.x),
            1 => (a.min.y, a.max.y, b.min.y, b.max.y),
            _ => (a.min.z, a.max.z, b.min.z, b.max.z),
        };
        if a_min > f(b_max as f64 + 10.0) as f32 || a_max < f(b_min as f64 - 10.0) as f32 {
            return false;
        }
    }
    true
}

pub fn aas_face_area(world: &AasAsset, face: &AasFace) -> f32 {
    let first = *aas_at(&world.edge_indexes, face.first_edge as usize).expect("edge index");
    let edge = *aas_at(&world.edges, first.unsigned_abs() as usize).expect("edge");
    let origin = *aas_at(
        &world.vertices,
        edge[if first < 0 { 1 } else { 0 }] as usize,
    )
    .expect("vertex");
    let mut total = 0.0f64;
    for i in 1..face.edge_count - 1 {
        let number =
            *aas_at(&world.edge_indexes, (face.first_edge + i) as usize).expect("edge index");
        let current = *aas_at(&world.edges, number.unsigned_abs() as usize).expect("edge");
        let first_vertex = *aas_at(
            &world.vertices,
            current[if number < 0 { 1 } else { 0 }] as usize,
        )
        .expect("vertex");
        let last_vertex = *aas_at(
            &world.vertices,
            current[if number < 0 { 0 } else { 1 }] as usize,
        )
        .expect("vertex");
        total = f(total
            + 0.5
                * length3(cross3(
                    sub3(first_vertex, origin),
                    sub3(last_vertex, origin),
                )) as f64);
    }
    total as f32
}

pub fn aas_area_volume(world: &AasAsset, area_number: i32) -> f32 {
    let area = aas_at(&world.areas, area_number as usize).expect("area");
    let first_face_index =
        *aas_at(&world.face_indexes, area.first_face as usize).expect("face index");
    let first_face = aas_at(&world.faces, first_face_index.unsigned_abs() as usize).expect("face");
    let edge = *aas_at(
        &world.edges,
        (*aas_at(&world.edge_indexes, first_face.first_edge as usize).expect("edge index"))
            .unsigned_abs() as usize,
    )
    .expect("edge");
    let corner = *aas_at(&world.vertices, edge[0] as usize).expect("vertex");
    let mut volume = 0.0f64;
    for i in 0..area.face_count {
        let face_index =
            *aas_at(&world.face_indexes, (area.first_face + i) as usize).expect("face index");
        let face = aas_at(&world.faces, face_index.unsigned_abs() as usize).expect("face");
        let plane = aas_at(
            &world.planes,
            (face.plane ^ if face.back_area != area_number { 1 } else { 0 }) as usize,
        )
        .expect("plane");
        let distance = -f(dot3(corner, plane.normal) as f64 - plane.distance as f64);
        volume = f(volume + f(distance * aas_face_area(world, face) as f64));
    }
    f(volume / 3.0) as f32
}

pub fn aas_area_ground_face_area(world: &AasAsset, area_number: i32) -> f32 {
    let area = aas_at(&world.areas, area_number as usize).expect("area");
    let mut total = 0.0f64;
    for i in 0..area.face_count {
        let face_index =
            *aas_at(&world.face_indexes, (area.first_face + i) as usize).expect("face index");
        let face = aas_at(&world.faces, face_index.unsigned_abs() as usize).expect("face");
        if (face.flags & 4) != 0 {
            total = f(total + aas_face_area(world, face) as f64);
        }
    }
    total as f32
}

pub fn aas_face_center(world: &AasAsset, face_number: i32) -> Vec3 {
    let face = aas_at(&world.faces, face_number as usize).expect("face");
    let mut center = ZERO;
    for i in 0..face.edge_count {
        let edge_index =
            *aas_at(&world.edge_indexes, (face.first_edge + i) as usize).expect("edge index");
        let edge = aas_at(&world.edges, edge_index.unsigned_abs() as usize).expect("edge");
        center = add3(
            center,
            *aas_at(&world.vertices, edge[0] as usize).expect("vertex"),
        );
        center = add3(
            center,
            *aas_at(&world.vertices, edge[1] as usize).expect("vertex"),
        );
    }
    scale3(center, f(0.5 / face.edge_count as f64) as f32)
}

pub fn aas_fall_damage_distance(settings: &AasMovementSettings) -> i32 {
    let velocity = f((30.0f64 * 10000.0).sqrt());
    let time = f(velocity / settings.gravity as f64);
    source_integer(0.5 * settings.gravity as f64 * time * time).expect("fall damage distance")
}

pub fn aas_fall_delta(settings: &AasMovementSettings, distance: i32) -> f32 {
    let time = f(((distance as f64).abs() * 2.0 / settings.gravity as f64).sqrt());
    let delta = f(time * settings.gravity as f64);
    f(f(delta * delta) * 0.0001) as f32
}

pub fn aas_max_jump_height(settings: &AasMovementSettings, velocity: f32) -> f32 {
    let time = f(velocity as f64 / settings.gravity as f64);
    f(0.5 * settings.gravity as f64 * time * time) as f32
}

pub fn aas_max_jump_distance(settings: &AasMovementSettings, velocity: f32) -> f32 {
    let time = f((settings.max_jump_fall_height as f64 / (0.5 * settings.gravity as f64)).sqrt());
    f(settings.max_velocity as f64 * f(time + f(velocity as f64 / settings.gravity as f64))) as f32
}

pub fn aas_barrier_jump_travel_time(settings: &AasMovementSettings) -> i32 {
    source_integer(settings.jump_velocity as f64 / (settings.gravity as f64 * 0.1))
        .expect("barrier jump time")
        & 0xffff
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AasClosestEdgeRange {
    pub start1: Vec3,
    pub end1: Vec3,
    pub start2: Vec3,
    pub end2: Vec3,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct AasClosestEdgeState {
    pub range: Option<AasClosestEdgeRange>,
}

/// Active `AAS_ClosestEdgePoints`, including its original
/// horizontal projection formula.
pub fn aas_closest_edge_points(
    v1: Vec3,
    v2: Vec3,
    v3: Vec3,
    v4: Vec3,
    plane1: &AasPlane,
    plane2: &AasPlane,
    state: &mut AasClosestEdgeState,
    best_distance: &mut f32,
) -> f32 {
    let direction1 = z(sub3(v2, v1), 0.0);
    let direction2 = z(sub3(v4, v3), 0.0);
    fn projection(point: Vec3, edge_start: Vec3, direction: Vec3, plane: &AasPlane) -> Vec3 {
        let flat: Vec3 = if direction.x != 0.0 {
            let a = f(direction.y as f64 / direction.x as f64);
            let b = f(edge_start.y as f64 - f(a * edge_start.x as f64));
            let x = f(f(dot3(point, direction) as f64
                - f(f(a * direction.x as f64) + f(b * direction.y as f64)))
                / direction.x as f64);
            vec3(x as f32, f(f(a * x) + b) as f32, 0.0)
        } else {
            vec3(edge_start.x, point.y, 0.0)
        };
        z(
            flat,
            f(f(plane.distance as f64 - dot3(plane.normal, flat) as f64) / plane.normal.z as f64)
                as f32,
        )
    }
    let p1 = projection(v1, v3, direction2, plane2);
    let p2 = projection(v2, v3, direction2, plane2);
    let p3 = projection(v3, v1, direction1, plane1);
    let p4 = projection(v4, v1, direction1, plane1);
    let distance = |a: Vec3, b: Vec3| length3(sub3(b, a));
    let between = |point: Vec3, a: Vec3, b: Vec3| dot3(sub3(point, a), sub3(point, b)) <= 0.0;
    fn update(
        start: Vec3,
        end: Vec3,
        allow_range: bool,
        state: &mut AasClosestEdgeState,
        best_distance: &mut f32,
        distance: &dyn Fn(Vec3, Vec3) -> f32,
    ) {
        let current = distance(start, end);
        if allow_range && current > *best_distance - 0.5 && current < *best_distance + 0.5 {
            let range = state
                .range
                .expect("AAS_ClosestEdgePoints reads an uninitialized closest-point range");
            let (mut start1, mut start2, mut end1, mut end2) =
                (range.start1, range.start2, range.end1, range.end2);
            let first_start = distance(start1, start);
            let second_start = distance(start2, start);
            if first_start > second_start {
                if first_start > distance(start1, start2) {
                    start2 = start;
                }
            } else if second_start > distance(start1, start2) {
                start1 = start;
            }
            let first_end = distance(end1, end);
            let second_end = distance(end2, end);
            if first_end > second_end {
                if first_end > distance(end1, end2) {
                    end2 = end;
                }
            } else if second_end > distance(end1, end2) {
                end1 = end;
            }
            state.range = Some(AasClosestEdgeRange {
                start1,
                end1,
                start2,
                end2,
            });
        } else if current < *best_distance {
            *best_distance = current;
            state.range = Some(AasClosestEdgeRange {
                start1: start,
                end1: end,
                start2: start,
                end2: end,
            });
        }
    }
    let mut found = false;
    if between(p1, v3, v4) {
        update(v1, p1, true, state, best_distance, &distance);
        found = true;
    }
    if between(p2, v3, v4) {
        update(v2, p2, true, state, best_distance, &distance);
        found = true;
    }
    if between(p3, v1, v2) {
        update(p3, v3, true, state, best_distance, &distance);
        found = true;
    }
    if between(p4, v1, v2) {
        update(p4, v4, true, state, best_distance, &distance);
        found = true;
    }
    if !found {
        update(v1, v3, false, state, best_distance, &distance);
        update(v1, v4, false, state, best_distance, &distance);
        update(v2, v3, false, state, best_distance, &distance);
        update(v2, v4, false, state, best_distance, &distance);
    }
    *best_distance
}

struct StepCandidate {
    distance: f32,
    length: f32,
    edge: i32,
    start: Vec3,
    end: Vec3,
    normal: Vec3,
}

fn area_face(world: &AasAsset, area: &AasArea, index: i32) -> i32 {
    *aas_at(&world.face_indexes, (area.first_face + index) as usize).expect("face index")
}

pub struct AasReachabilityGeometry<'a> {
    pub context: ReachabilityContext<'a>,
}

impl<'a> AasReachabilityGeometry<'a> {
    fn grounded(&self, area: i32) -> bool {
        (self.context.setting(area).flags & 1) != 0
    }

    fn swim_area(&self, area: i32) -> bool {
        (self.context.setting(area).flags & 4) != 0
    }

    fn crouch(&self, area: i32) -> bool {
        (self.context.setting(area).presence & 2) == 0
    }

    fn ladder_area(&self, area: i32) -> bool {
        (self.context.setting(area).flags & 2) != 0
    }

    pub fn nearby_solid_or_gap(&self, start: Vec3, end: Vec3) -> bool {
        let direction = normalize3(z(sub3(end, start), 0.0));
        let mut point = ma(end, 48.0, direction);
        let mut area = self.context.point_area(point);
        if area == 0 {
            point = z(point, point.z + 16.0);
            area = self.context.point_area(point);
            if area == 0 {
                return true;
            }
        }
        area = self.context.point_area(ma(end, 64.0, direction));
        area != 0 && !self.swim_area(area) && !self.grounded(area)
    }

    pub fn swim(&mut self, from: i32, to: i32) -> bool {
        if !self.swim_area(from) || !self.swim_area(to) || self.crouch(to) {
            return false;
        }
        let area1 = *aas_at(&self.context.asset.areas, from as usize).expect("area");
        let area2 = *aas_at(&self.context.asset.areas, to as usize).expect("area");
        if !close_bounds(area1.bounds, area2.bounds, true) {
            return false;
        }
        for i in 0..area1.face_count {
            let signed_face = area_face(self.context.asset, &area1, i);
            let face_number = signed_face.abs();
            for j in 0..area2.face_count {
                if face_number != area_face(self.context.asset, &area2, j).abs() {
                    continue;
                }
                let start = aas_face_center(self.context.asset, face_number);
                if (self.context.spatial.point_contents(start) & 56) == 0 {
                    continue;
                }
                let face = *aas_at(&self.context.asset.faces, face_number as usize).expect("face");
                let Some(mut reach) = self.context.allocate() else {
                    return false;
                };
                reach.set_area(to);
                reach.set_face(face_number);
                reach.set_edge(0);
                reach.set_start(start);
                reach.set_end(ma(
                    start,
                    -2.0,
                    aas_at(
                        &self.context.asset.planes,
                        (face.plane ^ if signed_face < 0 { 1 } else { 0 }) as usize,
                    )
                    .expect("plane")
                    .normal,
                ));
                reach.set_travel_type(travel_type::SWIM);
                let mut time = 1.0;
                if aas_area_volume(self.context.asset, to) < 800.0 {
                    time = 201.0;
                }
                reach.set_travel_time(time).expect("travel time");
                self.context.link(from, reach);
                self.context.count("swim");
                return true;
            }
        }
        false
    }

    pub fn equal_floor_height(&mut self, from: i32, to: i32) -> bool {
        if !self.grounded(from) || !self.grounded(to) {
            return false;
        }
        let area1 = *aas_at(&self.context.asset.areas, from as usize).expect("area");
        let area2 = *aas_at(&self.context.asset.areas, to as usize).expect("area");
        if !close_bounds(area1.bounds, area2.bounds, false)
            || area2.bounds.min.z > area1.bounds.max.z
        {
            return false;
        }
        let mut best: Option<(f32, f32, i32, Vec3, Vec3)> = None;
        for i in 0..area1.face_count {
            let face1 = aas_at(
                &self.context.asset.faces,
                area_face(self.context.asset, &area1, i).unsigned_abs() as usize,
            )
            .expect("face");
            if (face1.flags & 4) == 0 {
                continue;
            }
            for j in 0..area2.face_count {
                let face2 = aas_at(
                    &self.context.asset.faces,
                    area_face(self.context.asset, &area2, j).unsigned_abs() as usize,
                )
                .expect("face");
                if (face2.flags & 4) == 0 {
                    continue;
                }
                for first in 0..face1.edge_count {
                    for second in 0..face2.edge_count {
                        let number = *aas_at(
                            &self.context.asset.edge_indexes,
                            (face1.first_edge + first) as usize,
                        )
                        .expect("edge index");
                        if number.abs()
                            != (*aas_at(
                                &self.context.asset.edge_indexes,
                                (face2.first_edge + second) as usize,
                            )
                            .expect("edge index"))
                            .abs()
                        {
                            continue;
                        }
                        let edge =
                            *aas_at(&self.context.asset.edges, number.unsigned_abs() as usize)
                                .expect("edge");
                        let v0 = *aas_at(&self.context.asset.vertices, edge[0] as usize)
                            .expect("vertex");
                        let v1 = *aas_at(&self.context.asset.vertices, edge[1] as usize)
                            .expect("vertex");
                        let length = length3(sub3(v1, v0));
                        let midpoint = scale3(add3(v0, v1), 0.5);
                        let edge_vector = if number < 0 {
                            sub3(v1, v0)
                        } else {
                            sub3(v0, v1)
                        };
                        let normal = normalize3(cross3(
                            edge_vector,
                            aas_at(&self.context.asset.planes, face2.plane as usize)
                                .expect("plane")
                                .normal,
                        ));
                        let start = ma_double(midpoint, 0.1, normal);
                        let raw_end = ma(midpoint, 5.0, normal);
                        let end = z(raw_end, raw_end.z + 0.125);
                        let height = dot3(UP, start);
                        let best_height = best.map(|b| b.0).unwrap_or(99999.0);
                        let best_length = best.map(|b| b.1).unwrap_or(0.0);
                        if height < best_height
                            || (height < f(best_height as f64 + 1.0) as f32 && length > best_length)
                        {
                            best = Some((height, length, number, start, end));
                        }
                    }
                }
            }
        }
        let Some((_, _, edge, start, end)) = best else {
            return false;
        };
        let Some(mut reach) = self.context.allocate() else {
            return false;
        };
        reach.set_area(to);
        reach.set_face(0);
        reach.set_edge(edge);
        reach.set_start(start);
        reach.set_end(end);
        reach.set_travel_type(travel_type::WALK);
        reach.set_travel_time(1.0).expect("travel time");
        if !self.crouch(from) && self.crouch(to) {
            reach
                .set_travel_time(f(
                    1.0 + self.context.movement_settings.start_crouch_time as f64
                ))
                .expect("travel time");
        }
        self.context.link(from, reach);
        self.context.count("equal floor");
        true
    }

    pub fn step_barrier_water_jump_walk_off_ledge(&mut self, from: i32, to: i32) -> bool {
        if (!self.grounded(from) && !self.swim_area(from))
            || (!self.grounded(to) && !self.swim_area(to))
        {
            return false;
        }
        let area1 = *aas_at(&self.context.asset.areas, from as usize).expect("area");
        let area2 = *aas_at(&self.context.asset.areas, to as usize).expect("area");
        let swim1 = self.swim_area(from);
        let settings = self.context.movement_settings;
        if !close_bounds(area1.bounds, area2.bounds, false) {
            return false;
        }
        let mut ground: Option<StepCandidate> = None;
        let mut water: Option<StepCandidate> = None;
        for i in 0..area1.face_count {
            let face_number = area_face(self.context.asset, &area1, i);
            let face_side = face_number < 0;
            let face1 = *aas_at(
                &self.context.asset.faces,
                face_number.unsigned_abs() as usize,
            )
            .expect("face");
            if (face1.flags & 4) == 0
                && (!swim1
                    || dot3(
                        aas_at(
                            &self.context.asset.planes,
                            (face1.plane ^ if face_side { 0 } else { 1 }) as usize,
                        )
                        .expect("plane")
                        .normal,
                        UP,
                    ) < 0.7)
            {
                continue;
            }
            for k in 0..face1.edge_count {
                let signed_edge = *aas_at(
                    &self.context.asset.edge_indexes,
                    (face1.first_edge + k) as usize,
                )
                .expect("edge index");
                let edge_number = signed_edge.abs();
                let mut side = signed_edge < 0;
                if (face1.flags & 4) == 0 {
                    side = side == face_side;
                }
                let edge1 = *aas_at(&self.context.asset.edges, edge_number as usize).expect("edge");
                let mut v1 = *aas_at(
                    &self.context.asset.vertices,
                    edge1[if side { 0 } else { 1 }] as usize,
                )
                .expect("vertex");
                let mut v2 = *aas_at(
                    &self.context.asset.vertices,
                    edge1[if side { 1 } else { 0 }] as usize,
                )
                .expect("vertex");
                let normal = normalize3(cross3(sub3(v2, v1), UP));
                // Source reuses dist for the vertical separation
                // inside the nested edge loop.
                let mut dist = dot3(normal, v1);
                for j in 0..area2.face_count {
                    let face2 = aas_at(
                        &self.context.asset.faces,
                        area_face(self.context.asset, &area2, j).unsigned_abs() as usize,
                    )
                    .expect("face");
                    if (face2.flags & 4) == 0 {
                        continue;
                    }
                    for l in 0..face2.edge_count {
                        let edge2 = *aas_at(
                            &self.context.asset.edges,
                            (*aas_at(
                                &self.context.asset.edge_indexes,
                                (face2.first_edge + l) as usize,
                            )
                            .expect("edge index"))
                            .unsigned_abs() as usize,
                        )
                        .expect("edge");
                        let mut v3 = *aas_at(&self.context.asset.vertices, edge2[0] as usize)
                            .expect("vertex");
                        let mut v4 = *aas_at(&self.context.asset.vertices, edge2[1] as usize)
                            .expect("vertex");
                        let diff1 = f(dot3(normal, v3) as f64 - dist as f64);
                        let diff2 = f(dot3(normal, v4) as f64 - dist as f64);
                        if diff1 < -0.1 || diff1 > 0.1 || diff2 < -0.1 || diff2 > 0.1 {
                            continue;
                        }
                        let ort = cross3(UP, normal);
                        let ort_dot = dot3(ort, ort) as f64;
                        let (mut y1, mut y2, mut y3, mut y4) = (v1.z, v2.z, v3.z, v4.z);
                        let (mut x1, mut x2, mut x3, mut x4) = (
                            f(dot3(v1, ort) as f64 / ort_dot),
                            f(dot3(v2, ort) as f64 / ort_dot),
                            f(dot3(v3, ort) as f64 / ort_dot),
                            f(dot3(v4, ort) as f64 / ort_dot),
                        );
                        if x1 > x2 {
                            std::mem::swap(&mut x1, &mut x2);
                            std::mem::swap(&mut y1, &mut y2);
                            std::mem::swap(&mut v1, &mut v2);
                        }
                        if x3 > x4 {
                            std::mem::swap(&mut x3, &mut x4);
                            std::mem::swap(&mut y3, &mut y4);
                            std::mem::swap(&mut v3, &mut v4);
                        }
                        if x2 <= x3 || x4 <= x1 {
                            continue;
                        }
                        let (dist1, dist2, p11, p12, p21, p22);
                        if x1 - 0.5 < x3 && x4 < x2 + 0.5 && x3 - 0.5 < x1 && x2 < x4 + 0.5 {
                            dist1 = f(y3 as f64 - y1 as f64);
                            dist2 = f(y4 as f64 - y2 as f64);
                            p11 = v1;
                            p21 = v2;
                            p12 = v3;
                            p22 = v4;
                        } else {
                            if x1 > x3 - 0.1 && x1 < x3 + 0.1 {
                                dist1 = f(y3 as f64 - y1 as f64);
                                p11 = v1;
                                p12 = v3;
                            } else if x1 < x3 {
                                let y = f(y1 as f64
                                    + f(f(f(x3 - x1) * f(y2 as f64 - y1 as f64)) / f(x2 - x1)));
                                dist1 = f(y3 as f64 - y);
                                p11 = z(v3, y as f32);
                                p12 = v3;
                            } else {
                                let y = f(y3 as f64
                                    + f(f(f(x1 - x3) * f(y4 as f64 - y3 as f64)) / f(x4 - x3)));
                                dist1 = f(y - y1 as f64);
                                p11 = v1;
                                p12 = z(v1, y as f32);
                            }
                            if x2 > x4 - 0.1 && x2 < x4 + 0.1 {
                                dist2 = f(y4 as f64 - y2 as f64);
                                p21 = v2;
                                p22 = v4;
                            } else if x2 < x4 {
                                let y = f(y3 as f64
                                    + f(f(f(x2 - x3) * f(y4 as f64 - y3 as f64)) / f(x4 - x3)));
                                dist2 = f(y - y2 as f64);
                                p21 = v2;
                                p22 = z(v2, y as f32);
                            } else {
                                let y = f(y1 as f64
                                    + f(f(f(x4 - x1) * f(y2 as f64 - y1 as f64)) / f(x2 - x1)));
                                dist2 = f(y4 as f64 - y);
                                p21 = z(v4, y as f32);
                                p22 = v4;
                            }
                        }
                        let (start, end);
                        if dist1 > f(dist2 - 1.0) && dist1 < f(dist2 + 1.0) {
                            dist = dist1 as f32;
                            start = scale3(add3(p11, p21), 0.5);
                            end = scale3(add3(p12, p22), 0.5);
                        } else if dist1 < dist2 {
                            dist = dist1 as f32;
                            start = p11;
                            end = p12;
                        } else {
                            dist = dist2 as f32;
                            start = p21;
                            end = p22;
                        }
                        let length = length3(sub3(p22, p12));
                        let prior = if (face1.flags & 4) != 0 {
                            &ground
                        } else {
                            &water
                        };
                        let best_dist = prior.as_ref().map(|c| c.distance).unwrap_or(99999.0);
                        let best_length = prior.as_ref().map(|c| c.length).unwrap_or(0.0);
                        if dist < best_dist
                            || (dist < f(best_dist as f64 + 1.0) as f32 && length > best_length)
                        {
                            let candidate = StepCandidate {
                                distance: dist,
                                length,
                                edge: edge_number,
                                start,
                                end,
                                normal,
                            };
                            if (face1.flags & 4) != 0 {
                                ground = Some(candidate);
                            } else {
                                water = Some(candidate);
                            }
                        }
                    }
                }
            }
        }
        if let Some(ground) = &ground {
            if ground.distance >= 0.0 && ground.distance < settings.max_step {
                let Some(mut reach) = self.context.allocate() else {
                    return false;
                };
                reach.set_area(to);
                reach.set_face(0);
                reach.set_edge(ground.edge);
                reach.set_start(ma_double(ground.start, 0.1, ground.normal));
                reach.set_end(ma(ground.end, 5.0, ground.normal));
                reach.set_travel_type(travel_type::WALK);
                reach.set_travel_time(0.0).expect("travel time");
                if !self.crouch(from) && self.crouch(to) {
                    reach
                        .set_travel_time(f(settings.start_crouch_time as f64))
                        .expect("travel time");
                }
                self.context.link(from, reach);
                self.context.count("step");
                return true;
            }
        }
        if let Some(water) = &water {
            let point = ma(water.end, -2.0, water.normal);
            let test_point = z(
                point,
                f(point.z as f64 - settings.max_water_jump as f64) as f32,
            );
            if self.swim_area(self.context.point_area(test_point))
                && water.distance < f(settings.max_water_jump as f64 + 24.0) as f32
                && !self.crouch(from)
                && !self.crouch(to)
            {
                let Some(mut reach) = self.context.allocate() else {
                    return false;
                };
                reach.set_area(to);
                reach.set_face(0);
                reach.set_edge(water.edge);
                reach.set_start(water.start);
                reach.set_end(ma(water.end, 15.0, water.normal));
                reach.set_travel_type(travel_type::WATERJUMP);
                reach
                    .set_travel_time(settings.water_jump_time as f64)
                    .expect("travel time");
                self.context.link(from, reach);
                self.context.count("waterjump");
                return true;
            }
        }
        if let Some(ground) = &ground {
            if ground.distance > 0.0
                && ground.distance < settings.max_barrier
                && (water.is_none()
                    || f(
                        ground.distance as f64 - water.as_ref().map(|w| w.distance).unwrap() as f64
                    ) < 16.0)
                && !self.crouch(from)
                && !self.crouch(to)
            {
                let Some(mut reach) = self.context.allocate() else {
                    return false;
                };
                reach.set_area(to);
                reach.set_face(0);
                reach.set_edge(ground.edge);
                reach.set_start(ma_double(ground.start, 0.1, ground.normal));
                reach.set_end(ma(ground.end, 5.0, ground.normal));
                reach.set_travel_type(travel_type::BARRIERJUMP);
                reach
                    .set_travel_time(settings.barrier_jump_time as f64)
                    .expect("travel time");
                self.context.link(from, reach);
                self.context.count("barrier");
                return true;
            }
        }
        let Some(ground) = &ground else {
            return false;
        };
        if ground.distance >= 0.0 {
            return false;
        }
        if ground.distance > -settings.max_step {
            let Some(mut reach) = self.context.allocate() else {
                return false;
            };
            reach.set_area(to);
            reach.set_face(0);
            reach.set_edge(ground.edge);
            reach.set_start(ma_double(ground.start, 0.1, ground.normal));
            reach.set_end(ma(ground.end, 5.0, ground.normal));
            reach.set_travel_type(travel_type::WALK);
            reach.set_travel_time(1.0).expect("travel time");
            self.context.link(from, reach);
            self.context.count("walk");
            return true;
        }
        if settings.max_fall_height != 0.0
            && !matches!(
                ground.distance.abs().partial_cmp(&settings.max_fall_height),
                Some(std::cmp::Ordering::Less)
            )
        {
            return false;
        }
        let ground_end = ma(ground.end, 2.0, ground.normal);
        let start = z(ground_end, ground.start.z);
        let end = z(ground_end, ground_end.z + 4.0);
        let trace = self.context.spatial.trace_client_bbox(start, end, 2);
        if trace.start_solid
            || !matches!(
                trace.fraction.partial_cmp(&1.0),
                Some(std::cmp::Ordering::Greater | std::cmp::Ordering::Equal)
            )
            || self.context.point_area(z(trace.end, trace.end.z + 1.0)) != to
        {
            return false;
        }
        for crossing in self.context.spatial.trace_areas(start, end, 10) {
            if (self.context.setting(crossing.area).contents & 8) != 0 {
                return false;
            }
        }
        let Some(mut reach) = self.context.allocate() else {
            return false;
        };
        reach.set_area(to);
        reach.set_face(0);
        reach.set_edge(ground.edge);
        reach.set_start(ground.start);
        reach.set_end(ground_end);
        reach.set_travel_type(travel_type::WALKOFFLEDGE);
        reach
            .set_travel_time(
                settings.start_walk_off_ledge_time as f64
                    + (ground.distance.abs() as f64 * 50.0) / settings.gravity as f64,
            )
            .expect("travel time");
        if !self.swim_area(to) && (self.context.setting(to).contents & 128) == 0 {
            if aas_fall_delta(&settings, ground.distance as i32) > settings.fall_delta5 {
                reach
                    .set_travel_time(f(
                        reach.travel_time() as f64 + settings.fall_damage5_time as f64
                    ))
                    .expect("travel time");
            }
            if aas_fall_delta(&settings, ground.distance as i32) > settings.fall_delta10 {
                reach
                    .set_travel_time(f(
                        reach.travel_time() as f64 + settings.fall_damage10_time as f64
                    ))
                    .expect("travel time");
            }
        }
        self.context.link(from, reach);
        self.context.count("walkoffledge");
        true
    }

    pub fn jump(&mut self, from: i32, to: i32) -> bool {
        if !self.grounded(from) || !self.grounded(to) || self.crouch(from) || self.crouch(to) {
            return false;
        }
        let area1 = *aas_at(&self.context.asset.areas, from as usize).expect("area");
        let area2 = *aas_at(&self.context.asset.areas, to as usize).expect("area");
        let settings = self.context.movement_settings;
        let maximum_distance =
            f(2.0 * aas_max_jump_distance(&settings, settings.jump_velocity) as f64);
        for axis in [0usize, 1] {
            let (a_min, a_max, b_min, b_max) = match axis {
                0 => (
                    area1.bounds.min.x,
                    area1.bounds.max.x,
                    area2.bounds.min.x,
                    area2.bounds.max.x,
                ),
                _ => (
                    area1.bounds.min.y,
                    area1.bounds.max.y,
                    area2.bounds.min.y,
                    area2.bounds.max.y,
                ),
            };
            if a_min > f(b_max as f64 + maximum_distance) as f32
                || a_max < f(b_min as f64 - maximum_distance) as f32
            {
                return false;
            }
        }
        if area2.bounds.min.z
            > f(area1.bounds.max.z as f64
                + aas_max_jump_height(&settings, settings.jump_velocity) as f64)
                as f32
        {
            return false;
        }
        let mut best_distance = 999999.0f32;
        let mut state = AasClosestEdgeState::default();
        for i in 0..area1.face_count {
            let face1 = aas_at(
                &self.context.asset.faces,
                area_face(self.context.asset, &area1, i).unsigned_abs() as usize,
            )
            .expect("face");
            if (face1.flags & 4) == 0 {
                continue;
            }
            for j in 0..area2.face_count {
                let face2 = aas_at(
                    &self.context.asset.faces,
                    area_face(self.context.asset, &area2, j).unsigned_abs() as usize,
                )
                .expect("face");
                if (face2.flags & 4) == 0 {
                    continue;
                }
                for k in 0..face1.edge_count {
                    let edge1 = aas_at(
                        &self.context.asset.edges,
                        (*aas_at(
                            &self.context.asset.edge_indexes,
                            (face1.first_edge + k) as usize,
                        )
                        .expect("edge index"))
                        .unsigned_abs() as usize,
                    )
                    .expect("edge");
                    let v1 =
                        *aas_at(&self.context.asset.vertices, edge1[0] as usize).expect("vertex");
                    let v2 =
                        *aas_at(&self.context.asset.vertices, edge1[1] as usize).expect("vertex");
                    for l in 0..face2.edge_count {
                        let edge2 = aas_at(
                            &self.context.asset.edges,
                            (*aas_at(
                                &self.context.asset.edge_indexes,
                                (face2.first_edge + l) as usize,
                            )
                            .expect("edge index"))
                            .unsigned_abs() as usize,
                        )
                        .expect("edge");
                        let v3 = *aas_at(&self.context.asset.vertices, edge2[0] as usize)
                            .expect("vertex");
                        let v4 = *aas_at(&self.context.asset.vertices, edge2[1] as usize)
                            .expect("vertex");
                        best_distance = aas_closest_edge_points(
                            v1,
                            v2,
                            v3,
                            v4,
                            aas_at(&self.context.asset.planes, face1.plane as usize)
                                .expect("plane"),
                            aas_at(&self.context.asset.planes, face2.plane as usize)
                                .expect("plane"),
                            &mut state,
                            &mut best_distance,
                        );
                    }
                }
            }
        }
        // The source calculates unused midpoints before this gate,
        // even when optimized AAS has no ground edges.
        if !(best_distance > 4.0 && best_distance < maximum_distance as f32) {
            return false;
        }
        let Some(range) = state.range else {
            panic!("Error: AAS_Reachability_Jump reads uninitialized closest edge points");
        };
        let best_start = scale3(add3(range.start1, range.start2), 0.5);
        let best_end = scale3(add3(range.end1, range.end2), 0.5);
        let (speed, travel_type) =
            if best_distance <= 48.0 && (f(best_start.z as f64 - best_end.z as f64)).abs() < 8.0 {
                (400.0f32, travel_type::WALKOFFLEDGE)
            } else {
                let fall_velocity = self
                    .context
                    .spatial
                    .horizontal_velocity_for_jump(0.0, best_start, best_end);
                if fall_velocity.0 {
                    (
                        f(fall_velocity.1 as f64 * 1.2) as f32,
                        travel_type::WALKOFFLEDGE,
                    )
                } else {
                    let jump_velocity = self.context.spatial.horizontal_velocity_for_jump(
                        settings.jump_velocity,
                        best_start,
                        best_end,
                    );
                    if !jump_velocity.0 {
                        return false;
                    }
                    let speed = f(jump_velocity.1 as f64 * 1.05) as f32;
                    if length3(z(sub3(best_end, best_start), 0.0)) < 10.0 {
                        return false;
                    }
                    (speed, travel_type::JUMP)
                }
            };
        let mut direction = normalize3(sub3(best_end, best_start));
        for test_start in [
            ma(best_start, 1.0, direction),
            ma(best_end, -1.0, direction),
        ] {
            let trace = self.context.spatial.trace_client_bbox(
                test_start,
                z(test_start, test_start.z - 100.0),
                2,
            );
            if trace.start_solid {
                return false;
            }
            if trace.fraction < 1.0
                && dot3(
                    aas_at(&self.context.asset.planes, trace.plane as usize)
                        .expect("plane")
                        .normal,
                    UP,
                ) >= 0.7
                && (self.context.spatial.point_contents(trace.end) & 24) == 0
                && f(test_start.z as f64 - trace.end.z as f64) <= settings.max_barrier as f64
            {
                return false;
            }
        }
        let command = if (travel_type & travel_type::MASK) == travel_type::JUMP {
            vec3(0.0, 0.0, settings.jump_velocity)
        } else {
            ZERO
        };
        direction = normalize3(z(sub3(best_end, best_start), 0.0));
        let sideways = cross3(direction, UP);
        let mut stop_events = aas_stop_event::HIT_GROUND
            | aas_stop_event::ENTER_WATER
            | aas_stop_event::ENTER_SLIME
            | aas_stop_event::ENTER_LAVA
            | aas_stop_event::HIT_GROUND_DAMAGE;
        if (self.context.setting(from).contents & 8) == 0
            && (self.context.setting(to).contents & 8) == 0
        {
            stop_events |= aas_stop_event::TOUCH_CLUSTER_PORTAL;
        }
        let mut found = false;
        let mut test_end = best_end;
        for i in 0..3 {
            match i {
                1 => test_end = add3(test_end, sideways),
                2 => test_end = sub3(best_end, sideways),
                _ => test_end = best_end,
            }
            direction = normalize3(z(sub3(test_end, best_start), 0.0));
            let prediction = self
                .context
                .spatial
                .predict_client_movement(super::reach_spatial::ClientMovementRequest {
                    entity_num: -1,
                    origin: best_start,
                    presence: 2,
                    on_ground: true,
                    velocity: scale3(direction, speed),
                    command_move: command,
                    command_frames: 3,
                    max_frames: 30,
                    frame_time: f(0.1) as f32,
                    stop_events,
                    stop_area: 0,
                    visualize: false,
                })
                .expect("jump prediction");
            if prediction.frames >= 30
                || (prediction.stop_event
                    & (aas_stop_event::ENTER_SLIME
                        | aas_stop_event::ENTER_LAVA
                        | aas_stop_event::TOUCH_CLUSTER_PORTAL))
                    != 0
            {
                return false;
            }
            let test_start = ma(prediction.end, -64.0, direction);
            found = self
                .context
                .spatial
                .trace_areas(prediction.end, z(test_start, test_start.z + 1.0), 10)
                .iter()
                .any(|crossing| crossing.area == to);
            if found {
                break;
            }
        }
        if !found {
            return false;
        }
        if self.context.debug {
            self.context.log(&format!(
                "jump reachability between {} and {}\r\n",
                from, to
            ));
        }
        let Some(mut reach) = self.context.allocate() else {
            return false;
        };
        reach.set_area(to);
        reach.set_face(0);
        reach.set_edge(0);
        reach.set_start(best_start);
        reach.set_end(best_end);
        reach.set_travel_type(travel_type);
        let delta = sub3(best_end, best_start);
        let height = delta.z;
        if (travel_type & travel_type::MASK) == travel_type::WALKOFFLEDGE
            && height > length3(z(delta, 0.0))
        {
            reach
                .set_travel_time(f(settings.start_walk_off_ledge_time as f64
                    + f(f(height as f64 * 50.0) / settings.gravity as f64)))
                .expect("travel time");
        } else {
            reach
                .set_travel_time(f(settings.start_jump_time as f64
                    + f(f(length3(sub3(best_start, best_end)) as f64 * 240.0)
                        / settings.max_walk_velocity as f64)))
                .expect("travel time");
        }
        if (self.context.setting(to).contents & 128) == 0 {
            let fall = f(best_start.z as f64 - best_end.z as f64);
            if aas_fall_delta(&settings, fall as i32) > settings.fall_delta5 {
                reach
                    .set_travel_time(f(
                        reach.travel_time() as f64 + settings.fall_damage5_time as f64
                    ))
                    .expect("travel time");
            } else if aas_fall_delta(&settings, fall as i32) > settings.fall_delta10 {
                reach
                    .set_travel_time(f(
                        reach.travel_time() as f64 + settings.fall_damage10_time as f64
                    ))
                    .expect("travel time");
            }
        }
        self.context.link(from, reach);
        self.context
            .count(if (travel_type & travel_type::MASK) == travel_type::JUMP {
                "jump"
            } else {
                "walkoffledge"
            });
        // The source returns false even after publishing a jump
        // reachability.
        false
    }

    pub fn ladder(&mut self, from: i32, to: i32) -> bool {
        if !self.ladder_area(from) || !self.ladder_area(to) {
            return false;
        }
        let settings = self.context.movement_settings;
        let maximum_height = aas_max_jump_height(&settings, settings.jump_velocity);
        let area1 = *aas_at(&self.context.asset.areas, from as usize).expect("area");
        let area2 = *aas_at(&self.context.asset.areas, to as usize).expect("area");
        #[derive(Clone, Copy)]
        struct Best {
            face1: AasFace,
            face2: AasFace,
            number1: i32,
            number2: i32,
            area1: f32,
            area2: f32,
            edge: i32,
        }
        let mut best: Option<Best> = None;
        for i in 0..area1.face_count {
            let number1 = area_face(self.context.asset, &area1, i);
            let face1 =
                *aas_at(&self.context.asset.faces, number1.unsigned_abs() as usize).expect("face");
            if (face1.flags & 2) == 0 {
                continue;
            }
            for j in 0..area2.face_count {
                let number2 = area_face(self.context.asset, &area2, j);
                let face2 = *aas_at(&self.context.asset.faces, number2.unsigned_abs() as usize)
                    .expect("face");
                if (face2.flags & 2) == 0 {
                    continue;
                }
                let mut shared = false;
                for k in 0..face1.edge_count {
                    let edge1 = *aas_at(
                        &self.context.asset.edge_indexes,
                        (face1.first_edge + k) as usize,
                    )
                    .expect("edge index");
                    for l in 0..face2.edge_count {
                        if edge1.abs()
                            != (*aas_at(
                                &self.context.asset.edge_indexes,
                                (face2.first_edge + l) as usize,
                            )
                            .expect("edge index"))
                            .abs()
                        {
                            continue;
                        }
                        let surface1 = aas_face_area(self.context.asset, &face1);
                        let surface2 = aas_face_area(self.context.asset, &face2);
                        if surface1 > best.map(|b| b.area1).unwrap_or(-9999.0)
                            && surface2 > best.map(|b| b.area2).unwrap_or(-9999.0)
                        {
                            best = Some(Best {
                                face1,
                                face2,
                                number1,
                                number2,
                                area1: surface1,
                                area2: surface2,
                                edge: edge1,
                            });
                        }
                        shared = true;
                        break;
                    }
                    if shared {
                        break;
                    }
                }
            }
        }
        let Some(best) = best else {
            return false;
        };
        let edge =
            *aas_at(&self.context.asset.edges, best.edge.unsigned_abs() as usize).expect("edge");
        let v1 = *aas_at(
            &self.context.asset.vertices,
            edge[if best.edge < 0 { 1 } else { 0 }] as usize,
        )
        .expect("vertex");
        let v2 = *aas_at(
            &self.context.asset.vertices,
            edge[if best.edge < 0 { 0 } else { 1 }] as usize,
        )
        .expect("vertex");
        let midpoint = scale3(add3(v1, v2), 0.5);
        let shared_edge = sub3(v2, v1);
        let mut plane1 = *aas_at(
            &self.context.asset.planes,
            (best.face1.plane ^ if best.number1 < 0 { 1 } else { 0 }) as usize,
        )
        .expect("plane");
        let plane2 = aas_at(
            &self.context.asset.planes,
            (best.face2.plane ^ if best.number2 < 0 { 1 } else { 0 }) as usize,
        )
        .expect("plane");
        let direction = normalize3(cross3(plane1.normal, shared_edge));
        let point1 = ma(midpoint, -32.0, direction);
        let point2 = ma(midpoint, 32.0, direction);
        let vertical1 =
            (integer_abs(dot3(plane1.normal, UP) as f64).expect("ladder plane") as f64) < 0.1;
        let vertical2 =
            (integer_abs(dot3(plane2.normal, UP) as f64).expect("ladder plane") as f64) < 0.1;
        if !vertical1 && !vertical2 {
            return false;
        }
        if vertical1
            && vertical2
            && dot3(plane1.normal, plane2.normal) > 0.7
            && ((integer_abs(dot3(shared_edge, UP) as f64).expect("ladder edge") as f64) < 0.7)
        {
            let Some(mut first) = self.context.allocate() else {
                return false;
            };
            first.set_area(to);
            first.set_face(best.number1);
            first.set_edge(best.edge.abs());
            first.set_start(point1);
            first.set_end(ma(point2, -3.0, plane1.normal));
            first.set_travel_type(travel_type::LADDER);
            first.set_travel_time(10.0).expect("travel time");
            self.context.link(from, first);
            self.context.count("ladder");
            let Some(mut second) = self.context.allocate() else {
                return false;
            };
            second.set_area(from);
            second.set_face(best.number2);
            second.set_edge(best.edge.abs());
            second.set_start(point2);
            second.set_end(ma(point1, -3.0, plane1.normal));
            second.set_travel_type(travel_type::LADDER);
            second.set_travel_time(10.0).expect("travel time");
            self.context.link(to, second);
            self.context.count("ladder");
            return true;
        }
        if vertical1 && (best.face2.flags & 4) != 0 {
            let Some(mut first) = self.context.allocate() else {
                return false;
            };
            first.set_area(to);
            first.set_face(best.number1);
            first.set_edge(best.edge.abs());
            first.set_start(point1);
            first.set_end(ma(z(point2, point2.z + 16.0), -15.0, plane1.normal));
            first.set_travel_type(travel_type::LADDER);
            first.set_travel_time(10.0).expect("travel time");
            self.context.link(from, first);
            self.context.count("ladder");
            let Some(mut second) = self.context.allocate() else {
                return false;
            };
            second.set_area(from);
            second.set_face(best.number2);
            second.set_edge(best.edge.abs());
            second.set_start(point2);
            second.set_end(point1);
            second.set_travel_type(travel_type::WALKOFFLEDGE);
            second.set_travel_time(10.0).expect("travel time");
            self.context.link(to, second);
            self.context.count("walkoffledge");
            return true;
        }
        if !vertical1 {
            return false;
        }
        let mut lowest: Option<(Vec3, i32)> = None;
        for i in 0..best.face1.edge_count {
            let edge_number = (*aas_at(
                &self.context.asset.edge_indexes,
                (best.face1.first_edge + i) as usize,
            )
            .expect("edge index"))
            .abs();
            let current = *aas_at(&self.context.asset.edges, edge_number as usize).expect("edge");
            let point = scale3(
                add3(
                    *aas_at(&self.context.asset.vertices, current[0] as usize).expect("vertex"),
                    *aas_at(&self.context.asset.vertices, current[1] as usize).expect("vertex"),
                ),
                0.5,
            );
            if point.z < lowest.map(|l| l.0.z).unwrap_or(99999.0) {
                lowest = Some((point, edge_number));
            }
        }
        plane1 = *aas_at(&self.context.asset.planes, best.face1.plane as usize).expect("plane");
        let Some((lowest_point, lowest_edge)) = lowest else {
            panic!("Error: AAS_Reachability_Ladder reads an uninitialized lowest point");
        };
        let offset = ma(lowest_point, 5.0, plane1.normal);
        let start = z(offset, offset.z + 5.0);
        let end = z(offset, offset.z - 100.0);
        let trace = self.context.spatial.trace_client_bbox(start, end, 2);
        if self.context.debug && trace.start_solid {
            self.context
                .log(&format!("trace from area {} started in solid\r\n", from));
        }
        let trace_end = z(trace.end, trace.end.z + 1.0);
        let destination = self.context.point_area(trace_end);
        let destination_area =
            *aas_at(&self.context.asset.areas, destination as usize).expect("area");
        for i in 0..destination_area.face_count {
            let face = aas_at(
                &self.context.asset.faces,
                area_face(self.context.asset, &destination_area, i).unsigned_abs() as usize,
            )
            .expect("face");
            if (face.flags & 2) != 0
                && (integer_abs(dot3(
                    aas_at(&self.context.asset.planes, face.plane as usize)
                        .expect("plane")
                        .normal,
                    UP,
                ) as f64)
                .expect("ladder face") as f64)
                    < 0.1
            {
                return false;
            }
        }
        if destination == from
            || self.context.exists(from, destination)
            || self.context.exists(destination, from)
        {
            return false;
        }
        if !matches!(
            f(start.z as f64 - trace_end.z as f64).partial_cmp(&(maximum_height as f64)),
            Some(std::cmp::Ordering::Less)
        ) {
            if self.context.debug {
                self.context.log(&format!(
                    "jump too high between area {} and {}\r\n",
                    destination, from
                ));
            }
            return false;
        }
        let Some(mut first) = self.context.allocate() else {
            return false;
        };
        first.set_area(destination);
        first.set_face(best.number1);
        first.set_edge(lowest_edge);
        first.set_start(lowest_point);
        first.set_end(trace_end);
        first.set_travel_type(travel_type::LADDER);
        first.set_travel_time(10.0).expect("travel time");
        self.context.link(from, first);
        self.context.count("ladder");
        let Some(mut second) = self.context.allocate() else {
            return false;
        };
        second.set_area(from);
        second.set_face(best.number1);
        second.set_edge(lowest_edge);
        second.set_start(trace_end);
        let finish = ma(lowest_point, -5.0, plane1.normal);
        second.set_end(z(finish, finish.z + 10.0));
        second.set_travel_type(travel_type::JUMP);
        second.set_travel_time(10.0).expect("travel time");
        self.context.link(destination, second);
        self.context.count("jump");
        true
    }

    pub fn walk_off_ledge(&mut self, area_number: i32) {
        if !self.grounded(area_number) || self.swim_area(area_number) {
            return;
        }
        let settings = self.context.movement_settings;
        let area = *aas_at(&self.context.asset.areas, area_number as usize).expect("area");
        for i in 0..area.face_count {
            let face1 = aas_at(
                &self.context.asset.faces,
                area_face(self.context.asset, &area, i).unsigned_abs() as usize,
            )
            .expect("face");
            if (face1.flags & 4) == 0 {
                continue;
            }
            for k in 0..face1.edge_count {
                let edge_number = *aas_at(
                    &self.context.asset.edge_indexes,
                    (face1.first_edge + k) as usize,
                )
                .expect("edge index");
                for j in 0..area.face_count {
                    let number2 = area_face(self.context.asset, &area, j);
                    let face2 = *aas_at(&self.context.asset.faces, number2.unsigned_abs() as usize)
                        .expect("face");
                    if (face2.flags & 4) != 0 {
                        continue;
                    }
                    for l in 0..face2.edge_count {
                        if edge_number.abs()
                            != (*aas_at(
                                &self.context.asset.edge_indexes,
                                (face2.first_edge + l) as usize,
                            )
                            .expect("edge index"))
                            .abs()
                        {
                            continue;
                        }
                        let other = if face2.front_area == area_number {
                            face2.back_area
                        } else {
                            face2.front_area
                        };
                        let other_area =
                            *aas_at(&self.context.asset.areas, other as usize).expect("area");
                        if self.grounded(other) {
                            let mut gap = false;
                            let mut shared = false;
                            for n in 0..other_area.face_count {
                                let number3 = area_face(self.context.asset, &other_area, n);
                                if number3.abs() == number2.abs() {
                                    continue;
                                }
                                let face3 = *aas_at(
                                    &self.context.asset.faces,
                                    number3.unsigned_abs() as usize,
                                )
                                .expect("face");
                                for m in 0..face3.edge_count {
                                    if (*aas_at(
                                        &self.context.asset.edge_indexes,
                                        (face3.first_edge + m) as usize,
                                    )
                                    .expect("edge index"))
                                    .abs()
                                        != edge_number.abs()
                                    {
                                        continue;
                                    }
                                    gap = (face3.flags & 1) == 0 || (face3.flags & 4) == 0;
                                    shared = true;
                                    break;
                                }
                                if shared {
                                    break;
                                }
                            }
                            if !gap {
                                break;
                            }
                        }
                        let edge = *aas_at(
                            &self.context.asset.edges,
                            edge_number.unsigned_abs() as usize,
                        )
                        .expect("edge");
                        let v1 = *aas_at(
                            &self.context.asset.vertices,
                            edge[if edge_number < 0 { 1 } else { 0 }] as usize,
                        )
                        .expect("vertex");
                        let v2 = *aas_at(
                            &self.context.asset.vertices,
                            edge[if edge_number < 0 { 0 } else { 1 }] as usize,
                        )
                        .expect("vertex");
                        let direction = normalize3(cross3(
                            aas_at(&self.context.asset.planes, face1.plane as usize)
                                .expect("plane")
                                .normal,
                            sub3(v2, v1),
                        ));
                        let midpoint = ma(scale3(add3(v1, v2), 0.5), 8.0, direction);
                        let test_end = z(midpoint, midpoint.z - 1000.0);
                        let trace = self
                            .context
                            .spatial
                            .trace_client_bbox(midpoint, test_end, 4);
                        if trace.start_solid {
                            break;
                        }
                        let destination = self.context.point_area(trace.end);
                        if destination == area_number
                            || self.context.exists(area_number, destination)
                            || (!self.grounded(destination) && !self.swim_area(destination))
                            || (self.context.setting(destination).contents & 6) != 0
                        {
                            break;
                        }
                        if self
                            .context
                            .spatial
                            .trace_areas(midpoint, test_end, 10)
                            .iter()
                            .any(|crossing| (self.context.setting(crossing.area).contents & 8) != 0)
                        {
                            break;
                        }
                        let distance = f(midpoint.z as f64 - trace.end.z as f64) as f32;
                        if settings.max_fall_height != 0.0
                            && distance.abs() > settings.max_fall_height
                        {
                            break;
                        }
                        let Some(mut reach) = self.context.allocate() else {
                            break;
                        };
                        reach.set_area(destination);
                        reach.set_face(0);
                        reach.set_edge(edge_number);
                        reach.set_start(midpoint);
                        reach.set_end(trace.end);
                        reach.set_travel_type(travel_type::WALKOFFLEDGE);
                        reach
                            .set_travel_time(
                                settings.start_walk_off_ledge_time as f64
                                    + (distance.abs() as f64 * 50.0) / settings.gravity as f64,
                            )
                            .expect("travel time");
                        if !self.swim_area(destination)
                            && (self.context.setting(destination).contents & 128) == 0
                        {
                            if aas_fall_delta(&settings, distance as i32) > settings.fall_delta5 {
                                reach
                                    .set_travel_time(f(reach.travel_time() as f64
                                        + settings.fall_damage5_time as f64))
                                    .expect("travel time");
                            } else if aas_fall_delta(&settings, distance as i32)
                                > settings.fall_delta10
                            {
                                reach
                                    .set_travel_time(f(reach.travel_time() as f64
                                        + settings.fall_damage10_time as f64))
                                    .expect("travel time");
                            }
                        }
                        self.context.link(area_number, reach);
                        self.context.count("walkoffledge");
                    }
                }
            }
        }
    }
}
