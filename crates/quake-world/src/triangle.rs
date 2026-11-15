// SPDX-License-Identifier: GPL-2.0-or-later
//! Triangle collision (Moller-Trumbore).
//! Port of triangle tracing in MD2/MDL/MD3 model collision.

use quake_contracts::math::Vec3;
use quake_core::math::{cross3, dot3};

#[derive(Clone, Debug, PartialEq)]
pub struct Triangle {
    pub a: Vec3,
    pub b: Vec3,
    pub c: Vec3,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TriangleHit {
    pub fraction: f32,
    pub point: Vec3,
    pub u: f32,
    pub v: f32,
    pub front: bool,
}

/// Ray vs triangle. Returns None when the ray is parallel or misses.
pub fn trace_triangle(ray_origin: Vec3, ray_dir: Vec3, triangle: &Triangle) -> Option<TriangleHit> {
    let edge1 = Vec3 {
        x: triangle.b.x - triangle.a.x,
        y: triangle.b.y - triangle.a.y,
        z: triangle.b.z - triangle.a.z,
    };
    let edge2 = Vec3 {
        x: triangle.c.x - triangle.a.x,
        y: triangle.c.y - triangle.a.y,
        z: triangle.c.z - triangle.a.z,
    };
    let h = cross3(ray_dir, edge2);
    let det = dot3(edge1, h);
    if det.abs() < 1e-8 {
        return None;
    }
    let inv_det = 1.0 / det;
    let s = Vec3 {
        x: ray_origin.x - triangle.a.x,
        y: ray_origin.y - triangle.a.y,
        z: ray_origin.z - triangle.a.z,
    };
    let u = inv_det * dot3(s, h);
    if !(0.0..=1.0).contains(&u) {
        return None;
    }
    let q = cross3(s, edge1);
    let v = inv_det * dot3(ray_dir, q);
    if v < 0.0 || u + v > 1.0 {
        return None;
    }
    let t = inv_det * dot3(edge2, q);
    if t < 0.0 {
        return None;
    }
    let point = Vec3 {
        x: ray_origin.x + ray_dir.x * t,
        y: ray_origin.y + ray_dir.y * t,
        z: ray_origin.z + ray_dir.z * t,
    };
    Some(TriangleHit {
        fraction: t,
        point,
        u,
        v,
        front: det > 0.0,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use quake_contracts::math::vec3;

    #[test]
    fn hits_front_face() {
        let triangle = Triangle {
            a: vec3(0.0, 0.0, 0.0),
            b: vec3(10.0, 0.0, 0.0),
            c: vec3(0.0, 10.0, 0.0),
        };
        let hit = trace_triangle(vec3(1.0, 1.0, 10.0), vec3(0.0, 0.0, -1.0), &triangle).unwrap();
        assert!((hit.fraction - 10.0).abs() < 0.001);
        assert!(hit.front);
    }

    #[test]
    fn misses_outside() {
        let triangle = Triangle {
            a: vec3(0.0, 0.0, 0.0),
            b: vec3(10.0, 0.0, 0.0),
            c: vec3(0.0, 10.0, 0.0),
        };
        assert!(trace_triangle(vec3(20.0, 20.0, 10.0), vec3(0.0, 0.0, -1.0), &triangle).is_none());
    }
}
