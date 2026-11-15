// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 fog state and wire merges.
//! Pure core of `src/content/q2/rerelease/types.ts` (`createQ2Fog`),
//! `src/app/bootstrap/rerelease-presentation/fog.ts`
//! (`q2FogFromSource`, `q2FogFromWire`, `RereleaseFog`), and
//! `src/network/q2/fog.ts` (`SvcFogDataBitsT`): binary32 color
//! bytes, flagged component merges, and transition lerps.

/// `SvcFogDataBitsT` bits.
pub const BIT_DENSITY: i32 = 1 << 0;
pub const BIT_R: i32 = 1 << 1;
pub const BIT_G: i32 = 1 << 2;
pub const BIT_B: i32 = 1 << 3;
pub const BIT_TIME: i32 = 1 << 4;
pub const BIT_HEIGHTFOG_FALLOFF: i32 = 1 << 5;
pub const BIT_HEIGHTFOG_DENSITY: i32 = 1 << 6;
pub const BIT_MORE_BITS: i32 = 1 << 7;
pub const BIT_HEIGHTFOG_START_R: i32 = 1 << 8;
pub const BIT_HEIGHTFOG_START_G: i32 = 1 << 9;
pub const BIT_HEIGHTFOG_START_B: i32 = 1 << 10;
pub const BIT_HEIGHTFOG_START_DIST: i32 = 1 << 11;
pub const BIT_HEIGHTFOG_END_R: i32 = 1 << 12;
pub const BIT_HEIGHTFOG_END_G: i32 = 1 << 13;
pub const BIT_HEIGHTFOG_END_B: i32 = 1 << 14;
pub const BIT_HEIGHTFOG_END_DIST: i32 = 1 << 15;

/// Q2 fog state (`Q2FogState`).
#[derive(Clone, Debug, PartialEq)]
pub struct Q2FogState {
    pub density: f32,
    pub color: [f32; 3],
    pub sky_factor: f32,
    pub height_start_color: [f32; 3],
    pub height_start_distance: f64,
    pub height_end_color: [f32; 3],
    pub height_end_distance: f64,
    pub height_falloff: f32,
    pub height_density: f32,
}

impl Default for Q2FogState {
    fn default() -> Self {
        Self {
            density: 0.0,
            color: [0.0; 3],
            sky_factor: 0.0,
            height_start_color: [0.0; 3],
            height_start_distance: 0.0,
            height_end_color: [0.0; 3],
            height_end_distance: 0.0,
            height_falloff: 0.0,
            height_density: 0.0,
        }
    }
}

/// `createQ2Fog`.
pub fn create_q2_fog() -> Q2FogState {
    Q2FogState::default()
}

fn fraction(value: f32) -> f32 {
    let byte = (value * 255.0) as i32 & 0xff;
    byte as f32 / 255.0
}

/// `q2FogFromSource`: local event floats to native message form.
pub fn q2_fog_from_source(value: &Q2FogState) -> Q2FogState {
    Q2FogState {
        density: value.density,
        color: [fraction(value.color[0]), fraction(value.color[1]), fraction(value.color[2])],
        sky_factor: fraction(value.sky_factor),
        height_start_color: [
            fraction(value.height_start_color[0]),
            fraction(value.height_start_color[1]),
            fraction(value.height_start_color[2]),
        ],
        height_start_distance: value.height_start_distance.trunc(),
        height_end_color: [
            fraction(value.height_end_color[0]),
            fraction(value.height_end_color[1]),
            fraction(value.height_end_color[2]),
        ],
        height_end_distance: value.height_end_distance.trunc(),
        height_falloff: value.height_falloff,
        height_density: value.height_density,
    }
}

/// Wire fog value (`SvcFogDataT`).
#[derive(Clone, Debug, PartialEq)]
pub struct SvcFogData {
    pub bits: i32,
    pub density: f64,
    pub skyfactor: i32,
    pub red: i32,
    pub green: i32,
    pub blue: i32,
    pub time: i64,
    pub hf_falloff: f64,
    pub hf_density: f64,
    pub hf_start_r: i32,
    pub hf_start_g: i32,
    pub hf_start_b: i32,
    pub hf_start_dist: i64,
    pub hf_end_r: i32,
    pub hf_end_g: i32,
    pub hf_end_b: i32,
    pub hf_end_dist: i64,
}

/// `q2FogFromWire`: flagged components merge into the prior target.
pub fn q2_fog_from_wire(previous: &Q2FogState, value: &SvcFogData) -> Q2FogState {
    let has = |bit: i32| value.bits & bit != 0;
    Q2FogState {
        density: if has(BIT_DENSITY) { value.density as f32 } else { previous.density },
        sky_factor: if has(BIT_DENSITY) { value.skyfactor as f32 / 255.0 } else { previous.sky_factor },
        color: [
            if has(BIT_R) { value.red as f32 / 255.0 } else { previous.color[0] },
            if has(BIT_G) { value.green as f32 / 255.0 } else { previous.color[1] },
            if has(BIT_B) { value.blue as f32 / 255.0 } else { previous.color[2] },
        ],
        height_start_color: [
            if has(BIT_HEIGHTFOG_START_R) { value.hf_start_r as f32 / 255.0 } else { previous.height_start_color[0] },
            if has(BIT_HEIGHTFOG_START_G) { value.hf_start_g as f32 / 255.0 } else { previous.height_start_color[1] },
            if has(BIT_HEIGHTFOG_START_B) { value.hf_start_b as f32 / 255.0 } else { previous.height_start_color[2] },
        ],
        height_start_distance: if has(BIT_HEIGHTFOG_START_DIST) { value.hf_start_dist as f64 } else { previous.height_start_distance },
        height_end_color: [
            if has(BIT_HEIGHTFOG_END_R) { value.hf_end_r as f32 / 255.0 } else { previous.height_end_color[0] },
            if has(BIT_HEIGHTFOG_END_G) { value.hf_end_g as f32 / 255.0 } else { previous.height_end_color[1] },
            if has(BIT_HEIGHTFOG_END_B) { value.hf_end_b as f32 / 255.0 } else { previous.height_end_color[2] },
        ],
        height_end_distance: if has(BIT_HEIGHTFOG_END_DIST) { value.hf_end_dist as f64 } else { previous.height_end_distance },
        height_falloff: if has(BIT_HEIGHTFOG_FALLOFF) { value.hf_falloff as f32 } else { previous.height_falloff },
        height_density: if has(BIT_HEIGHTFOG_DENSITY) { value.hf_density as f32 } else { previous.height_density },
    }
}

/// Fog transition (`RereleaseFog`).
#[derive(Clone, Debug)]
pub struct RereleaseFog {
    start: Q2FogState,
    target: Q2FogState,
    starts: f64,
    duration: f64,
}

impl Default for RereleaseFog {
    fn default() -> Self {
        Self {
            start: Q2FogState::default(),
            target: Q2FogState::default(),
            starts: 0.0,
            duration: 0.0,
        }
    }
}

impl RereleaseFog {
    /// `receive`.
    pub fn receive(&mut self, value: &Q2FogState, duration_ms: f64, seconds: f64) {
        if duration_ms != 0.0 {
            self.start = self.target.clone();
            self.starts = seconds * 1000.0;
        }
        self.duration = duration_ms;
        self.target = q2_fog_from_source(value);
    }

    /// `current`.
    pub fn current(&self, seconds: f64) -> Q2FogState {
        let elapsed = seconds * 1000.0 - self.starts;
        let front = if self.duration == 0.0 || elapsed > self.duration {
            1.0
        } else {
            elapsed / self.duration
        };
        let back = 1.0 - front;
        let mix = |a: f64, b: f64| a * back + b * front;
        let mix_color = |a: &[f32; 3], b: &[f32; 3]| {
            [
                (mix(a[0] as f64, b[0] as f64)) as f32,
                (mix(a[1] as f64, b[1] as f64)) as f32,
                (mix(a[2] as f64, b[2] as f64)) as f32,
            ]
        };
        let a = &self.start;
        let b = &self.target;
        Q2FogState {
            density: mix(a.density as f64, b.density as f64) as f32,
            color: mix_color(&a.color, &b.color),
            sky_factor: mix(a.sky_factor as f64, b.sky_factor as f64) as f32,
            height_start_color: mix_color(&a.height_start_color, &b.height_start_color),
            height_start_distance: mix(a.height_start_distance, b.height_start_distance),
            height_end_color: mix_color(&a.height_end_color, &b.height_end_color),
            height_end_distance: mix(a.height_end_distance, b.height_end_distance),
            height_falloff: mix(a.height_falloff as f64, b.height_falloff as f64) as f32,
            height_density: mix(a.height_density as f64, b.height_density as f64) as f32,
        }
    }
}

#[cfg(test)]
mod q2_fog_tests {
    use super::*;

    #[test]
    fn bits() {
        assert_eq!((BIT_DENSITY, BIT_R, BIT_TIME), (1, 2, 16));
        assert_eq!((BIT_HEIGHTFOG_END_DIST), 1 << 15);
    }

    #[test]
    fn source_rounding() {
        let source = Q2FogState {
            density: 0.1,
            color: [1.0, 0.5, 0.0],
            sky_factor: 0.25,
            ..Q2FogState::default()
        };
        let native = q2_fog_from_source(&source);
        assert_eq!(native.color[0], 1.0);
        assert_eq!(native.color[1], (127.0 / 255.0) as f32);
    }

    #[test]
    fn wire_merge() {
        let previous = Q2FogState {
            density: 1.0,
            ..Q2FogState::default()
        };
        let wire = SvcFogData {
            bits: BIT_DENSITY | BIT_R,
            density: 2.0,
            skyfactor: 128,
            red: 255,
            green: 0,
            blue: 0,
            time: 0,
            hf_falloff: 0.0,
            hf_density: 0.0,
            hf_start_r: 0,
            hf_start_g: 0,
            hf_start_b: 0,
            hf_start_dist: 0,
            hf_end_r: 0,
            hf_end_g: 0,
            hf_end_b: 0,
            hf_end_dist: 0,
        };
        let merged = q2_fog_from_wire(&previous, &wire);
        assert_eq!(merged.density, 2.0);
        assert_eq!(merged.color[0], 1.0);
        assert_eq!(merged.color[1], 0.0);
    }

    #[test]
    fn transition_lerp() {
        let mut fog = RereleaseFog::default();
        let mut target = Q2FogState::default();
        target.density = 0.5;
        fog.receive(&target, 0.0, 0.0);
        assert_eq!(fog.current(10.0).density, 0.5);
    }
}

// ---------------------------------------------------------------------------
// Rerelease fog fields. Port of `src/content/q2/rerelease/fog.ts`
// (`q2RereleaseFogFields`, `interpolateQ2Fog`, `equalQ2Fog`).

use crate::q2_entities::{number_field, vector_field, Q2SpawnFields};

/// `q2RereleaseFogFields`: read spawn fog fields (`_off` suffix when off).
pub fn q2_rerelease_fog_fields(fields: &Q2SpawnFields, off: bool) -> Q2FogState {
    let suffix = if off { "_off" } else { "" };
    let number = |key: &str| -> f32 { number_field(fields, &format!("{key}{suffix}"), 0.0) as f32 };
    let vector = |key: &str| -> [f32; 3] {
        let v = vector_field(fields, &format!("{key}{suffix}"));
        [v[0] as f32, v[1] as f32, v[2] as f32]
    };
    Q2FogState {
        density: number("fog_density"),
        color: vector("fog_color"),
        sky_factor: number("fog_sky_factor"),
        height_start_color: vector("heightfog_start_color"),
        height_start_distance: number("heightfog_start_dist") as f64,
        height_end_color: vector("heightfog_end_color"),
        height_end_distance: number("heightfog_end_dist") as f64,
        height_falloff: number("heightfog_falloff"),
        height_density: number("heightfog_density"),
    }
}

/// `interpolateQ2Fog`: lerp between two fog states.
pub fn interpolate_q2_fog(off: &Q2FogState, on: &Q2FogState, fraction: f32) -> Q2FogState {
    let scalar = |first: f32, last: f32| first + (last - first) * fraction;
    let vector = |first: [f32; 3], last: [f32; 3]| {
        [
            scalar(first[0], last[0]),
            scalar(first[1], last[1]),
            scalar(first[2], last[2]),
        ]
    };
    Q2FogState {
        density: scalar(off.density, on.density),
        color: vector(off.color, on.color),
        sky_factor: scalar(off.sky_factor, on.sky_factor),
        height_start_color: vector(off.height_start_color, on.height_start_color),
        height_start_distance: off.height_start_distance + (on.height_start_distance - off.height_start_distance) * fraction as f64,
        height_end_color: vector(off.height_end_color, on.height_end_color),
        height_end_distance: off.height_end_distance + (on.height_end_distance - off.height_end_distance) * fraction as f64,
        height_falloff: scalar(off.height_falloff, on.height_falloff),
        height_density: scalar(off.height_density, on.height_density),
    }
}

/// `equalQ2Fog`.
pub fn equal_q2_fog(first: &Q2FogState, second: &Q2FogState) -> bool {
    first.density == second.density
        && first.sky_factor == second.sky_factor
        && first.color == second.color
        && first.height_density == second.height_density
        && first.height_falloff == second.height_falloff
        && first.height_start_distance == second.height_start_distance
        && first.height_end_distance == second.height_end_distance
        && first.height_start_color == second.height_start_color
        && first.height_end_color == second.height_end_color
}

#[cfg(test)]
mod fog_fields_tests {
    use super::*;

    fn fields() -> Q2SpawnFields {
        Q2SpawnFields {
            ordinal: 0,
            classname: "worldspawn".to_string(),
            values: vec![
                ("fog_density".to_string(), "0.5".to_string()),
                ("fog_color".to_string(), "1 2 3".to_string()),
                ("fog_density_off".to_string(), "0.1".to_string()),
            ],
        }
    }

    #[test]
    fn reads_fields_with_suffix() {
        let on = q2_rerelease_fog_fields(&fields(), false);
        assert_eq!(on.density, 0.5);
        assert_eq!(on.color, [1.0, 2.0, 3.0]);
        let off = q2_rerelease_fog_fields(&fields(), true);
        assert_eq!(off.density, 0.1);
        assert_eq!(off.color, [0.0, 0.0, 0.0]);
    }

    #[test]
    fn interpolates_and_compares() {
        let off = Q2FogState::default();
        let on = Q2FogState {
            density: 1.0,
            color: [2.0, 4.0, 6.0],
            ..Default::default()
        };
        let mid = interpolate_q2_fog(&off, &on, 0.5);
        assert_eq!(mid.density, 0.5);
        assert_eq!(mid.color, [1.0, 2.0, 3.0]);
        assert!(equal_q2_fog(&off, &off));
        assert!(!equal_q2_fog(&off, &on));
    }
}
