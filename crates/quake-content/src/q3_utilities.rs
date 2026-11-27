// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 utilities kernels. Pure core of
//! `src/content/q3/base/game/utilities.ts` (g_utils.c): temp rings,
//! configstrings, target picking, and direction conversion.

use crate::game_state::GameEntity;
use crate::q3_bot_debug::BotDebugPolygons;

pub const TEMP_RING_SLOTS: usize = 8;
pub const TEMP_STRING_BYTES: usize = 32;
pub const MAX_CONFIGSTRINGS: i32 = 1024;
pub const MODEL_START: i32 = 32;
pub const SOUND_START: i32 = 288;
pub const CONFIG_RANGE: i32 = 256;
pub const RESERVED_INDEX: i32 = 0;
pub const PICK_TARGET_CAP: usize = 32;
pub const DEBUG_LINE_DOT: f64 = 0.99;

pub fn f(x: f64) -> f64 {
    (x as f32) as f64 as f32 as f64
}

/// Temp vector ring next index.
pub fn next_temp_vector(index: usize) -> usize {
    (index + 1) & 7
}

/// Temp string ring next index.
pub fn next_temp_string(index: usize) -> usize {
    (index + 1) & 7
}

/// Configstring search: index of a stored value, or 0 when absent.
/// The first empty entry ends the search.
pub fn find_configstring(
    stored: &[String],
    start: i32,
    maximum: i32,
    wanted: &str,
) -> Option<usize> {
    let mut index = 1usize;
    while index < maximum as usize {
        let value = stored.get((start + index as i32) as usize);
        match value {
            Some(text) if !text.is_empty() => {
                let cut: String = text.chars().take(1023).collect();
                if cut == wanted {
                    return Some(index);
                }
            }
            _ => return None,
        }
        index += 1;
    }
    None
}

/// Model configstring range start.
pub fn model_range_start() -> i32 {
    MODEL_START
}

/// Sound configstring range start.
pub fn sound_range_start() -> i32 {
    SOUND_START
}

/// ASCII fold: truncate at NUL, lowercase A-Z.
pub fn ascii_fold(value: &str) -> String {
    let nul = value.find('\0').unwrap_or(value.len());
    value[..nul]
        .chars()
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

/// Debug-line cross axis: x-axis when the direction is near-vertical.
pub fn debug_cross(direction: [f64; 3]) -> [f64; 3] {
    let dot = direction[2];
    if f(dot) > f(DEBUG_LINE_DOT) || f(dot) < f(-DEBUG_LINE_DOT) {
        [1.0, 0.0, 0.0]
    } else {
        [direction[1] * 1.0 - 0.0, 0.0 - direction[0] * 1.0, 0.0]
    }
}

/// Move direction: vertical -1 goes up, -2 goes down, else the
/// QVM angle-vector forward; the angles out-parameter zeroes.
pub fn move_direction(angles: [f64; 3]) -> ([f64; 3], [f64; 3]) {
    use quake_contracts::math::Vec3;
    let vertical = angles[0] == 0.0 && angles[2] == 0.0;
    let direction = if vertical && angles[1] == -1.0 {
        [0.0, 0.0, 1.0]
    } else if vertical && angles[1] == -2.0 {
        [0.0, 0.0, -1.0]
    } else {
        let forward = quake_core::math::qvm_angle_vectors(Vec3 {
            x: angles[0] as f32,
            y: angles[1] as f32,
            z: angles[2] as f32,
        })
        .forward;
        [forward.x as f64, forward.y as f64, forward.z as f64]
    };
    (direction, [0.0, 0.0, 0.0])
}

/// Target choice from a random nonnegative integer.
pub fn pick_choice(random: i32, count: usize) -> usize {
    random.rem_euclid(count as i32) as usize
}

/// `ConfigStringStore`: `get`/`set` over configstring indices.
pub trait ConfigStringStore {
    fn get(&self, index: i32) -> String;
    fn set(&mut self, index: i32, value: &str);
}

/// `EntityStringField`: the `string | null` keys of `GameEntity`
/// (in `GameEntity` declaration order).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EntityStringField {
    Classname,
    Model,
    Model2,
    Message,
    Target,
    Targetname,
    Team,
    TargetShaderName,
    TargetShaderNewName,
}

impl EntityStringField {
    /// The field's value on an entity (`None` when unset).
    pub fn get(self, entity: &GameEntity) -> Option<&str> {
        match self {
            EntityStringField::Classname => entity.classname.as_deref(),
            EntityStringField::Model => entity.model.as_deref(),
            EntityStringField::Model2 => entity.model2.as_deref(),
            EntityStringField::Message => entity.message.as_deref(),
            EntityStringField::Target => entity.target.as_deref(),
            EntityStringField::Targetname => entity.targetname.as_deref(),
            EntityStringField::Team => entity.team.as_deref(),
            EntityStringField::TargetShaderName => entity.target_shader_name.as_deref(),
            EntityStringField::TargetShaderNewName => entity.target_shader_new_name.as_deref(),
        }
    }
}

/// `debugLine`: submit the four-point line quad to the polygon host.
pub fn debug_line(
    start: [f64; 3],
    end: [f64; 3],
    color: u32,
    polygons: &impl BotDebugPolygons,
) -> i32 {
    use quake_contracts::math::Vec3;
    use quake_core::math::{add3, cross3, dot3, normalize3, scale3, sub3};
    let to_vec = |point: [f64; 3]| Vec3 {
        x: point[0] as f32,
        y: point[1] as f32,
        z: point[2] as f32,
    };
    let from_vec = |point: Vec3| [point.x as f64, point.y as f64, point.z as f64];
    let start_vec = to_vec(start);
    let end_vec = to_vec(end);
    let direction = normalize3(sub3(end_vec, start_vec));
    let up = Vec3 {
        x: 0.0,
        y: 0.0,
        z: 1.0,
    };
    let dot = dot3(direction, up);
    let axis = if f(dot as f64) > f(DEBUG_LINE_DOT) || f(dot as f64) < f(-DEBUG_LINE_DOT) {
        Vec3 {
            x: 1.0,
            y: 0.0,
            z: 0.0,
        }
    } else {
        cross3(direction, up)
    };
    let cross = normalize3(axis);
    let points = [
        from_vec(add3(start_vec, scale3(cross, 2.0))),
        from_vec(add3(start_vec, scale3(cross, -2.0))),
        from_vec(add3(end_vec, scale3(cross, -2.0))),
        from_vec(add3(end_vec, scale3(cross, 2.0))),
    ];
    polygons.create(color, 4, &points)
}
