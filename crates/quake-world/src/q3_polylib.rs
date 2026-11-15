// SPDX-License-Identifier: GPL-2.0-or-later
//! Collision winding library (`world/collision/q3/polylib.ts`).
//! Translated from id Software's `cm_polylib.c`. Winding points are stored
//! f32 (as in the source allocation); math intermediates stay f64.

use quake_contracts::math::{vec3, Bounds, Plane, Vec3};

#[path = "q3poly_goldens.rs"]
#[allow(dead_code)]
pub mod q3poly_goldens;

const ON_EPSILON: f64 = 0.1; // Math.fround(0.1)
const MAX_MAP_BOUNDS: f64 = 65535.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum WindingSide {
    Front,
    Back,
    On,
    Cross,
}

fn at<T>(values: &[T], index: usize) -> &T {
    values
        .get(index)
        .unwrap_or_else(|| panic!("Winding point {index} outside allocation"))
}

fn f32r(x: f64) -> f64 {
    (x as f32) as f64
}

/// `dot3Double`.
fn dot(a: Vec3, b: Vec3) -> f64 {
    a.x as f64 * b.x as f64 + a.y as f64 * b.y as f64 + a.z as f64 * b.z as f64
}

/// `vec3` in `core/math.ts` stores f32 from f64 intermediates.
fn v3(x: f64, y: f64, z: f64) -> Vec3 {
    vec3(x as f32, y as f32, z as f32)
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

fn cross(a: Vec3, b: Vec3) -> Vec3 {
    v3(
        a.y as f64 * b.z as f64 - a.z as f64 * b.y as f64,
        a.z as f64 * b.x as f64 - a.x as f64 * b.z as f64,
        a.x as f64 * b.y as f64 - a.y as f64 * b.x as f64,
    )
}

/// `normalize3StoredOrZero` (`normalize` in polylib.ts).
fn normalize(value: Vec3) -> Vec3 {
    let length = dot(value, value).sqrt();
    if length == 0.0 {
        vec3(0.0, 0.0, 0.0)
    } else {
        scale(value, 1.0 / length)
    }
}

fn fixed(value: f32, digits: usize) -> String {
    if value.is_nan() {
        return if value.is_sign_negative() {
            "-nan".to_string()
        } else {
            "nan".to_string()
        };
    }
    if value.is_infinite() {
        return if value.is_sign_negative() {
            "-inf".to_string()
        } else {
            "inf".to_string()
        };
    }
    format!("{:.*}", digits, value)
}

/// `CollisionWinding`: a convex winding stored in a bump allocation.
/// `points` keeps the whole capacity (zero-filled past numPoints).
pub struct CollisionWinding {
    points: Vec<Vec3>,
    num_points: usize,
    freed: bool,
}

impl CollisionWinding {
    fn new(capacity: usize) -> Self {
        Self {
            points: vec![vec3(0.0, 0.0, 0.0); capacity],
            num_points: 0,
            freed: false,
        }
    }

    fn check(&self) {
        if self.freed {
            panic!("Winding allocation is freed");
        }
    }

    pub fn num_points(&self) -> usize {
        self.check();
        self.num_points
    }

    pub fn points(&self) -> &[Vec3] {
        self.check();
        &self.points[..self.num_points]
    }

    pub fn point(&self, index: usize) -> Vec3 {
        self.check();
        if index >= self.points.len() {
            panic!("Winding point {index} outside allocation");
        }
        self.points[index]
    }

    pub fn set_num_points(&mut self, value: usize) {
        if value > self.points.len() {
            panic!("Winding count outside allocation");
        }
        self.num_points = value;
    }

    pub fn set_point(&mut self, index: usize, point: Vec3) {
        self.check();
        if index >= self.points.len() {
            panic!("Winding point {index} outside allocation");
        }
        self.points[index] = point;
    }

    pub fn append(&mut self, point: Vec3) {
        let index = self.num_points;
        self.set_point(index, point);
        self.set_num_points(index + 1);
    }

    pub fn mark_freed(&mut self) {
        if self.freed {
            panic!("FreeWinding: freed a freed winding");
        }
        self.freed = true;
    }
}

/// `CollisionWindingLibrary` in `q3/polylib.ts`.
#[derive(Default)]
pub struct CollisionWindingLibrary {
    pub c_active_windings: i32,
    pub c_peak_windings: i32,
    pub c_winding_allocs: i32,
    pub c_winding_points: i32,
    pub c_removed: i32,
}

impl CollisionWindingLibrary {
    pub fn alloc(&mut self, points: usize) -> CollisionWinding {
        self.c_winding_allocs = self.c_winding_allocs.wrapping_add(1);
        self.c_winding_points = self.c_winding_points.wrapping_add(points as i32);
        self.c_active_windings = self.c_active_windings.wrapping_add(1);
        if self.c_active_windings > self.c_peak_windings {
            self.c_peak_windings = self.c_active_windings;
        }
        if points as i64 > ((0x7fff_ffffi64 - 4) / 12) {
            panic!("Invalid winding allocation size");
        }
        CollisionWinding::new(points)
    }

    pub fn free(&mut self, winding: &mut CollisionWinding) {
        winding.mark_freed();
        self.c_active_windings = self.c_active_windings.wrapping_sub(1);
    }

    pub fn copy(&mut self, winding: &CollisionWinding) -> CollisionWinding {
        let mut copy = self.alloc(winding.num_points());
        for (i, point) in winding.points().iter().enumerate() {
            copy.set_point(i, *point);
        }
        copy.set_num_points(winding.num_points());
        copy
    }

    pub fn reverse(&mut self, winding: &CollisionWinding) -> CollisionWinding {
        let mut copy = self.alloc(winding.num_points());
        for i in (0..winding.num_points()).rev() {
            copy.append(winding.point(i));
        }
        copy
    }

    pub fn remove_colinear_points(&mut self, winding: &mut CollisionWinding) {
        let points = winding.points().to_vec();
        let count = points.len();
        let mut kept: Vec<Vec3> = Vec::new();
        for i in 0..count {
            let p = points[i];
            let a = normalize(sub(points[(i + 1) % count], p));
            let b = normalize(sub(p, points[(i + count - 1) % count]));
            if dot(a, b) < 0.999 {
                kept.push(p);
            }
        }
        if kept.len() == count {
            return;
        }
        self.c_removed = self.c_removed.wrapping_add((count - kept.len()) as i32);
        winding.set_num_points(kept.len());
        for (i, point) in kept.iter().enumerate() {
            winding.set_point(i, *point);
        }
    }

    pub fn plane(&self, winding: &CollisionWinding) -> Plane {
        let p = winding.point(0);
        let normal = normalize(cross(sub(winding.point(2), p), sub(winding.point(1), p)));
        Plane {
            normal,
            distance: f32r(dot(p, normal)) as f32,
        }
    }

    pub fn area(&self, winding: &CollisionWinding) -> f64 {
        let mut total = 0.0f64;
        for i in 2..winding.num_points() {
            let c = cross(
                sub(winding.point(i - 1), winding.point(0)),
                sub(winding.point(i), winding.point(0)),
            );
            total = f32r(total + 0.5 * dot(c, c).sqrt());
        }
        total
    }

    pub fn bounds(&self, winding: &CollisionWinding) -> Bounds {
        winding_bounds(winding.points())
    }

    pub fn center(&self, winding: &CollisionWinding) -> Vec3 {
        let mut sum = vec3(0.0, 0.0, 0.0);
        for point in winding.points() {
            sum = add(*point, sum);
        }
        scale(sum, f32r(1.0 / winding.num_points() as f64))
    }

    pub fn base_for_plane(&mut self, plane: &Plane) -> CollisionWinding {
        let n = plane.normal;
        let mut maximum = -MAX_MAP_BOUNDS;
        let mut major = -1i32;
        for (axis, component) in [n.x, n.y, n.z].iter().enumerate() {
            let magnitude = (*component as f64).abs();
            if magnitude > maximum {
                maximum = magnitude;
                major = axis as i32;
            }
        }
        if major == -1 {
            panic!("BaseWindingForPlane: no axis found");
        }
        let initial = if major == 2 {
            vec3(1.0, 0.0, 0.0)
        } else {
            vec3(0.0, 0.0, 1.0)
        };
        let projected = dot(initial, n);
        let up = normalize(v3(
            initial.x as f64 - projected * n.x as f64,
            initial.y as f64 - projected * n.y as f64,
            initial.z as f64 - projected * n.z as f64,
        ));
        // Preserve the retained i386 x87 spill and extended reciprocal profile.
        let right = v3(
            (f32r(up.y as f64 * n.z as f64) - up.z as f64 * n.y as f64) * 65535.0,
            (up.z as f64 * n.x as f64 - up.x as f64 * n.z as f64) * 65535.0,
            (up.x as f64 * n.y as f64 - up.y as f64 * n.x as f64) * 65535.0,
        );
        let vertical = scale(up, 65535.0);
        let origin = scale(n, plane.distance as f64);
        let mut result = self.alloc(4);
        for point in [
            v3(
                origin.x as f64 - right.x as f64 + vertical.x as f64,
                origin.y as f64 - right.y as f64 + vertical.y as f64,
                origin.z as f64 - right.z as f64 + vertical.z as f64,
            ),
            v3(
                origin.x as f64 + right.x as f64 + vertical.x as f64,
                origin.y as f64 + right.y as f64 + vertical.y as f64,
                origin.z as f64 + right.z as f64 + vertical.z as f64,
            ),
            v3(
                origin.x as f64 + right.x as f64 - vertical.x as f64,
                origin.y as f64 + right.y as f64 - vertical.y as f64,
                origin.z as f64 + right.z as f64 - vertical.z as f64,
            ),
            v3(
                origin.x as f64 - right.x as f64 - vertical.x as f64,
                origin.y as f64 - right.y as f64 - vertical.y as f64,
                origin.z as f64 - right.z as f64 - vertical.z as f64,
            ),
        ] {
            result.append(point);
        }
        result
    }

    pub fn clip(
        &mut self,
        winding: &CollisionWinding,
        plane: &Plane,
        epsilon: f64,
    ) -> (Option<CollisionWinding>, Option<CollisionWinding>) {
        let points = winding.points().to_vec();
        let distances: Vec<f64> = points
            .iter()
            .map(|p| f32r(dot(*p, plane.normal) - plane.distance as f64))
            .collect();
        if !distances.iter().any(|d| *d > epsilon) {
            return (None, Some(self.copy(winding)));
        }
        if !distances.iter().any(|d| *d < -epsilon) {
            return (Some(self.copy(winding)), None);
        }
        let mut front = self.alloc(points.len() + 4);
        let mut back = self.alloc(points.len() + 4);
        self.split(
            &points,
            &distances,
            plane,
            epsilon,
            &mut front,
            Some(&mut back),
        );
        self.check_clip_counts(&front, Some(&back));
        (Some(front), Some(back))
    }

    pub fn chop_in_place(
        &mut self,
        mut winding: CollisionWinding,
        plane: &Plane,
        epsilon: f64,
    ) -> Option<CollisionWinding> {
        let points = winding.points().to_vec();
        let distances: Vec<f64> = points
            .iter()
            .map(|p| f32r(dot(*p, plane.normal) - plane.distance as f64))
            .collect();
        if !distances.iter().any(|d| *d > epsilon) {
            self.free(&mut winding);
            return None;
        }
        if !distances.iter().any(|d| *d < -epsilon) {
            return Some(winding);
        }
        let mut front = self.alloc(points.len() + 4);
        self.split(&points, &distances, plane, epsilon, &mut front, None);
        self.check_clip_counts(&front, None);
        self.free(&mut winding);
        Some(front)
    }

    fn split(
        &mut self,
        points: &[Vec3],
        distances: &[f64],
        plane: &Plane,
        epsilon: f64,
        front: &mut CollisionWinding,
        back: Option<&mut CollisionWinding>,
    ) {
        let mut back = back;
        let count = points.len();
        for i in 0..count {
            let p = at(points, i);
            let d1 = distances[i];
            let next = (i + 1) % count;
            let d2 = distances[next];
            let side1 = if d1 > epsilon {
                WindingSide::Front
            } else if d1 < -epsilon {
                WindingSide::Back
            } else {
                WindingSide::On
            };
            let side2 = if d2 > epsilon {
                WindingSide::Front
            } else if d2 < -epsilon {
                WindingSide::Back
            } else {
                WindingSide::On
            };
            if side1 == WindingSide::On {
                front.append(*p);
                if let Some(back) = back.as_mut() {
                    back.append(*p);
                }
                continue;
            }
            if side1 == WindingSide::Front {
                front.append(*p);
            } else if let Some(back) = back.as_mut() {
                back.append(*p);
            }
            if side2 == WindingSide::On || side1 == side2 {
                continue;
            }
            let q = at(points, next);
            let fraction = d1 / (d1 - d2);
            let n = plane.normal;
            let mid = v3(
                if n.x == 1.0 {
                    plane.distance as f64
                } else if n.x == -1.0 {
                    -plane.distance as f64
                } else {
                    p.x as f64 + fraction * (q.x as f64 - p.x as f64)
                },
                if n.y == 1.0 {
                    plane.distance as f64
                } else if n.y == -1.0 {
                    -plane.distance as f64
                } else {
                    p.y as f64 + fraction * (q.y as f64 - p.y as f64)
                },
                if n.z == 1.0 {
                    plane.distance as f64
                } else if n.z == -1.0 {
                    -plane.distance as f64
                } else {
                    p.z as f64 + fraction * (q.z as f64 - p.z as f64)
                },
            );
            front.append(mid);
            if let Some(back) = back.as_mut() {
                back.append(mid);
            }
        }
    }

    fn check_clip_counts(&self, front: &CollisionWinding, back: Option<&CollisionWinding>) {
        if front.num_points() > front.points.len()
            || back.is_some_and(|back| back.num_points() > back.points.len())
        {
            panic!("ClipWinding: points exceeded estimate");
        }
        if front.num_points() > 64 || back.is_some_and(|back| back.num_points() > 64) {
            panic!("ClipWinding: MAX_POINTS_ON_WINDING");
        }
    }

    pub fn chop(
        &mut self,
        winding: &mut CollisionWinding,
        plane: &Plane,
    ) -> Option<CollisionWinding> {
        let (front, back) = self.clip(winding, plane, ON_EPSILON);
        self.free(winding);
        if let Some(mut back) = back {
            self.free(&mut back);
        }
        front
    }

    pub fn on_plane_side(&self, winding: &CollisionWinding, plane: &Plane) -> WindingSide {
        let mut front = false;
        let mut back = false;
        for p in winding.points() {
            let d = f32r(dot(*p, plane.normal) - plane.distance as f64);
            if d < -ON_EPSILON {
                if front {
                    return WindingSide::Cross;
                }
                back = true;
                continue;
            }
            if d > ON_EPSILON {
                if back {
                    return WindingSide::Cross;
                }
                front = true;
            }
        }
        if back {
            WindingSide::Back
        } else if front {
            WindingSide::Front
        } else {
            WindingSide::On
        }
    }

    pub fn check(&self, winding: &CollisionWinding) {
        if winding.num_points() < 3 {
            panic!("CheckWinding: {} points", winding.num_points());
        }
        let area = self.area(winding);
        if area < 1.0 {
            panic!("CheckWinding: {} area", fixed(area as f32, 6));
        }
        let face = self.plane(winding);
        let points = winding.points().to_vec();
        for (i, p) in points.iter().enumerate() {
            for value in [p.x, p.y, p.z] {
                if (value as f64) > MAX_MAP_BOUNDS || (value as f64) < -MAX_MAP_BOUNDS {
                    panic!("CheckFace: BUGUS_RANGE: {}", fixed(value, 6));
                }
            }
            let distance = f32r(dot(*p, face.normal) - face.distance as f64);
            if distance < -ON_EPSILON || distance > ON_EPSILON {
                panic!("CheckWinding: point off plane");
            }
            let dir = sub(points[(i + 1) % points.len()], *p);
            if dot(dir, dir).sqrt() < ON_EPSILON {
                panic!("CheckWinding: degenerate edge");
            }
            let edge_normal = normalize(cross(face.normal, dir));
            let edge_distance = f32r(f32r(dot(*p, edge_normal)) + ON_EPSILON);
            for (j, q) in points.iter().enumerate() {
                if j != i && f32r(dot(*q, edge_normal)) > edge_distance {
                    panic!("CheckWinding: non-convex");
                }
            }
        }
    }

    pub fn add_to_convex_hull(
        &mut self,
        winding: &CollisionWinding,
        mut hull: Option<CollisionWinding>,
        normal: Vec3,
    ) -> CollisionWinding {
        let Some(mut hull) = hull.take() else {
            return self.copy(winding);
        };
        let mut points = hull.points().to_vec();
        for p in winding.points() {
            let directions = points
                .iter()
                .enumerate()
                .map(|(j, q)| cross(normal, normalize(sub(points[(j + 1) % points.len()], *q))))
                .collect::<Vec<_>>();
            let distances = points
                .iter()
                .enumerate()
                .map(|(j, q)| f32r(dot(sub(*p, *q), directions[j])))
                .collect::<Vec<_>>();
            if !distances.iter().any(|d| *d >= ON_EPSILON) {
                continue;
            }
            let sides = distances
                .iter()
                .map(|d| *d >= -ON_EPSILON)
                .collect::<Vec<_>>();
            let transition: Option<usize> =
                (0..sides.len()).find(|j| !sides[*j] && sides[(j + 1) % sides.len()]);
            let Some(transition) = transition else {
                continue;
            };
            let mut next: Vec<Vec3> = vec![*p];
            let start = (transition + 1) % points.len();
            for k in 0..points.len() {
                if sides[(start + k) % points.len()] && sides[(start + k + 1) % points.len()] {
                    continue;
                }
                next.push(points[(start + k + 1) % points.len()]);
            }
            if next.len() > 128 {
                panic!("Winding convex hull exceeds MAX_HULL_POINTS");
            }
            points = next;
        }
        self.free(&mut hull);
        let mut result = self.alloc(points.len());
        for p in &points {
            result.append(*p);
        }
        result
    }
}

/// `windingBounds` in `polylib.ts`.
#[allow(clippy::too_many_arguments)]
pub fn winding_bounds(points: &[Vec3]) -> Bounds {
    let mut min = v3(MAX_MAP_BOUNDS, MAX_MAP_BOUNDS, MAX_MAP_BOUNDS);
    let mut max = v3(-MAX_MAP_BOUNDS, -MAX_MAP_BOUNDS, -MAX_MAP_BOUNDS);
    for p in points {
        min = vec3(
            if p.x < min.x { p.x } else { min.x },
            if p.y < min.y { p.y } else { min.y },
            if p.z < min.z { p.z } else { min.z },
        );
        max = vec3(
            if p.x > max.x { p.x } else { max.x },
            if p.y > max.y { p.y } else { max.y },
            if p.z > max.z { p.z } else { max.z },
        );
    }
    Bounds { min, max }
}

#[cfg(test)]
mod tests {
    use super::*;
    use q3poly_goldens;

    fn square(lib: &mut CollisionWindingLibrary) -> CollisionWinding {
        let mut w = lib.alloc(4);
        w.set_point(0, vec3(0.0, 0.0, 0.0));
        w.set_point(1, vec3(10.0, 0.0, 0.0));
        w.set_point(2, vec3(10.0, 10.0, 0.0));
        w.set_point(3, vec3(0.0, 10.0, 0.0));
        w.set_num_points(4);
        w
    }

    fn tuples(points: &[Vec3]) -> Vec<(f32, f32, f32)> {
        points.iter().map(|p| (p.x, p.y, p.z)).collect()
    }

    #[test]
    fn polylib_matches_oracle() {
        let mut lib = CollisionWindingLibrary::default();
        // Oracle winding block (alloc 4, reverse), in /tmp/q3poly_golden.ts order.
        let w = square(&mut lib);
        assert_eq!(w.num_points(), 4);
        assert_eq!(lib.area(&w) as f32, q3poly_goldens::WINDING_AREA);
        assert_eq!(
            (lib.center(&w).x, lib.center(&w).y, lib.center(&w).z),
            q3poly_goldens::WINDING_CENTER
        );
        let mut r = lib.reverse(&w);
        assert_eq!(
            (r.point(0).x, r.point(0).y, r.point(0).z),
            q3poly_goldens::WINDING_REVERSE_FIRST
        );
        assert_eq!(r.num_points(), 4);
        let b = lib.bounds(&r);
        assert_eq!(
            (b.min.x, b.min.y, b.min.z),
            q3poly_goldens::WINDING_BOUNDS_MIN
        );
        assert_eq!(
            (b.max.x, b.max.y, b.max.z),
            q3poly_goldens::WINDING_BOUNDS_MAX
        );
        lib.check(&w);
        lib.free(&mut r);
        let mut w = w;
        lib.free(&mut w);

        let mut w = lib.alloc(6);
        for (i, p) in [
            (0.0, 0.0, 0.0),
            (5.0, 0.0, 0.0),
            (10.0, 0.0, 0.0),
            (10.0, 10.0, 0.0),
            (10.0, 20.0, 0.0),
            (0.0, 10.0, 0.0),
        ]
        .iter()
        .enumerate()
        {
            w.set_point(i, vec3(p.0, p.1, p.2));
        }
        w.set_num_points(6);
        lib.remove_colinear_points(&mut w);
        assert_eq!(tuples(w.points()), q3poly_goldens::COLINEAR_POINTS.to_vec());
        assert_eq!(lib.c_removed, q3poly_goldens::COLINEAR_REMOVED);
        lib.free(&mut w);

        let w = square(&mut lib);
        let plane = Plane {
            normal: vec3(1.0, 0.0, 0.0),
            distance: 5.0,
        };
        let (front, back) = lib.clip(&w, &plane, ON_EPSILON);
        let mut front = front.unwrap();
        let mut back = back.unwrap();
        assert_eq!(
            tuples(front.points()),
            q3poly_goldens::CLIP_FRONT.unwrap().to_vec()
        );
        assert_eq!(
            tuples(back.points()),
            q3poly_goldens::CLIP_BACK.unwrap().to_vec()
        );
        assert_eq!(
            lib.on_plane_side(&w, &plane) as u8,
            q3poly_goldens::CLIP_SIDE
        );
        lib.free(&mut front);
        lib.free(&mut back);
        let mut w = w;
        let chopped = lib.chop(&mut w, &plane).unwrap();
        assert_eq!(
            tuples(chopped.points()),
            q3poly_goldens::CHOP_FRONT.unwrap().to_vec()
        );
        let mut chopped = chopped;
        lib.free(&mut chopped);

        let w = lib.base_for_plane(&Plane {
            normal: vec3(0.0, 0.0, 1.0),
            distance: 3.0,
        });
        assert_eq!(tuples(w.points()), q3poly_goldens::BASE_POINTS.to_vec());
        let b = winding_bounds(w.points());
        assert_eq!((b.min.x, b.min.y, b.min.z), q3poly_goldens::BASE_BOUNDS_MIN);
        assert_eq!((b.max.x, b.max.y, b.max.z), q3poly_goldens::BASE_BOUNDS_MAX);
        let mut w = w;
        lib.free(&mut w);
        assert_eq!(lib.c_winding_allocs, q3poly_goldens::COUNTER_ALLOCS);
        assert_eq!(lib.c_winding_points, q3poly_goldens::COUNTER_POINTS);
        assert_eq!(lib.c_active_windings, q3poly_goldens::COUNTER_ACTIVE);
    }
}
