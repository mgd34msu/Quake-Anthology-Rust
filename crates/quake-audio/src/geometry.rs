// SPDX-License-Identifier: GPL-2.0-or-later
//! Audio geometry obstruction.
//! Port of `src/audio/geometry.ts` (`geometryTransmission`).
//!
//! Clear paths retain source gain. A solid boundary transmits half
//! amplitude, halving again per 64 units of estimated thickness.

use quake_contracts::math::Vec3;

/// One trace hit.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AudioGeometryHit {
    pub fraction: f64,
    pub start_solid: bool,
    pub all_solid: bool,
}

/// `geometryTransmission`: gain multiplier for a sound path.
pub fn geometry_transmission<F>(start: Vec3, end: Vec3, trace: F) -> f64
where
    F: Fn(Vec3, Vec3) -> AudioGeometryHit,
{
    let dx = (end.x - start.x) as f64;
    let dy = (end.y - start.y) as f64;
    let dz = (end.z - start.z) as f64;
    let distance = (dx * dx + dy * dy + dz * dz).sqrt();
    if distance == 0.0 {
        return 1.0;
    }
    let forward = trace(start, end);
    if forward.fraction == 1.0 && !forward.start_solid && !forward.all_solid {
        return 1.0;
    }
    let reverse = trace(end, start);
    let thickness = if forward.all_solid || reverse.all_solid {
        distance
    } else {
        let forward_part = if forward.start_solid { 0.0 } else { forward.fraction };
        let reverse_part = if reverse.start_solid { 0.0 } else { reverse.fraction };
        (distance * (1.0 - forward_part - reverse_part)).max(0.0)
    };
    0.5_f64.powf(1.0 + thickness / 64.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn trace(fraction: f64, start_solid: bool, all_solid: bool) -> impl Fn(Vec3, Vec3) -> AudioGeometryHit {
        move |_, _| AudioGeometryHit {
            fraction,
            start_solid,
            all_solid,
        }
    }

    #[test]
    fn zero_distance_keeps_gain() {
        let point = Vec3 { x: 1.0, y: 2.0, z: 3.0 };
        assert_eq!(geometry_transmission(point, point, trace(1.0, false, false)), 1.0);
    }

    #[test]
    fn clear_path_keeps_gain() {
        let a = Vec3 { x: 0.0, y: 0.0, z: 0.0 };
        let b = Vec3 { x: 100.0, y: 0.0, z: 0.0 };
        assert_eq!(geometry_transmission(a, b, trace(1.0, false, false)), 1.0);
    }

    #[test]
    fn solid_halves_gain() {
        let a = Vec3 { x: 0.0, y: 0.0, z: 0.0 };
        let b = Vec3 { x: 64.0, y: 0.0, z: 0.0 };
        let gain = geometry_transmission(a, b, trace(1.0, false, true));
        assert_eq!(gain, 0.5_f64.powf(2.0));
    }

    #[test]
    fn partial_fraction_thins_attenuation() {
        let a = Vec3 { x: 0.0, y: 0.0, z: 0.0 };
        let b = Vec3 { x: 64.0, y: 0.0, z: 0.0 };
        let half = geometry_transmission(a, b, trace(0.5, false, false));
        let full = geometry_transmission(a, b, trace(1.0, true, false));
        assert!(half > full);
        assert!(half < 1.0);
    }
}
