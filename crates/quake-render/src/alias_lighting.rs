// SPDX-License-Identifier: GPL-2.0-or-later
//! Alias lighting rules from Quake II gl_mesh.c (port of
//! `src/render/scene/models/lighting.ts`). All math is f64 like the TS
//! source, with `Math.fround` applied at the same points (the Q1 shadow
//! helpers and the light fractions).

use crate::vmath::Vec3f64;

/// `Q2_SHELL_MASK` in `render/scene/models/lighting.ts`.
pub const Q2_SHELL_MASK: i64 = 1024 | 2048 | 4096 | 65536 | 131072;

fn v3(x: f64, y: f64, z: f64) -> Vec3f64 {
    Vec3f64 { x, y, z }
}

fn fround(value: f64) -> f64 {
    value as f32 as f64
}

/// `q2ShellColor` in `render/scene/models/lighting.ts`.
pub fn q2_shell_color(flags: i64) -> Option<Vec3f64> {
    if flags & Q2_SHELL_MASK == 0 {
        return None;
    }
    let red = flags & 1024 != 0;
    let green = flags & 2048 != 0;
    let blue = flags & 4096 != 0;
    let double = flags & 65536 != 0;
    let half = flags & 131072 != 0;
    if red && green && blue {
        return Some(v3(1.0, 1.0, 1.0));
    }
    if red {
        return Some(v3(1.0, 0.0, if blue || double { 1.0 } else { 0.0 }));
    }
    if blue {
        return Some(v3(0.0, if double { 1.0 } else { 0.0 }, 1.0));
    }
    if double {
        return Some(v3(0.9, 0.7, 0.0));
    }
    Some(v3(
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

/// `q2AliasLight` in `render/scene/models/lighting.ts`.
pub fn q2_alias_light(
    flags: i64,
    sampled: Vec3f64,
    time_seconds: f64,
    monochrome: bool,
    infrared: bool,
) -> Vec3f64 {
    let shell = q2_shell_color(flags);
    let mut light = shell.unwrap_or_else(|| {
        if flags & 8 != 0 {
            v3(1.0, 1.0, 1.0)
        } else {
            sampled
        }
    });
    if shell.is_none() && flags & 8 == 0 && monochrome {
        let value = light.x.max(light.y).max(light.z);
        light = v3(value, value, value);
    }
    if flags & 1 != 0 && light.x <= 0.1 && light.y <= 0.1 && light.z <= 0.1 {
        light = v3(0.1, 0.1, 0.1);
    }
    if flags & 512 != 0 {
        let pulse = 0.1 * (time_seconds * 7.0).sin();
        light = v3(
            (light.x * 0.8).max(light.x + pulse),
            (light.y * 0.8).max(light.y + pulse),
            (light.z * 0.8).max(light.z + pulse),
        );
    }
    if infrared && flags & 32768 != 0 {
        v3(1.0, 0.0, 0.0)
    } else {
        light
    }
}

/// `aliasShadowPoint` in `render/scene/models/lighting.ts`: Q2 projects the
/// alias shadow in model space onto the sampled world floor.
pub fn alias_shadow_point(
    point: Vec3f64,
    shade_vector: Vec3f64,
    entity_height: f64,
    floor_height: f64,
) -> Vec3f64 {
    let height = entity_height - floor_height;
    v3(
        point.x - shade_vector.x * (point.z + height),
        point.y - shade_vector.y * (point.z + height),
        -height + 1.0,
    )
}

/// `q1AliasShadowPoint` in `render/scene/models/lighting.ts`: GLQuake
/// GL_DrawAliasShadow keeps its model-space float stores before the entity
/// transform.
pub fn q1_alias_shadow_point(
    point: Vec3f64,
    shade_vector: Vec3f64,
    entity_height: f64,
    floor_height: f64,
) -> Vec3f64 {
    let height = fround(entity_height - floor_height);
    let elevation = fround(point.z + height);
    v3(
        fround(point.x - fround(shade_vector.x * elevation)),
        fround(point.y - fround(shade_vector.y * elevation)),
        fround(-height + 1.0),
    )
}

/// `q1AliasShadowDirection` in `render/scene/models/lighting.ts`.
pub fn q1_alias_shadow_direction(yaw: f64) -> Vec3f64 {
    let angle = fround(yaw);
    let x = fround((-angle).cos());
    let y = fround((-angle).sin());
    let length = fround((fround(x * x) + fround(y * y) + 1.0).sqrt());
    let inverse = fround(1.0 / length);
    v3(fround(x * inverse), fround(y * inverse), inverse)
}

/// `Q2FragmentLight` shadow kind (occlusion mode of the light).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LightShadowKind {
    None,
    Equirect,
    Cube,
}

/// `Q2FragmentLight` in `contracts/render.ts` (lighting-relevant subset).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FragmentLight {
    pub origin: Vec3f64,
    pub radius: f64,
    pub color: Vec3f64,
    pub shadow_kind: LightShadowKind,
}

/// `Q2ModelShadowLight` in `contracts/render.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ModelShadowLight {
    pub origin: Vec3f64,
    pub radius: f64,
    pub fraction: Vec3f64,
}

/// `aliasShadowLightFractions` in `render/scene/models/lighting.ts`: the
/// reference port gl_mesh.ts enhancement removes only each occluded light's
/// share.
pub fn alias_shadow_light_fractions(
    origin: Vec3f64,
    shade: Vec3f64,
    lights: &[FragmentLight],
    modulate: f64,
    monochrome: bool,
) -> Vec<ModelShadowLight> {
    let mut result = Vec::new();
    let share = |contribution: f64, channel: f64| -> f64 {
        if channel > 0.0 && contribution > 0.0 {
            (contribution / channel).min(1.0)
        } else {
            0.0
        }
    };
    for light in lights {
        if light.shadow_kind == LightShadowKind::None {
            continue;
        }
        let dx = origin.x - light.origin.x;
        let dy = origin.y - light.origin.y;
        let dz = origin.z - light.origin.z;
        let amount = ((light.radius - (dx * dx + dy * dy + dz * dz).sqrt()) / 256.0) * modulate;
        if amount <= 0.0 {
            continue;
        }
        let mut r = amount * light.color.x;
        let mut g = amount * light.color.y;
        let mut b = amount * light.color.z;
        if monochrome {
            let max = r.max(g).max(b);
            r = max;
            g = max;
            b = max;
        }
        let fraction = v3(
            fround(share(r, shade.x)),
            fround(share(g, shade.y)),
            fround(share(b, shade.z)),
        );
        if fraction.x <= 0.0 && fraction.y <= 0.0 && fraction.z <= 0.0 {
            continue;
        }
        result.push(ModelShadowLight {
            origin: light.origin,
            radius: light.radius,
            fraction,
        });
    }
    result
}

/// `aliasShadeDivisor` in `render/scene/models/lighting.ts`: alias shadedots
/// and skinned mesh lighting can multiply the shade by at most two.
pub fn alias_shade_divisor(shade: Vec3f64) -> f64 {
    (shade.x.max(shade.y).max(shade.z) * 2.0).max(1.0)
}

#[cfg(test)]
mod tests;
