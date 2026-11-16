// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 character resources. Pure core of
//! `src/content/q2/base/player/resources.ts`, `landmarks.ts`,
//! plus the live landmark probes with caller-supplied traces.

/// Character precache sounds (39).
pub const CHARACTER_SOUNDS: [&str; 39] = [
    "*death1.wav",
    "*death2.wav",
    "*death3.wav",
    "*death4.wav",
    "*fall1.wav",
    "*fall2.wav",
    "*gurp1.wav",
    "*gurp2.wav",
    "*jump1.wav",
    "*pain25_1.wav",
    "*pain25_2.wav",
    "*pain50_1.wav",
    "*pain50_2.wav",
    "*pain75_1.wav",
    "*pain75_2.wav",
    "*pain100_1.wav",
    "*pain100_2.wav",
    "player/fry.wav",
    "player/lava1.wav",
    "player/lava2.wav",
    "player/lava_in.wav",
    "player/burn1.wav",
    "player/burn2.wav",
    "player/drown1.wav",
    "player/gasp1.wav",
    "player/gasp2.wav",
    "player/watr_in.wav",
    "player/watr_out.wav",
    "player/watr_un.wav",
    "player/u_breath1.wav",
    "player/u_breath2.wav",
    "player/land1.wav",
    "misc/udeath.wav",
    "misc/h2ohit1.wav",
    "world/land.wav",
    "player/step1.wav",
    "player/step2.wav",
    "player/step3.wav",
    "player/step4.wav",
];
/// Character gib models.
pub const GIB_BASES: [&str; 7] = ["sm_meat", "arm", "bone", "bone2", "chest", "skull", "head2"];
/// Character gib model paths (`Q2_CHARACTER_MODELS`).
pub const CHARACTER_MODELS: [&str; 7] = [
    "models/objects/gibs/sm_meat/tris.md2",
    "models/objects/gibs/arm/tris.md2",
    "models/objects/gibs/bone/tris.md2",
    "models/objects/gibs/bone2/tris.md2",
    "models/objects/gibs/chest/tris.md2",
    "models/objects/gibs/skull/tris.md2",
    "models/objects/gibs/head2/tris.md2",
];

/// Gib model path.
pub fn gib_model(name: &str) -> String {
    format!("models/objects/gibs/{name}/tris.md2")
}
/// Is a gib base.
pub fn is_gib(name: &str) -> bool {
    GIB_BASES.contains(&name)
}
/// Character sound valid.
pub fn sound_valid(name: &str) -> bool {
    CHARACTER_SOUNDS.contains(&name)
}
/// Rotate a landmark vector: pitch on x, roll on z, yaw on y (degrees).
pub fn rotate_landmark(vector: [f64; 3], angles: [f64; 3]) -> [f64; 3] {
    let pitch = angles[0] * std::f64::consts::PI / 180.0;
    let roll = angles[2] * std::f64::consts::PI / 180.0;
    let yaw = angles[1] * std::f64::consts::PI / 180.0;
    let x = [
        vector[0],
        vector[1] * pitch.cos() - vector[2] * pitch.sin(),
        vector[1] * pitch.sin() + vector[2] * pitch.cos(),
    ];
    let y = [
        x[0] * roll.cos() + x[2] * roll.sin(),
        x[1],
        -x[0] * roll.sin() + x[2] * roll.cos(),
    ];
    [
        y[0] * yaw.cos() - y[1] * yaw.sin(),
        y[0] * yaw.sin() + y[1] * yaw.cos(),
        y[2],
    ]
}

fn axis_set(mut vector: [f64; 3], axis: usize, value: f64) -> [f64; 3] {
    vector[axis] = value;
    vector
}
fn add3(left: [f64; 3], right: [f64; 3]) -> [f64; 3] {
    [left[0] + right[0], left[1] + right[1], left[2] + right[2]]
}
fn sub3(left: [f64; 3], right: [f64; 3]) -> [f64; 3] {
    [left[0] - right[0], left[1] - right[1], left[2] - right[2]]
}

/// Contents mask for every stuck-player probe trace.
pub const LANDMARK_TRACE_MASK: i32 = 0x2010003;

/// One host trace request: box bounds swept from `start` to `end`,
/// ignoring the moving player's actor id.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LandmarkTraceRequest {
    pub start: [f64; 3],
    pub bounds_min: [f64; 3],
    pub bounds_max: [f64; 3],
    pub end: [f64; 3],
    pub ignore: i64,
    pub mask: i32,
}

/// One host trace answer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LandmarkTraceHit {
    pub start_solid: bool,
    pub end: [f64; 3],
}

/// `fixQ2StuckPlayer`: source p_move face probes, including the
/// final-unsorted-candidate quirk. Traces are caller-supplied.
pub fn fix_stuck_player(
    ignore: i64,
    origin: [f64; 3],
    bounds: ([f64; 3], [f64; 3]),
    mut trace: impl FnMut(LandmarkTraceRequest) -> LandmarkTraceHit,
) -> Option<[f64; 3]> {
    let mut probe = |start: [f64; 3], shape: ([f64; 3], [f64; 3]), end: [f64; 3]| {
        trace(LandmarkTraceRequest {
            start,
            bounds_min: shape.0,
            bounds_max: shape.1,
            end,
            ignore,
            mask: LANDMARK_TRACE_MASK,
        })
    };
    if !probe(origin, bounds, origin).start_solid {
        return Some(origin);
    }
    // Face order: z+, z-, x+, x-, y+, y- (axes x=0, y=1, z=2).
    let sides: [(usize, f64); 6] = [(2, 1.0), (2, -1.0), (0, 1.0), (0, -1.0), (1, 1.0), (1, -1.0)];
    let mut good: Vec<([f64; 3], f64)> = Vec::new();
    for (side_axis, side_sign) in sides {
        let component = if side_sign < 0.0 { bounds.0[side_axis] } else { bounds.1[side_axis] };
        let mut start = axis_set(origin, side_axis, origin[side_axis] + component);
        let face = (axis_set(bounds.0, side_axis, 0.0), axis_set(bounds.1, side_axis, 0.0));
        let mut hit = probe(start, face, start);
        let mut epsilon: Option<(usize, f64)> = None;
        if hit.start_solid {
            for axis in 0..3 {
                if axis == side_axis {
                    continue;
                }
                let positive = axis_set(start, axis, start[axis] + 1.0);
                let first = probe(positive, face, positive);
                if !first.start_solid {
                    start = positive;
                    hit = first;
                    epsilon = Some((axis, 1.0));
                    break;
                }
                let negative = axis_set(start, axis, start[axis] - 1.0);
                let second = probe(negative, face, negative);
                if !second.start_solid {
                    start = negative;
                    hit = second;
                    epsilon = Some((axis, -1.0));
                    break;
                }
            }
        }
        if hit.start_solid {
            continue;
        }
        let opposite_component = if side_sign < 0.0 { bounds.1[side_axis] } else { bounds.0[side_axis] };
        let mut opposite = axis_set(origin, side_axis, origin[side_axis] + opposite_component);
        if let Some((epsilon_axis, epsilon_distance)) = epsilon {
            opposite = axis_set(opposite, epsilon_axis, opposite[epsilon_axis] + epsilon_distance);
        }
        hit = probe(start, face, opposite);
        if hit.start_solid {
            continue;
        }
        let normal = axis_set([0.0, 0.0, 0.0], side_axis, side_sign);
        let delta = sub3(
            add3(hit.end, [normal[0] * 0.125, normal[1] * 0.125, normal[2] * 0.125]),
            opposite,
        );
        let mut position = add3(origin, delta);
        if let Some((epsilon_axis, epsilon_distance)) = epsilon {
            position = axis_set(position, epsilon_axis, position[epsilon_axis] + epsilon_distance);
        }
        if !probe(position, bounds, position).start_solid {
            good.push((position, delta[0] * delta[0] + delta[1] * delta[1] + delta[2] * delta[2]));
        }
    }
    if good.len() > 1 {
        let last = good.pop().unwrap();
        good.sort_by(|left, right| left.1.total_cmp(&right.1));
        good.push(last);
    }
    good.first().map(|(position, _)| *position)
}

/// Carried landmark state across a level change (`Q2LandmarkCarry`).
#[derive(Clone, Debug, PartialEq)]
pub struct LandmarkCarry {
    pub player: i64,
    pub name: String,
    pub relative_origin: [f64; 3],
    pub relative_velocity: [f64; 3],
    pub relative_view_angles: [f64; 3],
}

/// Landmark body snapshot read through `game.body`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LandmarkBody {
    pub origin: [f64; 3],
    pub angles: [f64; 3],
}

/// Resolved landmark placement (`Q2LandmarkPlacement`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LandmarkPlacement {
    pub origin: [f64; 3],
    pub velocity: [f64; 3],
    pub angles: [f64; 3],
}

/// `placeQ2Landmark`: resolve `carry` against the picked landmark
/// (`None` mirrors a failed `pickTarget`), unstuck via face probes.
pub fn place_landmark(
    ignore: i64,
    carry: &LandmarkCarry,
    landmark: Option<(LandmarkBody, i32)>,
    spawn_origin_z: f64,
    bounds: ([f64; 3], [f64; 3]),
    trace: impl FnMut(LandmarkTraceRequest) -> LandmarkTraceHit,
) -> Option<LandmarkPlacement> {
    if carry.name.is_empty() {
        return None;
    }
    let (reference, spawnflags) = landmark?;
    let mut origin = add3(rotate_landmark(carry.relative_origin, reference.angles), reference.origin);
    // Source bit 0, also authored by the shipped rerelease BSPs.
    if spawnflags & 1 != 0 {
        origin[2] = spawn_origin_z;
    }
    let clear = fix_stuck_player(ignore, origin, bounds, trace)?;
    Some(LandmarkPlacement {
        origin: clear,
        velocity: rotate_landmark(carry.relative_velocity, reference.angles),
        angles: add3(carry.relative_view_angles, reference.angles),
    })
}

#[cfg(test)]
mod q2_character_resources_tests {
    use super::*;

    #[test]
    fn sounds() {
        assert_eq!(CHARACTER_SOUNDS.len(), 39);
        assert_eq!(CHARACTER_SOUNDS[0], "*death1.wav");
        assert_eq!(CHARACTER_SOUNDS[38], "player/step4.wav");
        assert!(sound_valid("player/lava1.wav"));
        assert!(!sound_valid("player/fry2.wav"));
        assert_eq!(GIB_BASES.len(), 7);
        assert_eq!(gib_model("arm"), "models/objects/gibs/arm/tris.md2");
        assert!(is_gib("skull"));
        assert!(!is_gib("head"));
    }

    #[test]
    fn rotate() {
        let origin = rotate_landmark([1.0, 0.0, 0.0], [0.0, 0.0, 0.0]);
        assert_eq!(origin, [1.0, 0.0, 0.0]);
        let yaw90 = rotate_landmark([1.0, 0.0, 0.0], [0.0, 90.0, 0.0]);
        assert!(yaw90[0].abs() < 1e-12);
        assert!((yaw90[1] - 1.0).abs() < 1e-12);
    }
}
