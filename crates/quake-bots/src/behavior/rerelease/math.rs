// SPDX-License-Identifier: GPL-2.0-or-later
//! Rerelease angle math. Port of `bots/behavior/rerelease/math.ts`
//! (pure "bot" angle rules; vector ops delegate to engine math).

pub const RAD_TO_DEG: f64 = 57.29577951308232;

pub fn angle_mod(a: f64) -> f64 {
    ((a % 360.0) + 360.0) % 360.0
}

pub fn angle_delta(from: f64, to: f64) -> f64 {
    let mut d = angle_mod(to - from);
    if d > 180.0 {
        d -= 360.0;
    }
    d
}

pub fn clamp(v: f64, lo: f64, hi: f64) -> f64 {
    if v < lo {
        return lo;
    }
    if v > hi {
        return hi;
    }
    v
}

pub fn vector_to_angles(x: f64, y: f64, z: f64) -> (f64, f64) {
    if x == 0.0 && y == 0.0 {
        return (if z > 0.0 { -90.0 } else { 90.0 }, 0.0);
    }
    let yaw = ((y.atan2(x) * RAD_TO_DEG) % 360.0 + 360.0) % 360.0;
    let forward = (x * x + y * y).sqrt();
    (-z.atan2(forward) * RAD_TO_DEG, yaw)
}

pub struct AngleVectors {
    pub forward: (f64, f64, f64),
    pub right: (f64, f64, f64),
    pub up: (f64, f64, f64),
}

pub fn angle_vectors(pitch: f64, yaw: f64, roll: f64) -> AngleVectors {
    let deg = std::f64::consts::PI / 180.0;
    let (sy, cy) = (yaw * deg).sin_cos();
    let (sp, cp) = (pitch * deg).sin_cos();
    let (sr, cr) = (roll * deg).sin_cos();
    AngleVectors {
        forward: (cp * cy, cp * sy, -sp),
        right: (-sr * sp * cy + cr * sy, -sr * sp * sy - cr * cy, -sr * cp),
        up: (cr * sp * cy + sr * sy, cr * sp * sy - sr * cy, cr * cp),
    }
}

fn normalize3(x: f64, y: f64, z: f64) -> (f64, f64, f64) {
    let len = (x * x + y * y + z * z).sqrt();
    if len == 0.0 {
        (0.0, 0.0, 0.0)
    } else {
        (x / len, y / len, z / len)
    }
}

pub fn angle_between(pitch: f64, yaw: f64, dir: (f64, f64, f64)) -> f64 {
    let vectors = angle_vectors(pitch, yaw, 0.0);
    let d = normalize3(dir.0, dir.1, dir.2);
    let f = vectors.forward;
    let dot = clamp(f.0 * d.0 + f.1 * d.1 + f.2 * d.2, -1.0, 1.0);
    dot.acos() * RAD_TO_DEG
}

#[cfg(test)]
mod tests;

pub fn bvec_distance(a: (f64, f64, f64), b: (f64, f64, f64)) -> f64 {
    let dx = a.0 - b.0;
    let dy = a.1 - b.1;
    let dz = a.2 - b.2;
    (dx * dx + dy * dy + dz * dz).sqrt()
}

pub fn bvec_distance_2d(a: (f64, f64, f64), b: (f64, f64, f64)) -> f64 {
    let dx = a.0 - b.0;
    let dy = a.1 - b.1;
    (dx * dx + dy * dy).sqrt()
}
