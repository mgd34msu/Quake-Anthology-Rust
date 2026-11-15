// SPDX-License-Identifier: GPL-2.0-or-later
//! Sound environments: JSON parsing and the probe-based preset selector
//! (port of `src/audio/environments.ts`). All math is f64 to match TS.

use crate::reverb::EfxReverbParams;
use crate::reverb_presets::{reverb_preset, REVERB_PRESET_NAMES, REVERB_PRESET_PLAIN};

/// `ReverbMaterial` in `audio/environments.ts`. `materials: null` is the
/// "match everything" wildcard form.
#[derive(Clone, Debug, PartialEq)]
pub struct ReverbMaterial {
    pub materials: Option<Vec<String>>,
    pub preset_index: usize,
}

/// `ReverbEnvironment` in `audio/environments.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct ReverbEnvironment {
    pub dimension: f64,
    pub reverbs: Vec<ReverbMaterial>,
}

/// `AudioTrace` in `audio/environments.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct AudioTrace {
    pub fraction: f64,
    pub end: [f64; 3],
    pub material: Option<String>,
    pub sky: bool,
}

pub type AudioTraceQuery<'a> = &'a dyn Fn([f64; 3], [f64; 3], [f64; 3], [f64; 3]) -> AudioTrace;

/// `parseEnvironments` in `audio/environments.ts`. JSON *syntax* error text
/// is engine-defined (Bun's messages are position-specific and serde_json
/// differs), so only the SyntaxError kind is preserved here; structural and
/// validation errors are byte-exact.
pub fn parse_environments(
    text: &str,
    warn: &mut dyn FnMut(String),
) -> Result<Vec<ReverbEnvironment>, String> {
    let root: serde_json::Value =
        serde_json::from_str(text).map_err(|_| "JSON Parse error".to_string())?;
    let Some(environments) = root.get("environments").filter(|value| value.is_array()) else {
        return Err("Sound environments require an environments array".to_string());
    };
    let mut out = Vec::new();
    for value in environments.as_array().expect("array checked") {
        let Some(record) = value.as_object() else {
            return Err("Sound environment must be an object".to_string());
        };
        let dimension = match record.get("dimension") {
            None => 0.0,
            Some(number) => number
                .as_f64()
                .filter(|v| v.is_finite())
                .ok_or_else(|| "Invalid sound environment dimension".to_string())?,
        };
        let entries = match record.get("reverbs") {
            None => Vec::new(),
            Some(list) => list
                .as_array()
                .ok_or_else(|| "Sound environment reverbs must be an array".to_string())?
                .clone(),
        };
        let mut reverbs = Vec::new();
        for entry in &entries {
            let Some(record) = entry.as_object() else {
                return Err("Sound reverb must be an object".to_string());
            };
            let materials = match record.get("materials") {
                None => None,
                Some(serde_json::Value::String(wildcard)) => {
                    if !wildcard.starts_with('*') {
                        return Err("Sound reverb wildcard must begin with *".to_string());
                    }
                    None
                }
                Some(serde_json::Value::Array(list)) => {
                    let mut names = Vec::new();
                    for name in list {
                        match name {
                            serde_json::Value::String(text) => names.push(text.clone()),
                            _ => return Err("Sound material must be text".to_string()),
                        }
                    }
                    Some(names)
                }
                Some(_) => {
                    return Err("Sound reverb materials must be an array or wildcard".to_string())
                }
            };
            let preset_index = match record.get("preset") {
                None => 0,
                Some(serde_json::Value::String(name)) => match REVERB_PRESET_NAMES
                    .iter()
                    .position(|candidate| *candidate == name)
                {
                    Some(index) => index,
                    None => {
                        warn(format!("Missing sound environment preset {name}"));
                        REVERB_PRESET_PLAIN
                    }
                },
                Some(_) => return Err("Sound reverb preset must be text".to_string()),
            };
            reverbs.push(ReverbMaterial {
                materials,
                preset_index,
            });
        }
        out.push(ReverbEnvironment { dimension, reverbs });
    }
    Ok(out)
}

const PROBES: [[f64; 3]; 14] = [
    [0.0, 0.0, -1.0],
    [0.0, 0.0, 1.0],
    [0.707106769, 0.0, 0.707106769],
    [0.353553385, 0.612372458, 0.707106769],
    [-0.353553444, 0.612372458, 0.707106769],
    [-0.707106769, -6.18172393e-8, 0.707106769],
    [-0.353553325, -0.612372518, 0.707106769],
    [0.353553355, -0.612372458, 0.707106769],
    [1.0, 0.0, -4.37113883e-8],
    [0.49999997, 0.866025448, -4.37113883e-8],
    [-0.50000006, 0.866025388, -4.37113883e-8],
    [-1.0, -8.74227766e-8, -4.37113883e-8],
    [-0.499999911, -0.866025448, -4.37113883e-8],
    [0.499999911, -0.866025448, -4.37113883e-8],
];

fn interpolate(a: &EfxReverbParams, b: &EfxReverbParams, f: f64) -> EfxReverbParams {
    let lerp = |x: f64, y: f64| x + f * (y - x);
    EfxReverbParams {
        density: lerp(a.density, b.density),
        diffusion: lerp(a.diffusion, b.diffusion),
        gain: lerp(a.gain, b.gain),
        gain_hf: lerp(a.gain_hf, b.gain_hf),
        gain_lf: lerp(a.gain_lf, b.gain_lf),
        decay_time: lerp(a.decay_time, b.decay_time),
        decay_hf_ratio: lerp(a.decay_hf_ratio, b.decay_hf_ratio),
        decay_lf_ratio: lerp(a.decay_lf_ratio, b.decay_lf_ratio),
        reflections_gain: lerp(a.reflections_gain, b.reflections_gain),
        reflections_delay: lerp(a.reflections_delay, b.reflections_delay),
        late_reverb_gain: lerp(a.late_reverb_gain, b.late_reverb_gain),
        late_reverb_delay: lerp(a.late_reverb_delay, b.late_reverb_delay),
        echo_time: lerp(a.echo_time, b.echo_time),
        echo_depth: lerp(a.echo_depth, b.echo_depth),
        modulation_time: lerp(a.modulation_time, b.modulation_time),
        modulation_depth: lerp(a.modulation_depth, b.modulation_depth),
        air_absorption_gain_hf: lerp(a.air_absorption_gain_hf, b.air_absorption_gain_hf),
        hf_reference: lerp(a.hf_reference, b.hf_reference),
        lf_reference: lerp(a.lf_reference, b.lf_reference),
        room_rolloff_factor: lerp(a.room_rolloff_factor, b.room_rolloff_factor),
        decay_hf_limit: if f >= 0.5 {
            b.decay_hf_limit
        } else {
            a.decay_hf_limit
        },
    }
}

/// `EnvironmentReverb` in `audio/environments.ts`: one selector per listener.
/// Queries use the repaired downward floor sweep.
pub struct EnvironmentReverb<'a> {
    environments: Vec<ReverbEnvironment>,
    trace: AudioTraceQuery<'a>,
    environment_index: usize,
    probe_index: usize,
    probe_time: f64,
    results: [[f64; 3]; 14],
    current_preset: usize,
    active: EfxReverbParams,
    from: EfxReverbParams,
    to: EfxReverbParams,
    lerp_start: f64,
    lerp_end: f64,
    pub enabled: bool,
    pub lerp_seconds: f64,
}

impl<'a> EnvironmentReverb<'a> {
    pub fn new(
        environments: Vec<ReverbEnvironment>,
        trace: AudioTraceQuery<'a>,
    ) -> Result<Self, String> {
        let environment_index = environments.len().saturating_sub(1);
        let active = reverb_preset(REVERB_PRESET_PLAIN)?;
        Ok(Self {
            environments,
            trace,
            environment_index,
            probe_index: 0,
            probe_time: 0.0,
            results: [[0.0; 3]; 14],
            current_preset: REVERB_PRESET_PLAIN,
            active: active.clone(),
            from: active.clone(),
            to: active,
            lerp_start: 0.0,
            lerp_end: 0.0,
            enabled: true,
            lerp_seconds: 3.0,
        })
    }

    pub fn params(&self) -> Option<&EfxReverbParams> {
        if self.enabled && !self.environments.is_empty() {
            Some(&self.active)
        } else {
            None
        }
    }

    pub fn preset_index(&self) -> usize {
        self.current_preset
    }

    pub fn update(&mut self, origin: [f64; 3], milliseconds: f64) -> Result<(), String> {
        if !milliseconds.is_finite() {
            return Err("Reverb time must be finite".to_string());
        }
        if self.environments.is_empty() {
            return Ok(());
        }
        if milliseconds >= self.probe_time {
            self.probe_time = milliseconds + 13.0;
            let direction = PROBES[self.probe_index];
            let end = [
                origin[0] + 8192.0 * direction[0],
                origin[1] + 8192.0 * direction[1],
                origin[2] + 8192.0 * direction[2],
            ];
            let hit = (self.trace)(origin, end, [0.0; 3], [0.0; 3]);
            self.results[self.probe_index] = [
                hit.end[0] - origin[0],
                hit.end[1] - origin[1],
                hit.end[2] - origin[2]
                    + if self.probe_index == 1 && hit.sky {
                        4096.0
                    } else {
                        0.0
                    },
            ];
            let average = (max_of(self.results.iter().map(|p| p[0]))
                - min_of(self.results.iter().map(|p| p[0]))
                + max_of(self.results.iter().map(|p| p[1]))
                - min_of(self.results.iter().map(|p| p[1]))
                + max_of(self.results.iter().map(|p| p[2]))
                - min_of(self.results.iter().map(|p| p[2])))
                / 3.0;
            let mut index = self.environment_index;
            while index < self.environments.len() - 1
                && average > dimension_or(self.environments.get(index), f64::INFINITY)
            {
                index += 1;
            }
            if index == self.environment_index {
                while index > 0
                    && average < dimension_or(self.environments.get(index - 1), f64::NEG_INFINITY)
                {
                    index -= 1;
                }
            }
            self.environment_index = index;
            self.probe_index = (self.probe_index + 1) % PROBES.len();
        }
        let start = [origin[0], origin[1], origin[2] + 1.0];
        let floor = (self.trace)(
            start,
            [start[0], start[1], start[2] - 256.0],
            [-16.0, -16.0, 0.0],
            [16.0, 16.0, 0.0],
        );
        let mut selected = self.current_preset;
        if floor.fraction >= 1.0 || floor.sky {
            selected = REVERB_PRESET_PLAIN;
        } else {
            let environment = self
                .environments
                .get(self.environment_index)
                .ok_or_else(|| "Reverb environment disappeared".to_string())?;
            let material = floor.material.as_ref().map(|text| text.to_lowercase());
            for entry in &environment.reverbs {
                if entry.materials.is_none()
                    || entry.materials.as_ref().is_some_and(|names| {
                        names
                            .iter()
                            .any(|name| Some(name.to_lowercase()) == material)
                    })
                {
                    selected = entry.preset_index;
                    break;
                }
            }
        }
        if selected != self.current_preset {
            self.current_preset = selected;
            self.from = self.active.clone();
            self.to = reverb_preset(selected)?;
            self.lerp_start = milliseconds;
            self.lerp_end = milliseconds + self.lerp_seconds.max(0.0) * 1000.0;
        }
        if milliseconds >= self.lerp_end {
            self.active = self.to.clone();
        } else {
            let t = (milliseconds - self.lerp_start) / (self.lerp_end - self.lerp_start);
            let f = (1.0 - (1.0 - t).powi(3)).clamp(0.0, 1.0);
            self.active = interpolate(&self.from, &self.to, f);
        }
        Ok(())
    }
}

fn dimension_or(environment: Option<&ReverbEnvironment>, fallback: f64) -> f64 {
    environment
        .map(|environment| environment.dimension)
        .unwrap_or(fallback)
}

fn max_of(values: impl Iterator<Item = f64>) -> f64 {
    values.fold(f64::NEG_INFINITY, f64::max)
}

fn min_of(values: impl Iterator<Item = f64>) -> f64 {
    values.fold(f64::INFINITY, f64::min)
}

#[cfg(test)]
mod tests;
