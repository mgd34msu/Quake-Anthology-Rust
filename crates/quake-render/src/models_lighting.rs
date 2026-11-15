// SPDX-License-Identifier: GPL-2.0-or-later
//! Alias lighting rules from Quake II gl_mesh.c.
//! Port of `src/render/scene/models/lighting.ts`.

use crate::submissions::{Q2FragmentLight, Q2ModelShadowLight};
use crate::vmath::Vec3f64;

fn fround(value: f64) -> f64 {
    value as f32 as f64
}

/// `Q2_SHELL_MASK` in `render/scene/models/lighting.ts`.
pub const Q2_SHELL_MASK: u64 = 1024 | 2048 | 4096 | 65536 | 131072;

/// `q2ShellColor` in `render/scene/models/lighting.ts` (gl_mesh.c).
pub fn q2_shell_color(flags: u64) -> Option<Vec3f64> {
    if (flags & Q2_SHELL_MASK) == 0 {
        return None;
    }
    let red = (flags & 1024) != 0;
    let green = (flags & 2048) != 0;
    let blue = (flags & 4096) != 0;
    let doubled = (flags & 65536) != 0;
    let half = (flags & 131072) != 0;
    if red && green && blue {
        return Some(vec3_1(1.0, 1.0, 1.0));
    }
    if red {
        return Some(vec3_1(1.0, 0.0, if blue || doubled { 1.0 } else { 0.0 }));
    }
    if blue {
        return Some(vec3_1(0.0, if doubled { 1.0 } else { 0.0 }, 1.0));
    }
    if doubled {
        return Some(vec3_1(0.9, 0.7, 0.0));
    }
    Some(vec3_1(
        if half { 0.56 } else { 0.0 },
        if green {
            1.0
        } else if half {
            0.59
        } else {
            0.0
        },
        if half { 0.45 } else { 0.0 },
    ))
}

fn vec3_1(x: f64, y: f64, z: f64) -> Vec3f64 {
    Vec3f64 { x, y, z }
}

/// `q2AliasLight` in `render/scene/models/lighting.ts` (gl_mesh.c).
pub fn q2_alias_light(
    flags: u64,
    sampled: Vec3f64,
    time_seconds: f64,
    monochrome: bool,
    infrared: bool,
) -> Vec3f64 {
    let shell = q2_shell_color(flags);
    let mut light = match shell {
        Some(color) => color,
        None => {
            if (flags & 8) != 0 {
                Vec3f64 {
                    x: 1.0,
                    y: 1.0,
                    z: 1.0,
                }
            } else {
                sampled
            }
        }
    };
    if shell.is_none() && (flags & 8) == 0 && monochrome {
        let value = light.x.max(light.y).max(light.z);
        light = Vec3f64 {
            x: value,
            y: value,
            z: value,
        };
    }
    if (flags & 1) != 0 && light.x <= 0.1 && light.y <= 0.1 && light.z <= 0.1 {
        light = Vec3f64 {
            x: 0.1,
            y: 0.1,
            z: 0.1,
        };
    }
    if (flags & 512) != 0 {
        let pulse = 0.1 * (time_seconds * 7.0).sin();
        light = Vec3f64 {
            x: (light.x * 0.8).max(light.x + pulse),
            y: (light.y * 0.8).max(light.y + pulse),
            z: (light.z * 0.8).max(light.z + pulse),
        };
    }
    if infrared && (flags & 32768) != 0 {
        return vec3_1(1.0, 0.0, 0.0);
    }
    light
}

/// Q2 projects the alias shadow in model space onto the sampled world floor.
pub fn alias_shadow_point(
    point: Vec3f64,
    shade_vector: Vec3f64,
    entity_height: f64,
    floor_height: f64,
) -> Vec3f64 {
    let height = entity_height - floor_height;
    Vec3f64 {
        x: point.x - shade_vector.x * (point.z + height),
        y: point.y - shade_vector.y * (point.z + height),
        z: -height + 1.0,
    }
}

/// GLQuake GL_DrawAliasShadow keeps its model-space float stores before the
/// entity transform.
pub fn q1_alias_shadow_point(
    point: Vec3f64,
    shade_vector: Vec3f64,
    entity_height: f64,
    floor_height: f64,
) -> Vec3f64 {
    let height = fround(entity_height - floor_height);
    let elevation = fround(point.z + height);
    Vec3f64 {
        x: fround(point.x - fround(shade_vector.x * elevation)),
        y: fround(point.y - fround(shade_vector.y * elevation)),
        z: fround(-height + 1.0),
    }
}

pub fn q1_alias_shadow_direction(yaw: f64) -> Vec3f64 {
    let angle = fround(yaw);
    let x = fround((-angle).cos());
    let y = fround((-angle).sin());
    let length = fround((fround(fround(x * x) + fround(y * y)) + 1.0).sqrt());
    let inverse = fround(1.0 / length);
    Vec3f64 {
        x: fround(x * inverse),
        y: fround(y * inverse),
        z: inverse,
    }
}

pub fn alias_shadow_light_fractions(
    origin: Vec3f64,
    shade: Vec3f64,
    lights: &[Q2FragmentLight],
    modulate: f64,
    monochrome: bool,
) -> Vec<Q2ModelShadowLight> {
    let mut result: Vec<Q2ModelShadowLight> = Vec::new();
    let share = |contribution: f64, channel: f64| -> f64 {
        if channel > 0.0 && contribution > 0.0 {
            (contribution / channel).min(1.0)
        } else {
            0.0
        }
    };
    for light in lights {
        if light.shadow == crate::submissions::Q2ShadowProjection::None {
            continue;
        }
        let dx = origin.x - f64::from(light.origin.x);
        let dy = origin.y - f64::from(light.origin.y);
        let dz = origin.z - f64::from(light.origin.z);
        let distance = (dx * dx + dy * dy + dz * dz).sqrt();
        let amount = ((light.radius - distance) / 256.0) * modulate;
        if amount <= 0.0 {
            continue;
        }
        let mut r = amount * f64::from(light.color.x);
        let mut g = amount * f64::from(light.color.y);
        let mut b = amount * f64::from(light.color.z);
        if monochrome {
            let peak = r.max(g).max(b);
            r = peak;
            g = peak;
            b = peak;
        }
        let fraction = quake_contracts::math::Vec3 {
            x: fround(share(r, shade.x)) as f32,
            y: fround(share(g, shade.y)) as f32,
            z: fround(share(b, shade.z)) as f32,
        };
        if fraction.x <= 0.0 && fraction.y <= 0.0 && fraction.z <= 0.0 {
            continue;
        }
        result.push(Q2ModelShadowLight {
            origin: light.origin,
            radius: light.radius,
            fraction,
            shadow: light.shadow.clone(),
        });
    }
    result
}

/// Alias shadedots and skinned mesh lighting can multiply the shade by at
/// most two.
pub fn alias_shade_divisor(shade: Vec3f64) -> f64 {
    1.0_f64.max(shade.x.max(shade.y).max(shade.z) * 2.0)
}

#[cfg(test)]
mod tests;
