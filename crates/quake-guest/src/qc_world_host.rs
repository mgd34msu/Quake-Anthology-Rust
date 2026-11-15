// SPDX-License-Identifier: GPL-2.0-or-later
//! QC world host.
//! Port of `qcLinkBounds` from
//! `src/compat/qc/world-host.ts`.

use quake_contracts::math::Vec3;

/// Link bounds: items pad xy by 15, others by 1 (z by 1).
pub fn qc_link_bounds(
    origin: Vec3,
    min: Vec3,
    max: Vec3,
    flags: i32,
) -> (Vec3, Vec3) {
    let flags = flags as i64;
    let item = flags & 256 != 0;
    let (xy, z): (f64, f64) = if item { (15.0, 0.0) } else { (1.0, 1.0) };
    let low = |o: f64, b: f64, pad: f64| o + b - pad;
    let high = |o: f64, b: f64, pad: f64| o + b + pad;
    (
        Vec3 {
            x: low(origin.x as f64, min.x as f64, xy) as f32,
            y: low(origin.y as f64, min.y as f64, xy) as f32,
            z: low(origin.z as f64, min.z as f64, z) as f32,
        },
        Vec3 {
            x: high(origin.x as f64, max.x as f64, xy) as f32,
            y: high(origin.y as f64, max.y as f64, xy) as f32,
            z: high(origin.z as f64, max.z as f64, z) as f32,
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn link_padding() {
        let origin = Vec3 { x: 10.0, y: 20.0, z: 30.0 };
        let min = Vec3 { x: -8.0, y: -8.0, z: -8.0 };
        let max = Vec3 { x: 8.0, y: 8.0, z: 8.0 };
        let (lo, hi) = qc_link_bounds(origin, min, max, 0);
        assert_eq!(lo.x, 1.0);
        assert_eq!(hi.x, 19.0);
        let (item_lo, item_hi) = qc_link_bounds(origin, min, max, 256);
        assert_eq!(item_lo.x, -13.0);
        assert_eq!(item_hi.x, 33.0);
        assert_eq!(item_lo.z, 22.0);
    }
}
