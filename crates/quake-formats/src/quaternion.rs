// SPDX-License-Identifier: GPL-2.0-or-later
//! Quaternion arithmetic from q2repro common/math.c.
//! Port of `src/formats/q3-model/quaternion.ts`. The TS contracts are f64
//! fields with fround at output, so the API stages `Vec3f64`/`Vec4f64`
//! until the contract reconcile phase.

/// `Vec3` in TS `contracts/math.ts` staged as f64: the MD3/MD5
/// formats store binary32 values, padded to double exactly.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Vec3f64 {
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

/// `Vec4` in TS `contracts/math.ts` staged as f64.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Vec4f64 {
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub w: f64,
}

fn fround(value: f64) -> f64 {
    value as f32 as f64
}

/// `vec3` in `core/math.ts`.
fn vec3(x: f64, y: f64, z: f64) -> Vec3f64 {
    Vec3f64 {
        x: fround(x),
        y: fround(y),
        z: fround(z),
    }
}

/// `vec4` in `core/math.ts`.
fn vec4(x: f64, y: f64, z: f64, w: f64) -> Vec4f64 {
    Vec4f64 {
        x: fround(x),
        y: fround(y),
        z: fround(z),
        w: fround(w),
    }
}

/// `md5Quaternion` in `formats/q3-model/quaternion.ts`.
pub fn md5_quaternion(value: Vec3f64) -> Vec4f64 {
    let (x, y, z) = (value.x, value.y, value.z);
    let square = 1.0 - x * x - y * y - z * z;
    vec4(x, y, z, if square < 0.0 { 0.0 } else { -square.sqrt() })
}

/// `conjugateQuaternion` in `formats/q3-model/quaternion.ts`.
pub fn conjugate_quaternion(value: Vec4f64) -> Vec4f64 {
    vec4(-value.x, -value.y, -value.z, value.w)
}

/// `multiplyQuaternion` in `formats/q3-model/quaternion.ts`.
pub fn multiply_quaternion(a: Vec4f64, b: Vec4f64) -> Vec4f64 {
    let (ax, ay, az, aw) = (a.x, a.y, a.z, a.w);
    let (bx, by, bz, bw) = (b.x, b.y, b.z, b.w);
    vec4(
        ax * bw + aw * bx + ay * bz - az * by,
        ay * bw + aw * by + az * bx - ax * bz,
        az * bw + aw * bz + ax * by - ay * bx,
        aw * bw - ax * bx - ay * by - az * bz,
    )
}

/// `normalizeQuaternion` in `formats/q3-model/quaternion.ts`.
pub fn normalize_quaternion(value: Vec4f64) -> Vec4f64 {
    let (x, y, z, w) = (value.x, value.y, value.z, value.w);
    let length = (x * x + y * y + z * z + w * w).sqrt();
    if length == 0.0 {
        return value;
    }
    vec4(x / length, y / length, z / length, w / length)
}

/// `rotateQuaternion` in `formats/q3-model/quaternion.ts`.
pub fn rotate_quaternion(orientation: Vec4f64, position: Vec3f64) -> Vec3f64 {
    let product = multiply_quaternion(
        multiply_quaternion(
            orientation,
            Vec4f64 {
                x: position.x,
                y: position.y,
                z: position.z,
                w: 0.0,
            },
        ),
        conjugate_quaternion(orientation),
    );
    vec3(product.x, product.y, product.z)
}

/// q2repro's runtime Quat_ToAxis followed by VectorRotate.
pub type QuaternionRotationRows = [f64; 9];

/// `quaternionRotationRows` in `formats/q3-model/quaternion.ts`
/// (the same Quat_ToAxis coefficients, retained only by a skinning call).
pub fn quaternion_rotation_rows(q: &Vec4f64) -> QuaternionRotationRows {
    let (x, y, z, w) = (q.x, q.y, q.z, q.w);
    [
        (2.0 * (w * w + x * x) - 1.0),
        (2.0 * (x * y - w * z)),
        (2.0 * (x * z + w * y)),
        (2.0 * (x * y + w * z)),
        (2.0 * (w * w + y * y) - 1.0),
        (2.0 * (y * z - w * x)),
        (2.0 * (x * z - w * y)),
        (2.0 * (y * z + w * x)),
        (2.0 * (w * w + z * z) - 1.0),
    ]
    .map(fround)
}

/// `rotateQuaternionAxis` in `formats/q3-model/quaternion.ts`.
pub fn rotate_quaternion_axis(q: &Vec4f64, v: Vec3f64) -> Vec3f64 {
    let rows = quaternion_rotation_rows(q);
    let (vx, vy, vz) = (v.x, v.y, v.z);
    vec3(
        vx * rows[0] + vy * rows[1] + vz * rows[2],
        vx * rows[3] + vy * rows[4] + vz * rows[5],
        vx * rows[6] + vy * rows[7] + vz * rows[8],
    )
}

/// `rotateQuaternionRows` in `formats/q3-model/quaternion.ts`.
pub fn rotate_quaternion_rows(rows: &QuaternionRotationRows, v: Vec3f64) -> Vec3f64 {
    let (vx, vy, vz) = (v.x, v.y, v.z);
    vec3(
        vx * rows[0] + vy * rows[1] + vz * rows[2],
        vx * rows[3] + vy * rows[4] + vz * rows[5],
        vx * rows[6] + vy * rows[7] + vz * rows[8],
    )
}

/// `slerpQuaternion` in `formats/q3-model/quaternion.ts`.
pub fn slerp_quaternion(previous: &Vec4f64, current: &Vec4f64, back_lerp: f64) -> Vec4f64 {
    if back_lerp <= 0.0 {
        return *current;
    }
    if back_lerp >= 1.0 {
        return *previous;
    }
    let mut cosine = previous.x * current.x
        + previous.y * current.y
        + previous.z * current.z
        + previous.w * current.w;
    let sign = if cosine < 0.0 { -1.0 } else { 1.0 };
    cosine *= sign;
    let mut a = back_lerp;
    let mut b = 1.0 - back_lerp;
    if cosine <= 0.9995 {
        let sine = (1.0 - cosine * cosine).sqrt();
        let omega = sine.atan2(cosine);
        a = (back_lerp * omega).sin() / sine;
        b = ((1.0 - back_lerp) * omega).sin() / sine;
    }
    b *= sign;
    vec4(
        a * previous.x + b * current.x,
        a * previous.y + b * current.y,
        a * previous.z + b * current.z,
        a * previous.w + b * current.w,
    )
}

#[cfg(test)]
mod tests;
