// SPDX-License-Identifier: GPL-2.0-or-later
//! BSP light-grid loading and entity lighting.
//! Port of `src/materials/q3-lighting.ts` (renderer/tr_bsp.c and
//! renderer/tr_light.c).

use crate::vmath::{Vec2f64, Vec3f64};
use quake_core::renderer_math::renderer_sine;

/// `Q3LightGridPoint` in `contracts/scene.ts` (staged; the scene
/// contracts slice lands later).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Q3LightGridPoint {
    pub ambient: Vec3f64,
    pub directed: Vec3f64,
    pub lat_long: Vec2f64,
}

/// Light-grid input carried by `LightingMap` in `materials/q3-lighting.ts`.
/// Entity records keep insertion order like the TS `ReadonlyMap`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LightingMap {
    pub light_grid: Vec<Q3LightGridPoint>,
    pub models: Vec<quake_contracts::math::Bounds>,
    pub entity_records: Vec<Vec<(String, String)>>,
}

pub const RF_MINLIGHT: i32 = 1;
pub const RF_LIGHTING_ORIGIN: i32 = 128;

const RF_FIRST_PERSON: i32 = 4;

/// `LightGrid` in `materials/q3-lighting.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct LightGrid {
    pub origin: Vec3f64,
    pub size: Vec3f64,
    pub inverse_size: Vec3f64,
    /// Sample counts, with X varying fastest in samples.
    pub bounds: Vec3f64,
    pub samples: Vec<Q3LightGridPoint>,
}

/// `LightingScales` in `materials/q3-lighting.ts`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LightingScales {
    pub ambient_scale: f64,
    pub directed_scale: f64,
}

/// `LightingSample` in `materials/q3-lighting.ts`. RGB in source byte
/// units, not normalized to 0..1.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LightingSample {
    pub ambient_light: Vec3f64,
    pub directed_light: Vec3f64,
    pub light_dir: Vec3f64,
}

/// `EntityLighting` in `materials/q3-lighting.ts`. `light_dir` is in
/// entity-local space; `ambient_light_int` is the unsigned RGBA packet.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct EntityLighting {
    pub ambient_light: Vec3f64,
    pub directed_light: Vec3f64,
    pub light_dir: Vec3f64,
    pub ambient_light_int: u32,
}

/// `LightingEntity` in `materials/q3-lighting.ts`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LightingEntity {
    pub origin: Vec3f64,
    pub lighting_origin: Vec3f64,
    pub axis: [Vec3f64; 3],
    pub render_flags: i32,
}

/// `DynamicLight` in `materials/q3-lighting.ts`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct DynamicLight {
    pub origin: Vec3f64,
    pub radius: f64,
    pub color: Vec3f64,
    /// RE_AddLightToScene is modulative; RE_AddAdditiveLightToScene sets this.
    pub additive: bool,
}

/// `EntityLightingState` in `materials/q3-lighting.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct EntityLightingState {
    pub ambient_scale: f64,
    pub directed_scale: f64,
    pub grid: Option<LightGrid>,
    pub no_world_model: bool,
    pub identity_light: f64,
    pub identity_light_byte: f64,
    pub sun_direction: Vec3f64,
    pub dynamic_lights: Vec<DynamicLight>,
}

fn fround(value: f64) -> f64 {
    value as f32 as f64
}

fn vec3(x: f64, y: f64, z: f64) -> Vec3f64 {
    Vec3f64 {
        x: fround(x),
        y: fround(y),
        z: fround(z),
    }
}

fn add3(a: Vec3f64, b: Vec3f64) -> Vec3f64 {
    vec3(a.x + b.x, a.y + b.y, a.z + b.z)
}

fn sub3(a: Vec3f64, b: Vec3f64) -> Vec3f64 {
    vec3(a.x - b.x, a.y - b.y, a.z - b.z)
}

fn scale3(value: Vec3f64, scale: f64) -> Vec3f64 {
    vec3(value.x * scale, value.y * scale, value.z * scale)
}

fn dot3(a: Vec3f64, b: Vec3f64) -> f64 {
    fround(fround(fround(a.x * b.x) + fround(a.y * b.y)) + fround(a.z * b.z))
}

fn length3(value: Vec3f64) -> f64 {
    fround(dot3(value, value).sqrt())
}

fn normalize3(value: Vec3f64) -> Vec3f64 {
    let length = length3(value);
    if length == 0.0 {
        return vec3(value.x, value.y, value.z);
    }
    scale3(value, fround(1.0 / length))
}

fn normalize3_or_zero(value: Vec3f64) -> Vec3f64 {
    let length = length3(value);
    if length == 0.0 {
        return vec3(0.0, 0.0, 0.0);
    }
    scale3(value, fround(1.0 / length))
}

fn multiply_add(a: Vec3f64, factor: f64, b: Vec3f64) -> Vec3f64 {
    add3(a, scale3(b, factor))
}

/// JS `ToInt32` (modulo 2^32), used by the `<<` shifts in this module.
fn to_int32(value: f64) -> i32 {
    if !value.is_finite() {
        return 0;
    }
    let mut remainder = value.trunc() % 4294967296.0;
    if remainder < 0.0 {
        remainder += 4294967296.0;
    }
    (remainder as i64) as i32
}

fn is_safe_integer(value: f64) -> bool {
    value.is_finite() && value.trunc() == value && value.abs() <= 9007199254740991.0
}

fn is_integer(value: f64) -> bool {
    value.is_finite() && value.trunc() == value
}

fn renderer_sine_f64(index: f64) -> f64 {
    if !is_safe_integer(index) || index < i32::MIN as f64 || index > i32::MAX as f64 {
        panic!("renderer sine index must be a signed 32-bit integer");
    }
    renderer_sine(index as i32) as f64
}

fn shifted_color(color: Vec3f64, shift: i32) -> Vec3f64 {
    let r = to_int32(color.x).wrapping_shl(shift as u32);
    let g = to_int32(color.y).wrapping_shl(shift as u32);
    let b = to_int32(color.z).wrapping_shl(shift as u32);
    if (r | g | b) <= 255 {
        return vec3(r as f64, g as f64, b as f64);
    }
    let maximum = r.max(g).max(b);
    // R_ColorShiftLightingBytes uses integer division, preserving color ratios.
    vec3(
        ((r as f64 * 255.0) / maximum as f64).trunc(),
        ((g as f64 * 255.0) / maximum as f64).trunc(),
        ((b as f64 * 255.0) / maximum as f64).trunc(),
    )
}

fn grid_float(token: &str) -> f64 {
    let value = token.trim().to_lowercase();
    let unsigned = value
        .strip_prefix('+')
        .or_else(|| value.strip_prefix('-'))
        .unwrap_or(value.as_str());
    if !unsigned.starts_with("0x") {
        // JS Number.parseFloat accepts a trailing decimal point ("12." == 12).
        let decimal = value.strip_suffix('.').unwrap_or(value.as_str());
        return fround(decimal.parse::<f64>().unwrap_or(f64::NAN));
    }
    let exponent_index = value.find('p');
    let mantissa_raw = match exponent_index {
        Some(index) => &value[..index],
        None => value.as_str(),
    };
    let mantissa_text = mantissa_raw
        .strip_prefix('+')
        .or_else(|| mantissa_raw.strip_prefix('-'))
        .unwrap_or(mantissa_raw)
        .strip_prefix("0x")
        .expect("hex prefix");
    let exponent = match exponent_index {
        Some(index) => value[index + 1..].parse::<f64>().unwrap_or(f64::NAN),
        None => 0.0,
    };
    let dot = mantissa_text.find('.');
    let fractional_digits = match dot {
        Some(index) => mantissa_text.len() - index - 1,
        None => 0,
    };
    let sign = if value.starts_with('-') { -1.0 } else { 1.0 };
    let mut digits = String::with_capacity(mantissa_text.len());
    for c in mantissa_text.chars() {
        if c != '.' {
            digits.push(c);
        }
    }
    let mut mantissa = 0.0f64;
    for c in digits.chars() {
        mantissa = mantissa * 16.0 + c.to_digit(16).unwrap_or(0) as f64;
    }
    let scale = exponent - fractional_digits as f64 * 4.0;
    fround(sign * mantissa * scale.exp2())
}

/// Scans one `sscanf %f`-style number at the start of `rest` (no leading
/// whitespace), matching the TS worldGridSize grammar. Returns the token
/// length in bytes.
fn scan_grid_number(rest: &str) -> Option<usize> {
    let bytes = rest.as_bytes();
    let take = |mut i: usize, pred: &dyn Fn(u8) -> bool| -> usize {
        while bytes.get(i).is_some_and(|b| pred(*b)) {
            i += 1;
        }
        i
    };
    let mut cursor = 0usize;
    if bytes.get(cursor).is_some_and(|b| *b == b'+' || *b == b'-') {
        cursor += 1;
    }
    // Hex float: 0x mantissa with optional binary exponent.
    if rest[cursor..].len() >= 2 && rest[cursor..cursor + 2].eq_ignore_ascii_case("0x") {
        let int_end = take(cursor + 2, &|b: u8| b.is_ascii_hexdigit());
        let mut mantissa_end = int_end;
        let mut has_digits = int_end > cursor + 2;
        if bytes.get(int_end).is_some_and(|b| *b == b'.') {
            let frac_end = take(int_end + 1, &|b: u8| b.is_ascii_hexdigit());
            // `[\da-f]+\.?[\da-f]*` and `\.[\da-f]+`: the dot is part of
            // the token even without following digits.
            has_digits = has_digits || frac_end > int_end + 1;
            if has_digits {
                mantissa_end = frac_end.max(int_end + 1);
            }
        }
        if has_digits {
            let mut after = mantissa_end;
            if bytes.get(after).is_some_and(|b| *b == b'p' || *b == b'P') {
                let mut exp = after + 1;
                if bytes.get(exp).is_some_and(|b| *b == b'+' || *b == b'-') {
                    exp += 1;
                }
                let digits_end = take(exp, &|b: u8| b.is_ascii_digit());
                if digits_end > exp {
                    after = digits_end;
                }
            }
            return Some(after);
        }
        // "0x" without digits falls back to the decimal "0".
    }
    // Decimal float.
    {
        let int_end = take(cursor, &|b: u8| b.is_ascii_digit());
        let mut mantissa_end = int_end;
        let mut has_digits = int_end > cursor;
        if bytes.get(int_end).is_some_and(|b| *b == b'.') {
            let frac_end = take(int_end + 1, &|b: u8| b.is_ascii_digit());
            // `\d+\.?\d*` and `\.\d+`: the dot is part of the token
            // even without following digits.
            has_digits = has_digits || frac_end > int_end + 1;
            if has_digits {
                mantissa_end = frac_end.max(int_end + 1);
            }
        }
        if has_digits {
            let mut after = mantissa_end;
            if bytes.get(after).is_some_and(|b| *b == b'e' || *b == b'E') {
                let mut exp = after + 1;
                if bytes.get(exp).is_some_and(|b| *b == b'+' || *b == b'-') {
                    exp += 1;
                }
                let digits_end = take(exp, &|b: u8| b.is_ascii_digit());
                if digits_end > exp {
                    after = digits_end;
                }
            }
            return Some(after);
        }
    }
    let lowered = rest[cursor..].to_lowercase();
    for word in ["infinity", "inf", "nan"] {
        if lowered.starts_with(word) {
            return Some(cursor + word.len());
        }
    }
    None
}

fn world_grid_size(map: &LightingMap) -> Vec3f64 {
    let mut size = Vec3f64 {
        x: 64.0,
        y: 64.0,
        z: 128.0,
    };
    let worldspawn = match map.entity_records.first() {
        Some(entries) => entries,
        None => return size,
    };
    for (key, value) in worldspawn {
        if key.to_lowercase() != "gridsize" {
            continue;
        }
        let mut rest = value.as_str();
        // Like sscanf's three sequential conversions, a partial value
        // retains the remaining defaults.
        for axis in 0..3 {
            let trimmed = rest.trim_start();
            let token_end = match scan_grid_number(trimmed) {
                Some(end) => end,
                None => break,
            };
            let token = &trimmed[..token_end];
            let parsed = grid_float(token);
            match axis {
                0 => size.x = parsed,
                1 => size.y = parsed,
                _ => size.z = parsed,
            }
            rest = &trimmed[token_end..];
        }
    }
    size
}

fn grid_axis(minimum: f64, maximum: f64, size: f64) -> (f64, f64) {
    let origin = fround(size * fround(minimum / size).ceil());
    let end = fround(size * fround(maximum / size).floor());
    (
        origin,
        fround(fround(fround(end - origin) / size) + 1.0).trunc(),
    )
}

/// R_LoadEntities/R_LoadLightGrid. Copies and overbright-shifts both RGB triples.
pub fn prepare_light_grid(
    map: &LightingMap,
    map_overbright_bits: f64,
    overbright_bits: f64,
) -> (Option<LightGrid>, Vec<String>) {
    let shift = map_overbright_bits - overbright_bits;
    if !is_integer(map_overbright_bits)
        || !is_integer(overbright_bits)
        || shift < 0.0
        || shift > 15.0
    {
        panic!(
            "Light-grid overbright shift must be an integer in 0..15; other values have undefined source C shifts or overflow"
        );
    }
    let shift = shift as i32;
    let world = match map.models.first() {
        Some(model) => model,
        None => panic!("Light-grid loading requires BSP world model zero"),
    };
    let size = world_grid_size(map);
    if ![size.x, size.y, size.z]
        .iter()
        .all(|value| value.is_finite() && *value > 0.0)
    {
        return (
            None,
            vec!["Invalid worldspawn gridsize: dimensions must be finite and positive".to_string()],
        );
    }
    let (x_origin, x_count) = grid_axis(world.min.x as f64, world.max.x as f64, size.x);
    let (y_origin, y_count) = grid_axis(world.min.y as f64, world.max.y as f64, size.y);
    let (z_origin, z_count) = grid_axis(world.min.z as f64, world.max.z as f64, size.z);
    let count = x_count * y_count * z_count;
    if ![x_count, y_count, z_count]
        .iter()
        .all(|value| is_safe_integer(*value) && *value > 0.0)
        || !is_safe_integer(count)
    {
        return (
            None,
            vec!["Invalid light-grid bounds: no finite positive sample layout".to_string()],
        );
    }
    if map.light_grid.len() as f64 != count {
        return (
            None,
            vec![format!(
                "Light grid mismatch: expected {} samples, found {}",
                count as i64,
                map.light_grid.len()
            )],
        );
    }
    let samples: Vec<Q3LightGridPoint> = map
        .light_grid
        .iter()
        .map(|point| Q3LightGridPoint {
            ambient: shifted_color(point.ambient, shift),
            directed: shifted_color(point.directed, shift),
            lat_long: point.lat_long,
        })
        .collect();
    (
        Some(LightGrid {
            origin: vec3(x_origin, y_origin, z_origin),
            size,
            inverse_size: vec3(1.0 / size.x, 1.0 / size.y, 1.0 / size.z),
            bounds: vec3(x_count, y_count, z_count),
            samples,
        }),
        Vec::new(),
    )
}

fn sample_axis(coordinate: f64, inverse_size: f64, count: f64) -> (f64, f64) {
    let v = fround(coordinate * inverse_size);
    let position = v.floor();
    (
        0.0f64.max((count - 1.0).min(position)),
        fround(v - position),
    )
}

/// R_LightForPoint/R_SetupEntityLightingGrid. lightDir remains in world space.
pub fn light_for_point(
    grid: Option<&LightGrid>,
    point: Vec3f64,
    scales: &LightingScales,
) -> Option<LightingSample> {
    let grid = grid?;
    if ![point.x, point.y, point.z].iter().all(|v| v.is_finite()) {
        panic!("Light sample origin must be finite");
    }
    let relative = sub3(point, grid.origin);
    let (x_position, x_fraction) = sample_axis(relative.x, grid.inverse_size.x, grid.bounds.x);
    let (y_position, y_fraction) = sample_axis(relative.y, grid.inverse_size.y, grid.bounds.y);
    let (z_position, z_fraction) = sample_axis(relative.z, grid.inverse_size.z, grid.bounds.z);
    let mut ambient = vec3(0.0, 0.0, 0.0);
    let mut directed = vec3(0.0, 0.0, 0.0);
    let mut direction = vec3(0.0, 0.0, 0.0);
    let mut total_factor = 0.0f64;
    for i in 0..8 {
        let mut factor = if i & 1 != 0 {
            x_fraction
        } else {
            fround(1.0 - x_fraction)
        };
        factor = fround(
            factor
                * if i & 2 != 0 {
                    y_fraction
                } else {
                    fround(1.0 - y_fraction)
                },
        );
        factor = fround(
            factor
                * if i & 4 != 0 {
                    z_fraction
                } else {
                    fround(1.0 - z_fraction)
                },
        );
        let sx = x_position + (i & 1) as f64;
        let sy = y_position + ((i >> 1) & 1) as f64;
        let sz = z_position + ((i >> 2) & 1) as f64;
        // Source gridStep offsets can cross X/Y rows, including zero-weight corners.
        let mut index = sx + grid.bounds.x * (sy + grid.bounds.y * sz);
        if index >= grid.samples.len() as f64 {
            // Source reads past its allocation here. Retain the explicit replicated-edge
            // safety profile only for those undefined reads, not in-allocation aliases.
            index = (grid.bounds.x - 1.0).min(sx)
                + grid.bounds.x
                    * ((grid.bounds.y - 1.0).min(sy)
                        + grid.bounds.y * (grid.bounds.z - 1.0).min(sz));
        }
        let data = if index >= 0.0 && index == index.trunc() {
            grid.samples.get(index as usize)
        } else {
            None
        };
        let data = match data {
            Some(data) => data,
            None => panic!("Prepared light-grid sample layout is inconsistent"),
        };
        if data.ambient.x + data.ambient.y + data.ambient.z == 0.0 {
            continue;
        }
        total_factor = fround(total_factor + factor);
        ambient = multiply_add(ambient, factor, data.ambient);
        directed = multiply_add(directed, factor, data.directed);
        let latitude = data.lat_long.y * 4.0;
        let longitude = data.lat_long.x * 4.0;
        let normal = vec3(
            renderer_sine_f64(latitude + 256.0) * renderer_sine_f64(longitude),
            renderer_sine_f64(latitude) * renderer_sine_f64(longitude),
            renderer_sine_f64(longitude + 256.0),
        );
        direction = multiply_add(direction, factor, normal);
    }
    if total_factor > 0.0 && total_factor < 0.99 {
        let inverse_factor = fround(1.0 / total_factor);
        ambient = scale3(ambient, inverse_factor);
        directed = scale3(directed, inverse_factor);
    }
    Some(LightingSample {
        ambient_light: scale3(ambient, fround(scales.ambient_scale)),
        directed_light: scale3(directed, fround(scales.directed_scale)),
        light_dir: normalize3_or_zero(direction),
    })
}

/// R_SetupEntityLighting. The caller owns its once-per-entity/frame cache.
pub fn setup_entity_lighting(
    entity: &LightingEntity,
    state: &EntityLightingState,
    output: Option<EntityLighting>,
    diagnostics: Option<&mut dyn FnMut(String)>,
) -> EntityLighting {
    let mut output = output.unwrap_or_default();
    let origin = if entity.render_flags & RF_LIGHTING_ORIGIN != 0 {
        entity.lighting_origin
    } else {
        entity.origin
    };
    let fallback = fround(fround(state.identity_light) * 150.0);
    let scales = LightingScales {
        ambient_scale: state.ambient_scale,
        directed_scale: state.directed_scale,
    };
    let sample = if state.no_world_model {
        None
    } else {
        light_for_point(state.grid.as_ref(), origin, &scales)
    }
    .unwrap_or(LightingSample {
        ambient_light: vec3(fallback, fallback, fallback),
        directed_light: vec3(fallback, fallback, fallback),
        light_dir: vec3(
            state.sun_direction.x,
            state.sun_direction.y,
            state.sun_direction.z,
        ),
    });
    // The original has `if (1 /* renderfx & RF_MINLIGHT */)`: every entity gets it.
    let minimum = fround(fround(state.identity_light) * 32.0);
    let mut ambient = add3(sample.ambient_light, vec3(minimum, minimum, minimum));
    let mut directed = sample.directed_light;
    let mut direction = scale3(sample.light_dir, length3(directed));
    for light in &state.dynamic_lights {
        let relative = sub3(light.origin, origin);
        let distance = length3(relative).max(16.0);
        let power = fround(16.0 * fround(fround(light.radius) * fround(light.radius)));
        let attenuation = fround(power / fround(distance * distance));
        directed = multiply_add(directed, attenuation, light.color);
        direction = multiply_add(direction, attenuation, normalize3(relative));
    }
    ambient = vec3(
        ambient.x.min(state.identity_light_byte),
        ambient.y.min(state.identity_light_byte),
        ambient.z.min(state.identity_light_byte),
    );
    output.light_dir = sample.light_dir;
    output.ambient_light = ambient;
    output.directed_light = directed;
    if let Some(diagnostics) = diagnostics {
        if entity.render_flags & RF_FIRST_PERSON != 0 {
            // LogLight compares each float against the truncated integer and skips Z when Y wins.
            let mut max1 = output.ambient_light.x.trunc();
            let mut max2 = output.directed_light.x.trunc();
            if output.ambient_light.y > max1 {
                max1 = output.ambient_light.y.trunc();
            } else if output.ambient_light.z > max1 {
                max1 = output.ambient_light.z.trunc();
            }
            if output.directed_light.y > max2 {
                max2 = output.directed_light.y.trunc();
            } else if output.directed_light.z > max2 {
                max2 = output.directed_light.z.trunc();
            }
            diagnostics(format!("amb:{}  dir:{}\n", max1 as i64, max2 as i64));
        }
    }
    output.ambient_light_int = (to_int32(output.ambient_light.x) & 255
        | ((to_int32(output.ambient_light.y) & 255) << 8)
        | ((to_int32(output.ambient_light.z) & 255) << 16)
        | 0xff00_0000u32 as i32) as u32;
    direction = normalize3(direction);
    output.light_dir = vec3(
        dot3(direction, entity.axis[0]),
        dot3(direction, entity.axis[1]),
        dot3(direction, entity.axis[2]),
    );
    output
}
