// SPDX-License-Identifier: GPL-2.0-or-later
//! Monster placement offsets.
//! Pure grid kernel of `offsetsWithin` in
//! `src/app/bootstrap/simulation/monster-placement.ts`: grid points
//! within the radius, sorted by distance then y then x. The trace
//! walk that consumes them stays host-side.

/// Offsets within `radius` on the 4-unit grid, nearest first.
pub fn offsets_within(radius: f64) -> Vec<(i64, i64)> {
    let bound = (radius / 4.0).ceil() as i64;
    let mut offsets = Vec::new();
    for x in -bound..=bound {
        for y in -bound..=bound {
            if (x * x + y * y) * 16 <= (radius * radius) as i64 {
                offsets.push((x * 4, y * 4));
            }
        }
    }
    offsets.sort_by(|a, b| {
        (a.0 * a.0 + a.1 * a.1)
            .cmp(&(b.0 * b.0 + b.1 * b.1))
            .then(a.1.cmp(&b.1))
            .then(a.0.cmp(&b.0))
    });
    offsets
}

#[cfg(test)]
mod placement_offsets_tests {
    use super::*;

    #[test]
    fn grid() {
        let offsets = offsets_within(8.0);
        assert_eq!(offsets[0], (0, 0));
        assert!(offsets.len() > 3);
        // Sorted by radius, then y, then x.
        let mut sorted = offsets.clone();
        sorted.sort_by(|a, b| {
            (a.0 * a.0 + a.1 * a.1)
                .cmp(&(b.0 * b.0 + b.1 * b.1))
                .then(a.1.cmp(&b.1))
                .then(a.0.cmp(&b.0))
        });
        assert_eq!(offsets, sorted);
        // Every offset satisfies the radius bound.
        for (x, y) in &offsets {
            assert!(((x / 4) * (x / 4) + (y / 4) * (y / 4)) * 16 <= 64);
        }
    }
}
