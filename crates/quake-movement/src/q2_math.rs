// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 movement math.
//! Port of `src/movement/q2/math.ts` (`createMovementMath`,
//! `buildMovementMath`): numeric-profile-rounded vector and angle
//! helpers shared by the classic and rerelease drivers

use quake_contracts::numeric::NumericOperations;

/// Edition selector for the angle radians constant.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edition {
    Classic,
    Rerelease,
}

/// Movement math over a numeric profile.
pub struct MovementMath<'a> {
    pub n: &'a dyn NumericOperations,
    edition: Edition,
}

impl<'a> MovementMath<'a> {
    pub fn new(n: &'a dyn NumericOperations, edition: Edition) -> Self {
        Self { n, edition }
    }

    fn scalar(&self, value: f64) -> f64 {
        match self.n.profile().arithmetic {
            quake_contracts::numeric::ArithmeticProfile::DonorBinary64 { .. } => value,
            _ => self.n.store(value),
        }
    }

    pub fn vec3(&self, x: f64, y: f64, z: f64) -> [f64; 3] {
        [self.n.store(x), self.n.store(y), self.n.store(z)]
    }

    pub fn dot(&self, a: [f64; 3], b: [f64; 3]) -> f64 {
        self.n.add(self.n.add(self.n.multiply(a[0], b[0]), self.n.multiply(a[1], b[1])), self.n.multiply(a[2], b[2]))
    }

    pub fn copy(&self, a: [f64; 3]) -> [f64; 3] {
        [self.n.store(a[0]), self.n.store(a[1]), self.n.store(a[2])]
    }

    pub fn clear(&self, a: &mut [f64; 3]) {
        a[0] = 0.0;
        a[1] = 0.0;
        a[2] = 0.0;
    }

    pub fn ma(&self, a: [f64; 3], scale: f64, b: [f64; 3]) -> [f64; 3] {
        [
            self.n.store(self.n.add(a[0], self.n.multiply(scale, b[0]))),
            self.n.store(self.n.add(a[1], self.n.multiply(scale, b[1]))),
            self.n.store(self.n.add(a[2], self.n.multiply(scale, b[2]))),
        ]
    }

    pub fn scale(&self, a: [f64; 3], scale: f64) -> [f64; 3] {
        [
            self.n.store(self.n.multiply(a[0], scale)),
            self.n.store(self.n.multiply(a[1], scale)),
            self.n.store(self.n.multiply(a[2], scale)),
        ]
    }

    pub fn length(&self, a: [f64; 3]) -> f64 {
        self.n.square_root(self.dot(a, a))
    }

    /// Normalize in place; returns the length.
    pub fn normalize(&self, a: &mut [f64; 3]) -> f64 {
        let length = self.length(*a);
        if length != 0.0 {
            *a = self.scale(*a, self.n.divide(1.0, length));
        }
        length
    }

    pub fn cross(&self, a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
        self.copy([
            self.n.subtract(self.n.multiply(a[1], b[2]), self.n.multiply(a[2], b[1])),
            self.n.subtract(self.n.multiply(a[2], b[0]), self.n.multiply(a[0], b[2])),
            self.n.subtract(self.n.multiply(a[0], b[1]), self.n.multiply(a[1], b[0])),
        ])
    }

    /// Angle vectors with the edition radians constant.
    pub fn angle_vectors(&self, angles: [f64; 3]) -> ([f64; 3], [f64; 3], [f64; 3]) {
        let radians = match self.edition {
            Edition::Classic => std::f64::consts::PI * 2.0 / 360.0,
            Edition::Rerelease => self.n.divide(self.n.multiply(self.n.store(std::f64::consts::PI), 2.0), 360.0),
        };
        let yaw = self.scalar(angles[1] * radians);
        let pitch = self.scalar(angles[0] * radians);
        let roll = self.scalar(angles[2] * radians);
        let (sy, cy) = (yaw.sin(), yaw.cos());
        let (sp, cp) = (pitch.sin(), pitch.cos());
        let (sr, cr) = (roll.sin(), roll.cos());
        let forward = [
            self.n.store(self.n.multiply(cp, cy)),
            self.n.store(self.n.multiply(cp, sy)),
            self.n.store(-sp),
        ];
        let right = [
            self.n.store(self.n.add(self.n.multiply(self.n.multiply(-sr, sp), cy), self.n.multiply(cr, sy))),
            self.n.store(self.n.subtract(self.n.multiply(self.n.multiply(-sr, sp), sy), self.n.multiply(cr, cy))),
            self.n.store(self.n.multiply(-sr, cp)),
        ];
        let up = [
            self.n.store(self.n.add(self.n.multiply(self.n.multiply(cr, sp), cy), self.n.multiply(sr, sy))),
            self.n.store(self.n.subtract(self.n.multiply(self.n.multiply(cr, sp), sy), self.n.multiply(sr, cy))),
            self.n.store(self.n.multiply(cr, cp)),
        ];
        (forward, right, up)
    }

    pub fn add(&self, a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
        self.vec3(self.n.add(a[0], b[0]), self.n.add(a[1], b[1]), self.n.add(a[2], b[2]))
    }

    pub fn sub(&self, a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
        self.vec3(self.n.subtract(a[0], b[0]), self.n.subtract(a[1], b[1]), self.n.subtract(a[2], b[2]))
    }

    pub fn muls(&self, a: [f64; 3], b: f64) -> [f64; 3] {
        self.vec3(self.n.multiply(a[0], b), self.n.multiply(a[1], b), self.n.multiply(a[2], b))
    }

    pub fn add_eq(&self, a: &mut [f64; 3], b: [f64; 3]) {
        for i in 0..3 {
            a[i] = self.n.store(self.n.add(a[i], b[i]));
        }
    }

    pub fn mul_eq(&self, a: &mut [f64; 3], scale: f64) {
        *a = self.scale(*a, scale);
    }

    pub fn length_squared(&self, a: [f64; 3]) -> f64 {
        self.dot(a, a)
    }

    /// `SlideClipVelocity`: clip with the 0.1 zeroes.
    pub fn slide_clip_velocity(&self, a: [f64; 3], normal: [f64; 3], overbounce: f64) -> [f64; 3] {
        let backoff = self.n.multiply(self.dot(a, normal), self.scalar(overbounce));
        let mut out = [0.0; 3];
        for i in 0..3 {
            out[i] = self.n.subtract(a[i], self.n.multiply(normal[i], backoff));
            if out[i] > -self.scalar(0.1) && out[i] < self.scalar(0.1) {
                out[i] = 0.0;
            }
        }
        out
    }

    /// `G_AddBlend`: source screen-blend accumulation.
    pub fn add_blend(&self, r: f64, g: f64, b: f64, a: f64, blend: &mut [f64; 4]) {
        if a <= 0.0 {
            return;
        }
        let alpha = self.n.add(blend[3], self.n.multiply(self.n.subtract(1.0, blend[3]), a));
        let fraction = self.n.divide(blend[3], alpha);
        blend[0] = self.n.add(self.n.multiply(blend[0], fraction), self.n.multiply(r, self.n.subtract(1.0, fraction)));
        blend[1] = self.n.add(self.n.multiply(blend[1], fraction), self.n.multiply(g, self.n.subtract(1.0, fraction)));
        blend[2] = self.n.add(self.n.multiply(blend[2], fraction), self.n.multiply(b, self.n.subtract(1.0, fraction)));
        blend[3] = alpha;
    }

    /// `SHORT2ANGLE`.
    pub fn short2angle(&self, value: f64) -> f64 {
        self.n.multiply(value, 360.0 / 65536.0)
    }

    /// Scalar `n.store`.
    pub fn scalar_store(&self, value: f64) -> f64 {
        self.n.store(value)
    }

    /// Scalar `n.multiply`.
    pub fn scalar_multiply(&self, left: f64, right: f64) -> f64 {
        self.n.multiply(left, right)
    }

    /// Scalar `n.divide`.
    pub fn scalar_divide(&self, left: f64, right: f64) -> f64 {
        self.n.divide(left, right)
    }

    /// Scalar `n.add`.
    pub fn scalar_add(&self, left: f64, right: f64) -> f64 {
        self.n.add(left, right)
    }

    /// Scalar `n.subtract`.
    pub fn scalar_subtract(&self, left: f64, right: f64) -> f64 {
        self.n.subtract(left, right)
    }

    /// Scalar `n.squareRoot`.
    pub fn scalar_square_root(&self, value: f64) -> f64 {
        self.n.square_root(value)
    }

    pub fn clamp(&self, value: f64, min: f64, max: f64) -> f64 {
        value.min(max).max(min)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use quake_contracts::numeric::Binary64Numeric;

    #[test]
    fn math_helpers() {
        let numeric = Binary64Numeric;
        let math = MovementMath::new(&numeric, Edition::Classic);
        assert_eq!(math.dot([1.0, 0.0, 0.0], [1.0, 2.0, 3.0]), 1.0);
        assert_eq!(math.length([3.0, 4.0, 0.0]), 5.0);
        let (forward, _right, _up) = math.angle_vectors([0.0, 90.0, 0.0]);
        assert!(forward[0].abs() < 1e-12);
        assert_eq!(forward[1], 1.0);
        assert_eq!(math.short2angle(32768.0), 180.0);
        let slid = math.slide_clip_velocity([10.0, 0.0, 0.0], [1.0, 0.0, 0.0], 1.0);
        assert_eq!(slid, [0.0, 0.0, 0.0]);
    }
}
