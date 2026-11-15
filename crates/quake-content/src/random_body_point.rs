// SPDX-License-Identifier: GPL-2.0-or-later
//! Random body points.
//! Pure core of `randomBodyPoint` in
//! `src/content/q2/rerelease/monsters/boss.ts`: a uniform point
//! inside the entity body box. The boss think itself stays host-side.

/// Uniform point inside the origin+box. `random` yields [0, 1).
pub fn random_body_point(
    origin: (f64, f64, f64),
    min: (f64, f64, f64),
    max: (f64, f64, f64),
    random: &mut impl FnMut() -> f64,
) -> (f64, f64, f64) {
    (
        origin.0 + min.0 + random() * (max.0 - min.0),
        origin.1 + min.1 + random() * (max.1 - min.1),
        origin.2 + min.2 + random() * (max.2 - min.2),
    )
}

#[cfg(test)]
mod random_body_point_tests {
    use super::*;

    #[test]
    fn inside_box() {
        let mut fixed = [0.0, 0.5, 1.0].iter().copied();
        let mut next = || fixed.next().unwrap_or(0.0);
        let point = random_body_point((10.0, 20.0, 30.0), (-1.0, -2.0, -3.0), (1.0, 2.0, 3.0), &mut next);
        assert_eq!(point, (9.0, 20.0, 33.0));
    }
}
