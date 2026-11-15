// SPDX-License-Identifier: GPL-2.0-or-later
//! Translated vector and angle routines from q_math.c and q_shared.h.
//! Port of `src/core/math.ts`.
//!
//! Copyright (C) 1999-2005 Id Software, Inc. GPL-2.0-or-later.
//!
//! All stored components are `f32`, so `+`/`*` round to binary32 per
//! operation exactly as the TS `Math.fround` pipeline does. The
//! `*Double` family keeps f64 intermediates for the donor/bot sources.

use quake_contracts::math::{
    AngleVectors, Axis, Bounds, Mat4, MutableVec3, Plane, Vec2, Vec3, Vec4, ZERO_VEC3,
};

pub use quake_contracts::math::{Axis as AxisOut, Bounds as BoundsOut};
pub use quake_contracts::math::{Vec2 as Vec2Out, Vec3 as Vec3Out, Vec4 as Vec4Out};

const DEGREES_TO_RADIANS: f32 = (std::f32::consts::PI * 2.0) / 360.0;

#[inline]
pub fn vec2(x: f32, y: f32) -> Vec2 {
    Vec2 { x, y }
}
#[inline]
pub fn vec3(x: f32, y: f32, z: f32) -> Vec3 {
    Vec3 { x, y, z }
}
#[inline]
pub fn vec4(x: f32, y: f32, z: f32, w: f32) -> Vec4 {
    Vec4 { x, y, z, w }
}

pub fn add3(a: Vec3, b: Vec3) -> Vec3 {
    vec3(a.x + b.x, a.y + b.y, a.z + b.z)
}
pub fn add3_into(out: &mut MutableVec3, a: Vec3, b: Vec3) {
    out.x = a.x + b.x;
    out.y = a.y + b.y;
    out.z = a.z + b.z;
}
pub fn sub3(a: Vec3, b: Vec3) -> Vec3 {
    vec3(a.x - b.x, a.y - b.y, a.z - b.z)
}
pub fn sub3_into(out: &mut MutableVec3, a: Vec3, b: Vec3) {
    out.x = a.x - b.x;
    out.y = a.y - b.y;
    out.z = a.z - b.z;
}
pub fn scale3(value: Vec3, scale: f32) -> Vec3 {
    vec3(value.x * scale, value.y * scale, value.z * scale)
}
pub fn scale3_into(out: &mut MutableVec3, value: Vec3, scale: f32) {
    out.x = value.x * scale;
    out.y = value.y * scale;
    out.z = value.z * scale;
}
pub fn dot3(a: Vec3, b: Vec3) -> f32 {
    (a.x * b.x + a.y * b.y) + a.z * b.z
}
pub fn cross3(a: Vec3, b: Vec3) -> Vec3 {
    vec3(
        a.y * b.z - a.z * b.y,
        a.z * b.x - a.x * b.z,
        a.x * b.y - a.y * b.x,
    )
}
pub fn cross3_into(out: &mut MutableVec3, a: Vec3, b: Vec3) {
    let ax = a.x;
    let ay = a.y;
    let az = a.z;
    let bx = b.x;
    let by = b.y;
    let bz = b.z;
    out.x = ay * bz - az * by;
    out.y = az * bx - ax * bz;
    out.z = ax * by - ay * bx;
}
pub fn length3(value: Vec3) -> f32 {
    dot3(value, value).sqrt()
}
pub fn normalize3(value: Vec3) -> Vec3 {
    let length = length3(value);
    if length == 0.0 {
        vec3(value.x, value.y, value.z)
    } else {
        scale3(value, 1.0 / length)
    }
}
/// q_math.c VectorNormalize2 clears its output when the stored length is zero.
pub fn normalize3_or_zero(value: Vec3) -> Vec3 {
    let length = length3(value);
    if length == 0.0 {
        vec3(0.0, 0.0, 0.0)
    } else {
        scale3(value, 1.0 / length)
    }
}
pub fn normalize3_into(out: &mut MutableVec3, value: Vec3) -> f32 {
    let length = length3(value);
    if length == 0.0 {
        out.x = value.x;
        out.y = value.y;
        out.z = value.z;
        return length;
    }
    scale3_into(out, value, 1.0 / length);
    length
}
pub fn normalize3_or_zero_into(out: &mut MutableVec3, value: Vec3) -> f32 {
    let length = length3(value);
    if length == 0.0 {
        out.x = 0.0;
        out.y = 0.0;
        out.z = 0.0;
        return length;
    }
    scale3_into(out, value, 1.0 / length);
    length
}

fn math_signed_integer(value: f64) -> i32 {
    assert!(
        value.fract() == 0.0 && value >= -2147483648.0 && value <= 2147483647.0,
        "q_math integer argument must be a signed 32-bit integer"
    );
    value as i32
}

/// q_math.c ClampShort consumes an int, not a float conversion.
pub fn clamp_short(value: f64) -> i32 {
    let integer = math_signed_integer(value);
    integer.clamp(-32768, 32767)
}

/// Q_log2 returns zero for zero; negative shifts never terminate.
pub fn q_log2(value: f64) -> i32 {
    let mut integer = math_signed_integer(value);
    assert!(
        integer >= 0,
        "Q_log2 does not terminate for negative source integers"
    );
    let mut answer = 0;
    while {
        integer >>= 1;
        integer != 0
    } {
        answer += 1;
    }
    answer
}

pub fn normalize_color(input: Vec3, output: &mut MutableVec3) -> f32 {
    let mut maximum = input.x;
    if input.y > maximum {
        maximum = input.y;
    }
    if input.z > maximum {
        maximum = input.z;
    }
    if maximum == 0.0 {
        output.x = 0.0;
        output.y = 0.0;
        output.z = 0.0;
    } else {
        output.x = input.x / maximum;
        output.y = input.y / maximum;
        output.z = input.z / maximum;
    }
    maximum
}

fn native_color_byte(value: f64) -> u8 {
    let integer = (value as f32 as f64 * 255.0).trunc() as i64;
    assert!(
        value.is_finite() && (0..=255).contains(&integer),
        "ColorBytes3 native float-to-byte conversion is outside its defined range"
    );
    integer as u8
}

/// Native little-endian ColorBytes3; the caller supplies the fourth byte.
pub fn color_bytes3(red: f64, green: f64, blue: f64, storage: &mut [u8; 4]) -> u32 {
    storage[0] = native_color_byte(red);
    storage[1] = native_color_byte(green);
    storage[2] = native_color_byte(blue);
    u32::from_le_bytes(*storage)
}

pub fn lerp3(from: Vec3, to: Vec3, fraction: f32) -> Vec3 {
    vec3(
        from.x + fraction * (to.x - from.x),
        from.y + fraction * (to.y - from.y),
        from.z + fraction * (to.z - from.z),
    )
}
pub fn lerp3_into(out: &mut MutableVec3, from: Vec3, to: Vec3, fraction: f32) {
    out.x = from.x + fraction * (to.x - from.x);
    out.y = from.y + fraction * (to.y - from.y);
    out.z = from.z + fraction * (to.z - from.z);
}

/// Double-precision arithmetic for compiled Q2 gameplay / bot reasoning.
fn double_vec3(x: f64, y: f64, z: f64) -> Vec3 {
    Vec3 {
        x: x as f32,
        y: y as f32,
        z: z as f32,
    }
}
pub fn add3_double(a: Vec3, b: Vec3) -> Vec3 {
    double_vec3(
        a.x as f64 + b.x as f64,
        a.y as f64 + b.y as f64,
        a.z as f64 + b.z as f64,
    )
}
pub fn sub3_double(a: Vec3, b: Vec3) -> Vec3 {
    double_vec3(
        a.x as f64 - b.x as f64,
        a.y as f64 - b.y as f64,
        a.z as f64 - b.z as f64,
    )
}
pub fn scale3_double(value: Vec3, scale: f64) -> Vec3 {
    double_vec3(
        value.x as f64 * scale,
        value.y as f64 * scale,
        value.z as f64 * scale,
    )
}
pub fn ma3_double(base: Vec3, scale: f64, direction: Vec3) -> Vec3 {
    double_vec3(
        base.x as f64 + direction.x as f64 * scale,
        base.y as f64 + direction.y as f64 * scale,
        base.z as f64 + direction.z as f64 * scale,
    )
}
pub fn dot3_double(a: Vec3, b: Vec3) -> f64 {
    a.x as f64 * b.x as f64 + a.y as f64 * b.y as f64 + a.z as f64 * b.z as f64
}
pub fn cross3_double(a: Vec3, b: Vec3) -> Vec3 {
    double_vec3(
        a.y as f64 * b.z as f64 - a.z as f64 * b.y as f64,
        a.z as f64 * b.x as f64 - a.x as f64 * b.z as f64,
        a.x as f64 * b.y as f64 - a.y as f64 * b.x as f64,
    )
}
pub fn length3_double(value: Vec3) -> f64 {
    let s = (value.x as f64) * (value.x as f64)
        + (value.y as f64) * (value.y as f64)
        + (value.z as f64) * (value.z as f64);
    s.sqrt()
}
pub fn lerp3_double(from: Vec3, to: Vec3, fraction: f64) -> Vec3 {
    double_vec3(
        from.x as f64 + (to.x as f64 - from.x as f64) * fraction,
        from.y as f64 + (to.y as f64 - from.y as f64) * fraction,
        from.z as f64 + (to.z as f64 - from.z as f64) * fraction,
    )
}

pub fn cross3_stored(a: Vec3, b: Vec3) -> Vec3 {
    cross3(a, b)
}
pub fn normalize3_stored(value: Vec3) -> Vec3 {
    let length = length3_double(value) as f32;
    if length == 0.0 {
        value
    } else {
        scale3(value, 1.0 / length)
    }
}
pub fn normalize3_stored_or_zero(value: Vec3) -> Vec3 {
    let length = length3_double(value) as f32;
    if length == 0.0 {
        vec3(0.0, 0.0, 0.0)
    } else {
        scale3(value, 1.0 / length)
    }
}
pub fn hypot3(value: Vec3) -> f64 {
    (value.x as f64).hypot(value.y as f64).hypot(value.z as f64)
}
pub fn distance3_double(a: Vec3, b: Vec3) -> f64 {
    length3_double(sub3_double(a, b))
}
pub fn normalize3_double_hypot(value: Vec3) -> Vec3 {
    let magnitude = hypot3(value);
    if magnitude == 0.0 {
        value
    } else {
        Vec3 {
            x: (value.x as f64 / magnitude) as f32,
            y: (value.y as f64 / magnitude) as f32,
            z: (value.z as f64 / magnitude) as f32,
        }
    }
}
pub fn normalize3_double_or_zero(value: Vec3) -> Vec3 {
    let length = length3_double(value);
    if length == 0.0 {
        return Vec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        };
    }
    Vec3 {
        x: (value.x as f64 / length) as f32,
        y: (value.y as f64 / length) as f32,
        z: (value.z as f64 / length) as f32,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AngleMathRule {
    Float,
    Vm,
    Donor,
    Q1,
    Native,
    Bot,
}

const VM_ANGLE_RADIANS: f32 = (std::f32::consts::PI * 2.0) / 360.0;
const DEG_TO_RAD: f64 = std::f64::consts::PI / 180.0;
const RAD_TO_DEG: f64 = 180.0 / std::f64::consts::PI;

/// Allocation-free AngleVectors under an explicit source rule.
pub fn angle_vectors_rule_into(
    forward: &mut MutableVec3,
    right: &mut MutableVec3,
    up: &mut MutableVec3,
    angles: Vec3,
    rule: AngleMathRule,
) {
    if matches!(rule, AngleMathRule::Float | AngleMathRule::Vm) {
        let (yaw, pitch, roll) = if rule == AngleMathRule::Vm {
            (
                (angles.y as f32) * VM_ANGLE_RADIANS,
                (angles.x as f32) * VM_ANGLE_RADIANS,
                (angles.z as f32) * VM_ANGLE_RADIANS,
            )
        } else {
            (
                angles.y * DEGREES_TO_RADIANS,
                angles.x * DEGREES_TO_RADIANS,
                angles.z * DEGREES_TO_RADIANS,
            )
        };
        let sy = yaw.sin();
        let cy = yaw.cos();
        let sp = pitch.sin();
        let cp = pitch.cos();
        let sr = roll.sin();
        let cr = roll.cos();
        forward.x = cp * cy;
        forward.y = cp * sy;
        forward.z = -sp;
        right.x = (-sr * sp) * cy + (-cr * -sy);
        right.y = (-sr * sp) * sy + (-cr * cy);
        right.z = -sr * cp;
        up.x = (cr * sp) * cy + (-sr * -sy);
        up.y = (cr * sp) * sy + (-sr * cy);
        up.z = cr * cp;
        return;
    }
    let (yaw, pitch, roll): (f64, f64, f64) = match rule {
        AngleMathRule::Donor => (
            angles.y as f64 * (DEGREES_TO_RADIANS as f64),
            angles.x as f64 * (DEGREES_TO_RADIANS as f64),
            angles.z as f64 * (DEGREES_TO_RADIANS as f64),
        ),
        AngleMathRule::Bot => (
            angles.y as f64 * DEG_TO_RAD,
            angles.x as f64 * DEG_TO_RAD,
            angles.z as f64 * DEG_TO_RAD,
        ),
        _ => (
            angles.y as f64 * std::f64::consts::PI / 180.0,
            angles.x as f64 * std::f64::consts::PI / 180.0,
            angles.z as f64 * std::f64::consts::PI / 180.0,
        ),
    };
    let sy = yaw.sin();
    let cy = yaw.cos();
    let sp = pitch.sin();
    let cp = pitch.cos();
    let sr = roll.sin();
    let cr = roll.cos();
    if matches!(rule, AngleMathRule::Donor | AngleMathRule::Q1) {
        forward.x = (cp * cy) as f32;
        forward.y = (cp * sy) as f32;
        forward.z = (-sp) as f32;
        right.x = (-sr * sp * cy + cr * sy) as f32;
        right.y = (-sr * sp * sy - cr * cy) as f32;
        right.z = (-sr * cp) as f32;
        up.x = (cr * sp * cy + sr * sy) as f32;
        up.y = (cr * sp * sy - sr * cy) as f32;
        up.z = (cr * cp) as f32;
        return;
    }
    forward.x = (cp * cy) as f32;
    forward.y = (cp * sy) as f32;
    forward.z = (-sp) as f32;
    right.x = (-sr * sp * cy + cr * sy) as f32;
    right.y = (-sr * sp * sy - cr * cy) as f32;
    right.z = (-sr * cp) as f32;
    up.x = (cr * sp * cy + sr * sy) as f32;
    up.y = (cr * sp * sy - sr * cy) as f32;
    up.z = (cr * cp) as f32;
}

pub fn angle_vectors_rule(angles: Vec3, rule: AngleMathRule) -> AngleVectors {
    let mut forward = MutableVec3 {
        x: 0.0,
        y: 0.0,
        z: 0.0,
    };
    let mut right = MutableVec3 {
        x: 0.0,
        y: 0.0,
        z: 0.0,
    };
    let mut up = MutableVec3 {
        x: 0.0,
        y: 0.0,
        z: 0.0,
    };
    angle_vectors_rule_into(&mut forward, &mut right, &mut up, angles, rule);
    AngleVectors {
        forward: Vec3 {
            x: forward.x,
            y: forward.y,
            z: forward.z,
        },
        right: Vec3 {
            x: right.x,
            y: right.y,
            z: right.z,
        },
        up: Vec3 {
            x: up.x,
            y: up.y,
            z: up.z,
        },
    }
}

pub fn angle_vectors_into(
    forward: &mut MutableVec3,
    right: &mut MutableVec3,
    up: &mut MutableVec3,
    angles: Vec3,
) {
    angle_vectors_rule_into(forward, right, up, angles, AngleMathRule::Float);
}

pub fn angle_vectors(angles: Vec3) -> AngleVectors {
    angle_vectors_rule(angles, AngleMathRule::Float)
}

pub fn angles_to_axis(angles: Vec3) -> Axis {
    let vectors = angle_vectors(angles);
    Axis {
        forward: vectors.forward,
        left: scale3(vectors.right, -1.0),
        up: vectors.up,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VectorToAnglesRule {
    Float,
    Native,
    NativeAi,
    Bot,
    BotQ3,
}

pub fn vector_to_angles_rule(value: Vec3, rule: VectorToAnglesRule) -> Vec3 {
    match rule {
        VectorToAnglesRule::Native => {
            if value.x == 0.0 && value.y == 0.0 {
                return Vec3 {
                    x: if value.z > 0.0 { -90.0 } else { -270.0 },
                    y: 0.0,
                    z: 0.0,
                };
            }
            let mut yaw = (value.y as f64).atan2(value.x as f64) * 180.0 / std::f64::consts::PI;
            if yaw < 0.0 {
                yaw += 360.0;
            }
            let mut pitch = (value.z as f64).atan2((value.x as f64).hypot(value.y as f64)) * 180.0
                / std::f64::consts::PI;
            if pitch < 0.0 {
                pitch += 360.0;
            }
            Vec3 {
                x: (-pitch) as f32,
                y: yaw as f32,
                z: 0.0,
            }
        }
        VectorToAnglesRule::NativeAi => {
            let yaw = if value.x == 0.0 && value.y == 0.0 {
                0.0
            } else {
                (value.y as f64).atan2(value.x as f64) * 180.0 / std::f64::consts::PI
            };
            let pitch = (value.z as f64).atan2((value.x as f64).hypot(value.y as f64)) * 180.0
                / std::f64::consts::PI;
            Vec3 {
                x: (-pitch) as f32,
                y: (if yaw < 0.0 { yaw + 360.0 } else { yaw }) as f32,
                z: 0.0,
            }
        }
        VectorToAnglesRule::Bot => {
            if value.x == 0.0 && value.y == 0.0 {
                return Vec3 {
                    x: if value.z > 0.0 { -90.0 } else { 90.0 },
                    y: 0.0,
                    z: 0.0,
                };
            }
            let yaw =
                (((value.y as f64).atan2(value.x as f64) * RAD_TO_DEG) % 360.0 + 360.0) % 360.0;
            let forward =
                ((value.x as f64) * (value.x as f64) + (value.y as f64) * (value.y as f64)).sqrt();
            Vec3 {
                x: (-(value.z as f64).atan2(forward) * RAD_TO_DEG) as f32,
                y: yaw as f32,
                z: 0.0,
            }
        }
        VectorToAnglesRule::BotQ3 => {
            let (yaw, pitch) = if value.y == 0.0 && value.x == 0.0 {
                (0.0f32, if value.z > 0.0 { 90.0 } else { 270.0 })
            } else if value.x != 0.0 {
                let mut y =
                    ((value.y as f64).atan2(value.x as f64) * 180.0 / std::f64::consts::PI) as f32;
                if y < 0.0 {
                    y += 360.0;
                }
                let forward = (value.x * value.x + value.y * value.y).sqrt();
                let mut p =
                    ((value.z as f64).atan2(forward as f64) * 180.0 / std::f64::consts::PI) as f32;
                if p < 0.0 {
                    p += 360.0;
                }
                (y, p)
            } else {
                let yaw = if value.y > 0.0 { 90.0 } else { 270.0 };
                let forward = (value.x * value.x + value.y * value.y).sqrt();
                let mut p =
                    ((value.z as f64).atan2(forward as f64) * 180.0 / std::f64::consts::PI) as f32;
                if p < 0.0 {
                    p += 360.0;
                }
                (yaw, p)
            };
            vec3(-pitch, yaw, 0.0)
        }
        VectorToAnglesRule::Float => vector_to_angles_float(value),
    }
}

fn vector_to_angles_float(value: Vec3) -> Vec3 {
    let qvm_pi = std::f32::consts::PI;
    let (yaw, pitch): (f32, f32) = if value.y == 0.0 && value.x == 0.0 {
        (0.0, if value.z > 0.0 { 90.0 } else { 270.0 })
    } else {
        let mut yaw = if value.x != 0.0 {
            let r = value.y.atan2(value.x);
            (r * 180.0) / qvm_pi
        } else if value.y > 0.0 {
            90.0
        } else {
            270.0
        };
        if yaw < 0.0 {
            yaw += 360.0;
        }
        let forward = (value.x * value.x + value.y * value.y).sqrt();
        let mut pitch = ((value.z.atan2(forward)) * 180.0) / qvm_pi;
        if pitch < 0.0 {
            pitch += 360.0;
        }
        (yaw, pitch)
    };
    vec3(-pitch, yaw, 0.0)
}

pub fn vector_to_angles(value: Vec3) -> Vec3 {
    vector_to_angles_float(value)
}

pub fn angle_mod(angle: f32) -> f32 {
    let a = angle % 360.0;
    if a < 0.0 {
        a + 360.0
    } else {
        a
    }
}
pub fn angle_mod_scaled(angle: f32) -> f32 {
    angle_mod(angle)
}
pub fn qvm_angle_mod(angle: f32) -> f32 {
    let a = angle % 360.0;
    if a < 0.0 {
        a + 360.0
    } else {
        a
    }
}
pub fn qvm_angle_vectors(angles: Vec3) -> AngleVectors {
    angle_vectors_rule(angles, AngleMathRule::Vm)
}
pub fn qvm_angles_to_axis(angles: Vec3) -> Axis {
    let v = qvm_angle_vectors(angles);
    Axis {
        forward: v.forward,
        left: scale3(v.right, -1.0),
        up: v.up,
    }
}
pub fn angle_normalize_360(angle: f32) -> f32 {
    if angle >= 360.0 {
        angle % 360.0
    } else if angle < 0.0 {
        angle % 360.0 + 360.0
    } else {
        angle
    }
}
pub fn angle_normalize_180(angle: f32) -> f32 {
    let a = angle_mod(angle);
    if a > 180.0 {
        a - 360.0
    } else {
        a
    }
}
pub fn angle_delta(angle1: f32, angle2: f32) -> f32 {
    let mut delta = angle1 - angle2;
    while delta > 180.0 {
        delta -= 360.0;
    }
    while delta < -180.0 {
        delta += 360.0;
    }
    delta
}

pub fn identity_mat4() -> Mat4 {
    [
        1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
    ]
}

pub fn transform_vec4(matrix: Mat4, value: Vec4) -> Vec4 {
    Vec4 {
        x: matrix[0] * value.x + matrix[4] * value.y + matrix[8] * value.z + matrix[12] * value.w,
        y: matrix[1] * value.x + matrix[5] * value.y + matrix[9] * value.z + matrix[13] * value.w,
        z: matrix[2] * value.x + matrix[6] * value.y + matrix[10] * value.z + matrix[14] * value.w,
        w: matrix[3] * value.x + matrix[7] * value.y + matrix[11] * value.z + matrix[15] * value.w,
    }
}

pub fn floor_div_mod(numerator: i64, denominator: i64) -> (i64, i64) {
    assert!(denominator != 0, "floorDivMod denominator must be nonzero");
    let q = numerator.div_euclid(denominator);
    let r = numerator.rem_euclid(denominator);
    (q, r)
}

pub fn greatest_common_divisor(mut first: u64, mut second: u64) -> u64 {
    if first == 0 {
        return second;
    }
    if second == 0 {
        return first;
    }
    while second != 0 {
        let t = second;
        second = first % second;
        first = t;
    }
    first
}

/// `perpendicularVector` in `core/math.ts` (fround-staged; the input is
/// expected normalized, matching q_math.c).
pub fn perpendicular_vector(source: Vec3) -> Vec3 {
    let (sx, sy, sz) = (source.x, source.y, source.z);
    let (mut ax, mut ay, mut az) = (1.0f32, 0.0f32, 0.0f32);
    let mut minimum = 1.0f32;
    if sx.abs() < minimum {
        minimum = sx.abs();
        ax = 1.0;
        ay = 0.0;
        az = 0.0;
    }
    if sy.abs() < minimum {
        minimum = sy.abs();
        ax = 0.0;
        ay = 1.0;
        az = 0.0;
    }
    if sz.abs() < minimum {
        ax = 0.0;
        ay = 0.0;
        az = 1.0;
    }
    let inverse_denominator = (1.0f64 / f64::from(dot3(source, source))) as f32;
    let distance = dot_components(sx, sy, sz, ax, ay, az) * inverse_denominator;
    let px = ax - (sx * inverse_denominator) * distance;
    let py = ay - (sy * inverse_denominator) * distance;
    let pz = az - (sz * inverse_denominator) * distance;
    let length = dot_components(px, py, pz, px, py, pz).sqrt();
    if length == 0.0 {
        return vec3(px, py, pz);
    }
    vec3(
        px * (1.0 / length),
        py * (1.0 / length),
        pz * (1.0 / length),
    )
}

fn dot_components(ax: f32, ay: f32, az: f32, bx: f32, by: f32, bz: f32) -> f32 {
    (ax * bx + ay * by) + az * bz
}

fn multiply_mat3(a: &[f32; 9], b: &[f32; 9]) -> [f32; 9] {
    let mut out = [0.0f32; 9];
    for row in 0..3 {
        let (ax, ay, az) = (a[row * 3], a[row * 3 + 1], a[row * 3 + 2]);
        for col in 0..3 {
            out[row * 3 + col] = dot_components(ax, ay, az, b[col], b[3 + col], b[6 + col]);
        }
    }
    out
}

/// `rotatePointAroundVector` in `core/math.ts` ("float" rule; direction
/// must be normalized). The radians conversion rounds `degrees` to binary32
/// first, keeps the PI multiplication in double, then rounds the quotient.
pub fn rotate_point_around_vector(direction: Vec3, point: Vec3, degrees: f32) -> Vec3 {
    let forward = direction;
    let input = point;
    let radial = perpendicular_vector(forward);
    let vertical = cross3(radial, forward);
    let radians = ((f64::from(degrees) * std::f64::consts::PI) / 180.0) as f32 as f64;
    let cosine = (radians.cos() as f32) as f64;
    let sine = (radians.sin() as f32) as f64;
    let basis = [
        radial.x, vertical.x, forward.x, radial.y, vertical.y, forward.y, radial.z, vertical.z,
        forward.z,
    ];
    let z_rotation = [
        cosine as f32,
        sine as f32,
        0.0,
        (-sine) as f32,
        cosine as f32,
        0.0,
        0.0,
        0.0,
        1.0,
    ];
    let inverse = [
        radial.x, radial.y, radial.z, vertical.x, vertical.y, vertical.z, forward.x, forward.y,
        forward.z,
    ];
    let temporary = multiply_mat3(&basis, &z_rotation);
    let rotation = multiply_mat3(&temporary, &inverse);
    vec3(
        dot_components(
            rotation[0],
            rotation[1],
            rotation[2],
            input.x,
            input.y,
            input.z,
        ),
        dot_components(
            rotation[3],
            rotation[4],
            rotation[5],
            input.x,
            input.y,
            input.z,
        ),
        dot_components(
            rotation[6],
            rotation[7],
            rotation[8],
            input.x,
            input.y,
            input.z,
        ),
    )
}

/// `qvmRotatePointAroundVector` in `core/math.ts` ("vm" rule: inputs
/// pre-rounded to binary32, radians staged through binary32).
pub fn qvm_rotate_point_around_vector(direction: Vec3, point: Vec3, degrees: f32) -> Vec3 {
    let forward = vec3(direction.x, direction.y, direction.z);
    let input = vec3(point.x, point.y, point.z);
    let radial = perpendicular_vector(forward);
    let vertical = cross3(radial, forward);
    let radians = (((degrees as f64) * std::f32::consts::PI as f64) / 180.0) as f32 as f64;
    let cosine = (radians.cos() as f32) as f64;
    let sine = (radians.sin() as f32) as f64;
    let basis = [
        radial.x, vertical.x, forward.x, radial.y, vertical.y, forward.y, radial.z, vertical.z,
        forward.z,
    ];
    let z_rotation = [
        cosine as f32,
        sine as f32,
        0.0,
        (-sine) as f32,
        cosine as f32,
        0.0,
        0.0,
        0.0,
        1.0,
    ];
    let inverse = [
        radial.x, radial.y, radial.z, vertical.x, vertical.y, vertical.z, forward.x, forward.y,
        forward.z,
    ];
    let temporary = multiply_mat3(&basis, &z_rotation);
    let rotation = multiply_mat3(&temporary, &inverse);
    vec3(
        dot_components(
            rotation[0],
            rotation[1],
            rotation[2],
            input.x,
            input.y,
            input.z,
        ),
        dot_components(
            rotation[3],
            rotation[4],
            rotation[5],
            input.x,
            input.y,
            input.z,
        ),
        dot_components(
            rotation[6],
            rotation[7],
            rotation[8],
            input.x,
            input.y,
            input.z,
        ),
    )
}

/// `donorConcatRotations` in `core/math.ts`: row-mat3 product with each
/// component rounded to binary32 (`Math.fround`).
pub fn donor_concat_rotations(first: [Vec3; 3], second: [Vec3; 3]) -> [Vec3; 3] {
    let mut out = [vec3(0.0, 0.0, 0.0); 3];
    for (row, target) in first.iter().zip(out.iter_mut()) {
        *target = vec3(
            (f64::from(row.x) * f64::from(second[0].x)
                + f64::from(row.y) * f64::from(second[1].x)
                + f64::from(row.z) * f64::from(second[2].x)) as f32,
            (f64::from(row.x) * f64::from(second[0].y)
                + f64::from(row.y) * f64::from(second[1].y)
                + f64::from(row.z) * f64::from(second[2].y)) as f32,
            (f64::from(row.x) * f64::from(second[0].z)
                + f64::from(row.y) * f64::from(second[1].z)
                + f64::from(row.z) * f64::from(second[2].z)) as f32,
        );
    }
    out
}

/// `donorRotatePointAroundVector` in `core/math.ts` (donor rule: radians
/// and cos/sine kept in double, every staged component frounded).
pub fn donor_rotate_point_around_vector(direction: Vec3, point: Vec3, degrees: f64) -> Vec3 {
    let forward = direction;
    let radial = perpendicular_vector(forward);
    let vertical = cross3(radial, forward);
    let basis = [
        vec3(radial.x, vertical.x, forward.x),
        vec3(radial.y, vertical.y, forward.y),
        vec3(radial.z, vertical.z, forward.z),
    ];
    let radians = (degrees * std::f64::consts::PI) / 180.0;
    let cosine = radians.cos();
    let sine = radians.sin();
    let rotation = [
        vec3(cosine as f32, sine as f32, 0.0),
        vec3((-sine) as f32, cosine as f32, 0.0),
        vec3(0.0, 0.0, 1.0),
    ];
    let temporary = donor_concat_rotations(basis, rotation);
    let result = donor_concat_rotations(temporary, [radial, vertical, forward]);
    vec3(
        (f64::from(result[0].x) * f64::from(point.x)
            + f64::from(result[0].y) * f64::from(point.y)
            + f64::from(result[0].z) * f64::from(point.z)) as f32,
        (f64::from(result[1].x) * f64::from(point.x)
            + f64::from(result[1].y) * f64::from(point.y)
            + f64::from(result[1].z) * f64::from(point.z)) as f32,
        (f64::from(result[2].x) * f64::from(point.x)
            + f64::from(result[2].y) * f64::from(point.y)
            + f64::from(result[2].z) * f64::from(point.z)) as f32,
    )
}

pub use quake_contracts::math::ZERO_VEC3 as _ZERO;

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn basic_ops_roundtrip() {
        assert_eq!(
            add3(vec3(1.0, 2.0, 3.0), vec3(4.0, 5.0, 6.0)),
            vec3(5.0, 7.0, 9.0)
        );
        assert_eq!(dot3(vec3(1.0, 0.0, 0.0), vec3(0.0, 1.0, 0.0)), 0.0);
        assert!(length3(vec3(3.0, 4.0, 0.0)) - 5.0 < 0.001);
    }
    #[test]
    fn zero_angle_vectors_match_qvm() {
        let v = qvm_angle_vectors(vec3(0.0, 0.0, 0.0));
        assert_eq!(v.forward.x, 1.0);
        assert_eq!(v.forward.y, 0.0);
        assert_eq!(v.forward.z, -0.0);
    }
    #[test]
    fn qmod() {
        assert_eq!(qvm_angle_mod(-90.0), 270.0);
    }
}

/// `angleNormalize360` in `core/math.ts` (alias of `angleMod`).
pub fn angle_normalize360(angle: f32) -> f32 {
    angle_mod(angle)
}

/// `angleNormalize180` in `core/math.ts`.
pub fn angle_normalize180(angle: f32) -> f32 {
    let normalized = angle_normalize360(angle);
    if normalized > 180.0 {
        normalized - 360.0
    } else {
        normalized
    }
}

/// `anglesToAxisInto` in `core/math.ts`: allocation-free axis for
/// caller-owned scratch (forward, left = negated right, up).
pub fn angles_to_axis_into(
    forward: &mut MutableVec3,
    left: &mut MutableVec3,
    up: &mut MutableVec3,
    angles: Vec3,
) {
    angle_vectors_into(forward, left, up, angles);
    left.x = -left.x;
    left.y = -left.y;
    left.z = -left.z;
}

/// `projectPointOnPlaneInto` in `core/math.ts`: allocation-free projection;
/// output may alias an input (inputs are snapshotted first).
pub fn project_point_on_plane_into(out: &mut MutableVec3, point: Vec3, normal: Vec3) {
    let (px, py, pz) = (point.x, point.y, point.z);
    let (nx, ny, nz) = (normal.x, normal.y, normal.z);
    let inverse_denominator = 1.0f32 / dot_components(nx, ny, nz, nx, ny, nz);
    let distance = dot_components(nx, ny, nz, px, py, pz) * inverse_denominator;
    let sx = nx * inverse_denominator;
    let sy = ny * inverse_denominator;
    let sz = nz * inverse_denominator;
    out.x = px - sx * distance;
    out.y = py - sy * distance;
    out.z = pz - sz * distance;
}

/// `projectPointOnPlane` in `core/math.ts`.
pub fn project_point_on_plane(point: Vec3, normal: Vec3) -> Vec3 {
    let mut out = MutableVec3 {
        x: 0.0,
        y: 0.0,
        z: 0.0,
    };
    project_point_on_plane_into(&mut out, point, normal);
    Vec3 {
        x: out.x,
        y: out.y,
        z: out.z,
    }
}

/// `perpendicularVectorInto` in `core/math.ts`: allocation-free
/// perpendicular vector; the source must be normalized.
pub fn perpendicular_vector_into(out: &mut MutableVec3, source: Vec3) {
    let (sx, sy, sz) = (source.x, source.y, source.z);
    let (mut ax, mut ay, mut az) = (1.0f32, 0.0f32, 0.0f32);
    let mut minimum = 1.0f32;
    if sx.abs() < minimum {
        minimum = sx.abs();
        ax = 1.0;
        ay = 0.0;
        az = 0.0;
    }
    if sy.abs() < minimum {
        minimum = sy.abs();
        ax = 0.0;
        ay = 1.0;
        az = 0.0;
    }
    if sz.abs() < minimum {
        ax = 0.0;
        ay = 0.0;
        az = 1.0;
    }
    let inverse_denominator = (1.0f64 / f64::from(dot3(source, source))) as f32;
    let distance = dot_components(sx, sy, sz, ax, ay, az) * inverse_denominator;
    let px = ax - (sx * inverse_denominator) * distance;
    let py = ay - (sy * inverse_denominator) * distance;
    let pz = az - (sz * inverse_denominator) * distance;
    let length = dot_components(px, py, pz, px, py, pz).sqrt();
    if length == 0.0 {
        out.x = px;
        out.y = py;
        out.z = pz;
        return;
    }
    let scale = 1.0f32 / length;
    out.x = px * scale;
    out.y = py * scale;
    out.z = pz * scale;
}

/// Source rule for `rotatePointAroundVectorRuleInto` (`"float" | "vm"`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RotatePointRule {
    Float,
    Vm,
}

/// `rotatePointAroundVectorRuleInto` in `core/math.ts`: writes the result to
/// a caller-owned vector. The direction must be normalized.
pub fn rotate_point_around_vector_rule_into(
    out: &mut MutableVec3,
    direction: Vec3,
    point: Vec3,
    degrees: f32,
    rule: RotatePointRule,
) {
    let result = match rule {
        RotatePointRule::Float => rotate_point_around_vector(direction, point, degrees),
        RotatePointRule::Vm => qvm_rotate_point_around_vector(direction, point, degrees),
    };
    out.x = result.x;
    out.y = result.y;
    out.z = result.z;
}

/// `rotatePointAroundVectorInto` in `core/math.ts` ("float" rule).
pub fn rotate_point_around_vector_into(
    out: &mut MutableVec3,
    direction: Vec3,
    point: Vec3,
    degrees: f32,
) {
    rotate_point_around_vector_rule_into(out, direction, point, degrees, RotatePointRule::Float);
}

/// `boundsOverlap` in `core/math.ts`: inclusive axis-aligned overlap.
pub fn bounds_overlap(a: &Bounds, b: &Bounds) -> bool {
    a.min.x <= b.max.x
        && a.max.x >= b.min.x
        && a.min.y <= b.max.y
        && a.max.y >= b.min.y
        && a.min.z <= b.max.z
        && a.max.z >= b.min.z
}

/// `emptyBounds` in `core/math.ts`.
pub fn empty_bounds() -> Bounds {
    Bounds {
        min: vec3(99999.0, 99999.0, 99999.0),
        max: vec3(-99999.0, -99999.0, -99999.0),
    }
}

/// `addPointToBounds` in `core/math.ts`.
pub fn add_point_to_bounds(bounds: &Bounds, point: Vec3) -> Bounds {
    Bounds {
        min: vec3(
            if point.x < bounds.min.x {
                point.x
            } else {
                bounds.min.x
            },
            if point.y < bounds.min.y {
                point.y
            } else {
                bounds.min.y
            },
            if point.z < bounds.min.z {
                point.z
            } else {
                bounds.min.z
            },
        ),
        max: vec3(
            if point.x > bounds.max.x {
                point.x
            } else {
                bounds.max.x
            },
            if point.y > bounds.max.y {
                point.y
            } else {
                bounds.max.y
            },
            if point.z > bounds.max.z {
                point.z
            } else {
                bounds.max.z
            },
        ),
    }
}

/// `radiusFromBounds` in `core/math.ts`.
pub fn radius_from_bounds(bounds: &Bounds) -> f32 {
    let min_x = bounds.min.x.abs();
    let min_y = bounds.min.y.abs();
    let min_z = bounds.min.z.abs();
    let max_x = bounds.max.x.abs();
    let max_y = bounds.max.y.abs();
    let max_z = bounds.max.z.abs();
    let corner_x = if min_x > max_x { min_x } else { max_x };
    let corner_y = if min_y > max_y { min_y } else { max_y };
    let corner_z = if min_z > max_z { min_z } else { max_z };
    dot_components(corner_x, corner_y, corner_z, corner_x, corner_y, corner_z).sqrt()
}

/// `planeFromPoints` in `core/math.ts`: null for a degenerate triangle.
pub fn plane_from_points(a: Vec3, b: Vec3, c: Vec3) -> Option<Plane> {
    let first_x = b.x - a.x;
    let first_y = b.y - a.y;
    let first_z = b.z - a.z;
    let second_x = c.x - a.x;
    let second_y = c.y - a.y;
    let second_z = c.z - a.z;
    let cross_x = second_y * first_z - second_z * first_y;
    let cross_y = second_z * first_x - second_x * first_z;
    let cross_z = second_x * first_y - second_y * first_x;
    let length = dot_components(cross_x, cross_y, cross_z, cross_x, cross_y, cross_z).sqrt();
    if length == 0.0 {
        return None;
    }
    let scale = 1.0f32 / length;
    let normal = vec3(cross_x * scale, cross_y * scale, cross_z * scale);
    Some(Plane {
        normal,
        distance: dot3(a, normal),
    })
}

/// `distanceToPlane` in `core/math.ts`.
pub fn distance_to_plane(plane: &Plane, point: Vec3) -> f32 {
    dot3(plane.normal, point) - plane.distance
}

/// `boxOnPlaneSide` in `core/math.ts`: front/back bitmask (1 front, 2 back, 3 crossing).
pub fn box_on_plane_side(bounds: &Bounds, plane: &Plane) -> i32 {
    let (nx, ny, nz) = (plane.normal.x, plane.normal.y, plane.normal.z);
    let front_distance = dot_components(
        nx,
        ny,
        nz,
        if nx < 0.0 { bounds.min.x } else { bounds.max.x },
        if ny < 0.0 { bounds.min.y } else { bounds.max.y },
        if nz < 0.0 { bounds.min.z } else { bounds.max.z },
    ) - plane.distance;
    let back_distance = dot_components(
        nx,
        ny,
        nz,
        if nx < 0.0 { bounds.max.x } else { bounds.min.x },
        if ny < 0.0 { bounds.max.y } else { bounds.min.y },
        if nz < 0.0 { bounds.max.z } else { bounds.min.z },
    ) - plane.distance;
    let mut sides = 0i32;
    if front_distance >= 0.0 {
        sides = 1;
    }
    if back_distance < 0.0 {
        sides |= 2;
    }
    sides
}

/// `multiplyMat4` in `core/math.ts` (column-major product).
pub fn multiply_mat4(a: Mat4, b: Mat4) -> Mat4 {
    [
        a[0] * b[0] + a[4] * b[1] + a[8] * b[2] + a[12] * b[3],
        a[1] * b[0] + a[5] * b[1] + a[9] * b[2] + a[13] * b[3],
        a[2] * b[0] + a[6] * b[1] + a[10] * b[2] + a[14] * b[3],
        a[3] * b[0] + a[7] * b[1] + a[11] * b[2] + a[15] * b[3],
        a[0] * b[4] + a[4] * b[5] + a[8] * b[6] + a[12] * b[7],
        a[1] * b[4] + a[5] * b[5] + a[9] * b[6] + a[13] * b[7],
        a[2] * b[4] + a[6] * b[5] + a[10] * b[6] + a[14] * b[7],
        a[3] * b[4] + a[7] * b[5] + a[11] * b[6] + a[15] * b[7],
        a[0] * b[8] + a[4] * b[9] + a[8] * b[10] + a[12] * b[11],
        a[1] * b[8] + a[5] * b[9] + a[9] * b[10] + a[13] * b[11],
        a[2] * b[8] + a[6] * b[9] + a[10] * b[10] + a[14] * b[11],
        a[3] * b[8] + a[7] * b[9] + a[11] * b[10] + a[15] * b[11],
        a[0] * b[12] + a[4] * b[13] + a[8] * b[14] + a[12] * b[15],
        a[1] * b[12] + a[5] * b[13] + a[9] * b[14] + a[13] * b[15],
        a[2] * b[12] + a[6] * b[13] + a[10] * b[14] + a[14] * b[15],
        a[3] * b[12] + a[7] * b[13] + a[11] * b[14] + a[15] * b[15],
    ]
}

/// `perspectiveMat4` in `core/math.ts`: right-handed OpenGL perspective
/// matrix with NDC depth [-1, 1].
pub fn perspective_mat4(vertical_fov_degrees: f32, aspect_ratio: f32, near: f32, far: f32) -> Mat4 {
    let focal_length = 1.0f32 / ((vertical_fov_degrees * DEGREES_TO_RADIANS) / 2.0).tan();
    let depth_scale = 1.0f32 / (near - far);
    [
        focal_length / aspect_ratio,
        0.0,
        0.0,
        0.0,
        0.0,
        focal_length,
        0.0,
        0.0,
        0.0,
        0.0,
        (far + near) * depth_scale,
        -1.0,
        0.0,
        0.0,
        2.0 * far * near * depth_scale,
        0.0,
    ]
}

/// `lookAtMat4` in `core/math.ts`: right-handed world-to-view matrix.
pub fn look_at_mat4(eye: Vec3, target: Vec3, up: Vec3) -> Mat4 {
    let mut backward_x = eye.x - target.x;
    let mut backward_y = eye.y - target.y;
    let mut backward_z = eye.z - target.z;
    let backward_length = dot_components(
        backward_x, backward_y, backward_z, backward_x, backward_y, backward_z,
    )
    .sqrt();
    if backward_length != 0.0 {
        let scale = 1.0f32 / backward_length;
        backward_x *= scale;
        backward_y *= scale;
        backward_z *= scale;
    }
    let mut right_x = up.y * backward_z - up.z * backward_y;
    let mut right_y = up.z * backward_x - up.x * backward_z;
    let mut right_z = up.x * backward_y - up.y * backward_x;
    let right_length = dot_components(right_x, right_y, right_z, right_x, right_y, right_z).sqrt();
    if right_length != 0.0 {
        let scale = 1.0f32 / right_length;
        right_x *= scale;
        right_y *= scale;
        right_z *= scale;
    }
    let camera_up_x = backward_y * right_z - backward_z * right_y;
    let camera_up_y = backward_z * right_x - backward_x * right_z;
    let camera_up_z = backward_x * right_y - backward_y * right_x;
    [
        right_x,
        camera_up_x,
        backward_x,
        0.0,
        right_y,
        camera_up_y,
        backward_y,
        0.0,
        right_z,
        camera_up_z,
        backward_z,
        0.0,
        -dot_components(right_x, right_y, right_z, eye.x, eye.y, eye.z),
        -dot_components(camera_up_x, camera_up_y, camera_up_z, eye.x, eye.y, eye.z),
        -dot_components(backward_x, backward_y, backward_z, eye.x, eye.y, eye.z),
        1.0,
    ]
}

/// Source rule for `lerpAngleRule` (`"native" | "delta" | "float"`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LerpAngleRule {
    Native,
    Delta,
    Float,
}

/// `lerpAngleRule` in `core/math.ts`: shortest-path angle interpolation.
pub fn lerp_angle_rule(from: f32, to: f32, fraction: f32, rule: LerpAngleRule) -> f32 {
    match rule {
        LerpAngleRule::Delta => {
            let delta = to - from;
            let adjusted = if delta > 180.0 {
                delta - 360.0
            } else if delta < -180.0 {
                delta + 360.0
            } else {
                delta
            };
            from + adjusted * fraction
        }
        LerpAngleRule::Float => {
            let mut end = to;
            if end - from > 180.0 {
                end -= 360.0;
            }
            if end - from < -180.0 {
                end += 360.0;
            }
            from + fraction * (end - from)
        }
        LerpAngleRule::Native => {
            let mut end = to;
            if end - from > 180.0 {
                end -= 360.0;
            }
            if end - from < -180.0 {
                end += 360.0;
            }
            from + fraction * (end - from)
        }
    }
}

/// `lerpAngle` in `core/math.ts` ("native" rule).
pub fn lerp_angle(from: f32, to: f32, fraction: f32) -> f32 {
    lerp_angle_rule(from, to, fraction, LerpAngleRule::Native)
}

/// `lerpAnglesWrapped` in `core/math.ts`: NetQuake per-axis interpolation.
pub fn lerp_angles_wrapped(a: Vec3, b: Vec3, fraction: f32) -> Vec3 {
    fn axis(from: f32, to: f32, fraction: f32) -> f32 {
        from + (((to - from + 540.0) % 360.0) - 180.0) * fraction
    }
    vec3(
        axis(a.x, b.x, fraction),
        axis(a.y, b.y, fraction),
        axis(a.z, b.z, fraction),
    )
}

#[cfg(test)]
mod math_batch_tests {
    use super::*;

    #[test]
    fn axis_into_matches_axis() {
        let angles = vec3(10.0, 45.0, 5.0);
        let expected = angles_to_axis(angles);
        let mut forward = MutableVec3::default();
        let mut left = MutableVec3::default();
        let mut up = MutableVec3::default();
        angles_to_axis_into(&mut forward, &mut left, &mut up, angles);
        assert_eq!(forward, MutableVec3::from(expected.forward));
        assert_eq!(left, MutableVec3::from(expected.left));
        assert_eq!(up, MutableVec3::from(expected.up));
    }

    #[test]
    fn projection_removes_normal_component() {
        let projected = project_point_on_plane(vec3(2.0, 3.0, 4.0), vec3(1.0, 0.0, 0.0));
        assert!((projected.x).abs() < 1e-5);
        assert!((projected.y - 3.0).abs() < 1e-5);
        assert!((projected.z - 4.0).abs() < 1e-5);
        let mut out = MutableVec3::default();
        project_point_on_plane_into(&mut out, vec3(2.0, 3.0, 4.0), vec3(1.0, 0.0, 0.0));
        assert_eq!(out, MutableVec3::from(projected));
    }

    #[test]
    fn perpendicular_into_matches_perpendicular() {
        let source = normalize3(vec3(1.0, 1.0, 0.0));
        let expected = perpendicular_vector(source);
        let mut out = MutableVec3::default();
        perpendicular_vector_into(&mut out, source);
        assert_eq!(out, MutableVec3::from(expected));
        assert!((dot3(expected, source)).abs() < 1e-5);
    }

    #[test]
    fn rotate_into_matches_rotate() {
        let direction = normalize3(vec3(1.0, 0.0, 0.0));
        let expected = rotate_point_around_vector(direction, vec3(0.0, 1.0, 0.0), 90.0);
        let mut out = MutableVec3::default();
        rotate_point_around_vector_into(&mut out, direction, vec3(0.0, 1.0, 0.0), 90.0);
        assert_eq!(out, MutableVec3::from(expected));
        let mut vm_out = MutableVec3::default();
        rotate_point_around_vector_rule_into(
            &mut vm_out,
            direction,
            vec3(0.0, 1.0, 0.0),
            90.0,
            RotatePointRule::Vm,
        );
        assert_eq!(
            vm_out,
            MutableVec3::from(qvm_rotate_point_around_vector(
                direction,
                vec3(0.0, 1.0, 0.0),
                90.0
            ))
        );
    }

    #[test]
    fn bounds_helpers_work() {
        let empty = empty_bounds();
        assert_eq!(empty.min, vec3(99999.0, 99999.0, 99999.0));
        let grown = add_point_to_bounds(&empty, vec3(1.0, 2.0, 3.0));
        assert_eq!(grown.min, vec3(1.0, 2.0, 3.0));
        assert_eq!(grown.max, vec3(1.0, 2.0, 3.0));
        let a = Bounds {
            min: vec3(0.0, 0.0, 0.0),
            max: vec3(10.0, 10.0, 10.0),
        };
        let b = Bounds {
            min: vec3(5.0, 5.0, 5.0),
            max: vec3(15.0, 15.0, 15.0),
        };
        let c = Bounds {
            min: vec3(20.0, 20.0, 20.0),
            max: vec3(30.0, 30.0, 30.0),
        };
        assert!(bounds_overlap(&a, &b));
        assert!(!bounds_overlap(&a, &c));
        let radius = radius_from_bounds(&Bounds {
            min: vec3(0.0, 0.0, 0.0),
            max: vec3(3.0, 4.0, 0.0),
        });
        assert!((radius - 5.0).abs() < 1e-4);
    }

    #[test]
    fn plane_helpers_work() {
        let plane = plane_from_points(
            vec3(0.0, 0.0, 0.0),
            vec3(1.0, 0.0, 0.0),
            vec3(0.0, 1.0, 0.0),
        )
        .unwrap();
        assert!((plane.normal.z + 1.0).abs() < 1e-5);
        assert!(plane_from_points(
            vec3(0.0, 0.0, 0.0),
            vec3(1.0, 0.0, 0.0),
            vec3(2.0, 0.0, 0.0)
        )
        .is_none());
        let distance = distance_to_plane(&plane, vec3(0.0, 0.0, 2.0));
        assert!((distance + 2.0).abs() < 1e-5);
        let crossing = box_on_plane_side(
            &Bounds {
                min: vec3(-1.0, -1.0, -1.0),
                max: vec3(1.0, 1.0, 1.0),
            },
            &plane,
        );
        assert_eq!(crossing, 3);
        let front = box_on_plane_side(
            &Bounds {
                min: vec3(-1.0, -1.0, -2.0),
                max: vec3(1.0, 1.0, -1.0),
            },
            &plane,
        );
        assert_eq!(front, 1);
    }

    #[test]
    fn mat4_helpers_work() {
        let identity = identity_mat4();
        let m = perspective_mat4(90.0, 1.0, 1.0, 100.0);
        assert_eq!(m[11], -1.0);
        assert!(m[5] > 0.0);
        assert_eq!(multiply_mat4(identity, m), m);
        let view = look_at_mat4(
            vec3(0.0, 0.0, 0.0),
            vec3(0.0, 0.0, -1.0),
            vec3(0.0, 1.0, 0.0),
        );
        assert_eq!(view, identity_mat4());
    }

    #[test]
    fn lerp_angle_helpers_wrap_shortest_path() {
        assert!((lerp_angle(350.0, 10.0, 0.5) - 360.0).abs() < 1e-4);
        assert!((lerp_angle_rule(350.0, 10.0, 0.5, LerpAngleRule::Delta) - 360.0).abs() < 1e-4);
        let wrapped = lerp_angles_wrapped(vec3(350.0, 0.0, 0.0), vec3(10.0, 0.0, 0.0), 0.5);
        assert!((wrapped.x - 360.0).abs() < 1e-4);
    }

    #[test]
    fn donor_concat_identity() {
        let identity = [
            vec3(1.0, 0.0, 0.0),
            vec3(0.0, 1.0, 0.0),
            vec3(0.0, 0.0, 1.0),
        ];
        let m = [
            vec3(1.0, 2.0, 3.0),
            vec3(4.0, 5.0, 6.0),
            vec3(7.0, 8.0, 9.0),
        ];
        assert_eq!(donor_concat_rotations(identity, m), m);
        assert_eq!(donor_concat_rotations(m, identity), m);
    }

    #[test]
    fn donor_rotate_quarter_turn() {
        // Rotating (1,0,0) by 90 degrees about +z gives (0,1,0) up to fround.
        let out = donor_rotate_point_around_vector(vec3(0.0, 0.0, 1.0), vec3(1.0, 0.0, 0.0), 90.0);
        assert!(out.x.abs() < 1e-6, "x={}", out.x);
        assert!((out.y - 1.0).abs() < 1e-6, "y={}", out.y);
        assert!(out.z.abs() < 1e-6, "z={}", out.z);
    }
}

/// `Float32VectorView` in `src/core/math.ts`: shared guest storage keeps
/// overlapping vectors and binary32 writes observable.
#[derive(Clone, Debug)]
pub struct Float32VectorView {
    bytes: [u8; 12],
}

impl Float32VectorView {
    pub fn new(bytes: [u8; 12]) -> Self {
        Self { bytes }
    }

    pub fn zeroed() -> Self {
        Self { bytes: [0u8; 12] }
    }

    pub fn from_vec3(x: f32, y: f32, z: f32) -> Self {
        let mut view = Self::zeroed();
        view.set_x(x);
        view.set_y(y);
        view.set_z(z);
        view
    }

    pub fn bytes(&self) -> &[u8; 12] {
        &self.bytes
    }

    pub fn get_x(&self) -> f32 {
        f32::from_le_bytes([self.bytes[0], self.bytes[1], self.bytes[2], self.bytes[3]])
    }
    pub fn set_x(&mut self, value: f32) {
        self.bytes[0..4].copy_from_slice(&value.to_le_bytes());
    }
    pub fn get_y(&self) -> f32 {
        f32::from_le_bytes([self.bytes[4], self.bytes[5], self.bytes[6], self.bytes[7]])
    }
    pub fn set_y(&mut self, value: f32) {
        self.bytes[4..8].copy_from_slice(&value.to_le_bytes());
    }
    pub fn get_z(&self) -> f32 {
        f32::from_le_bytes([self.bytes[8], self.bytes[9], self.bytes[10], self.bytes[11]])
    }
    pub fn set_z(&mut self, value: f32) {
        self.bytes[8..12].copy_from_slice(&value.to_le_bytes());
    }

    pub fn to_vec3(&self) -> Vec3 {
        vec3(self.get_x(), self.get_y(), self.get_z())
    }

    /// 12-byte guest fit check (`data.byteLength - 12`).
    pub fn fits_within(byte_length: usize, byte_offset: usize) -> bool {
        byte_offset <= byte_length.saturating_sub(12)
    }
}

impl Default for Float32VectorView {
    fn default() -> Self {
        Self::zeroed()
    }
}

/// `mutableVec3` in `src/core/math.ts`.
pub fn mutable_vec3(x: f32, y: f32, z: f32) -> Float32VectorView {
    Float32VectorView::from_vec3(x, y, z)
}

/// Donor rule identifiers for the Q1/Q2 donors.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DonorProfile {
    Q1,
    Q2,
}

/// `donorAngleVectors` in `src/core/math.ts` (donor rule, null outputs reuse scratch).
pub fn donor_angle_vectors(
    angles: Vec3,
    forward: Option<&mut MutableVec3>,
    right: Option<&mut MutableVec3>,
    up: Option<&mut MutableVec3>,
) {
    let mut scratch_f = MutableVec3 {
        x: 0.0,
        y: 0.0,
        z: 0.0,
    };
    let mut scratch_r = MutableVec3 {
        x: 0.0,
        y: 0.0,
        z: 0.0,
    };
    let mut scratch_u = MutableVec3 {
        x: 0.0,
        y: 0.0,
        z: 0.0,
    };
    angle_vectors_rule_into(
        forward.unwrap_or(&mut scratch_f),
        right.unwrap_or(&mut scratch_r),
        up.unwrap_or(&mut scratch_u),
        angles,
        AngleMathRule::Donor,
    );
}

/// Q1/Q2 donor math preset selector: Q1 and Q2 share the donor rule but keep
/// distinct profiles for later numeric gating.
pub fn donor_profile_rule(profile: DonorProfile) -> AngleMathRule {
    match profile {
        DonorProfile::Q1 => AngleMathRule::Donor,
        DonorProfile::Q2 => AngleMathRule::Donor,
    }
}

#[cfg(test)]
mod float32_vector_view_tests {
    use super::*;

    #[test]
    fn view_roundtrips_binary32() {
        let mut view = Float32VectorView::from_vec3(1.5, -2.5, 3.25);
        assert_eq!(view.get_x(), 1.5);
        assert_eq!(view.get_y(), -2.5);
        assert_eq!(view.get_z(), 3.25);
        assert_eq!(view.to_vec3(), vec3(1.5, -2.5, 3.25));
        view.set_x(4.0);
        assert_eq!(view.get_x(), 4.0);
        assert_eq!(mutable_vec3(0.0, 0.0, 0.0).to_vec3(), vec3(0.0, 0.0, 0.0));
    }

    #[test]
    fn fits_requires_twelve_bytes() {
        assert!(Float32VectorView::fits_within(12, 0));
        assert!(Float32VectorView::fits_within(20, 8));
        assert!(!Float32VectorView::fits_within(11, 0));
        assert!(!Float32VectorView::fits_within(20, 9));
    }

    #[test]
    fn donor_presets_agree() {
        assert_eq!(donor_profile_rule(DonorProfile::Q1), AngleMathRule::Donor);
        assert_eq!(donor_profile_rule(DonorProfile::Q2), AngleMathRule::Donor);
        let mut forward = MutableVec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        };
        let mut right = MutableVec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        };
        let mut up = MutableVec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        };
        donor_angle_vectors(
            vec3(0.0, 0.0, 0.0),
            Some(&mut forward),
            Some(&mut right),
            Some(&mut up),
        );
        assert!((forward.x - 1.0).abs() < 1e-6);
    }
}
