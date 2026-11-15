// SPDX-License-Identifier: GPL-2.0-or-later
//! Stereo reverb + underwater filter. Full port of `src/audio/reverb.ts`.
//! All math is f64 to match TS exactly.

/// `EfxReverbParamsT` in `audio/reverb-presets.ts`. The ported DSP reads a
/// subset; the preset table and environment interpolation need all fields.
#[derive(Clone, Debug, PartialEq)]
pub struct EfxReverbParams {
    pub density: f64,
    pub diffusion: f64,
    pub gain: f64,
    pub gain_hf: f64,
    pub gain_lf: f64,
    pub decay_time: f64,
    pub decay_hf_ratio: f64,
    pub decay_lf_ratio: f64,
    pub reflections_gain: f64,
    pub reflections_delay: f64,
    pub late_reverb_gain: f64,
    pub late_reverb_delay: f64,
    pub echo_time: f64,
    pub echo_depth: f64,
    pub modulation_time: f64,
    pub modulation_depth: f64,
    pub air_absorption_gain_hf: f64,
    pub hf_reference: f64,
    pub lf_reference: f64,
    pub room_rolloff_factor: f64,
    pub decay_hf_limit: bool,
}

fn read(samples: &[f64], index: usize) -> f64 {
    samples[index]
}

#[derive(Clone, Debug)]
struct Comb {
    buffer: Vec<f64>,
    index: usize,
    store: f64,
    feedback: f64,
    damping: f64,
}

impl Comb {
    fn new(length: usize) -> Self {
        Self {
            buffer: vec![0.0; length.max(1)],
            index: 0,
            store: 0.0,
            feedback: 0.0,
            damping: 0.0,
        }
    }

    fn process(&mut self, input: f64) -> f64 {
        let output = read(&self.buffer, self.index);
        self.store = output * (1.0 - self.damping) + self.store * self.damping;
        self.buffer[self.index] = input + self.store * self.feedback;
        self.index = (self.index + 1) % self.buffer.len();
        output
    }

    fn reset(&mut self) {
        self.buffer.fill(0.0);
        self.store = 0.0;
        self.index = 0;
    }
}

#[derive(Clone, Debug)]
struct Allpass {
    buffer: Vec<f64>,
    index: usize,
    feedback: f64,
}

impl Allpass {
    fn new(length: usize) -> Self {
        Self {
            buffer: vec![0.0; length.max(1)],
            index: 0,
            feedback: 0.5,
        }
    }

    fn process(&mut self, input: f64) -> f64 {
        let old = read(&self.buffer, self.index);
        self.buffer[self.index] = input + old * self.feedback;
        self.index = (self.index + 1) % self.buffer.len();
        old - input
    }

    fn reset(&mut self) {
        self.buffer.fill(0.0);
        self.index = 0;
    }
}

#[derive(Clone, Debug)]
struct Network {
    combs: Vec<Comb>,
    allpasses: Vec<Allpass>,
}

impl Network {
    fn new(rate: u32, spread: i32) -> Self {
        let combs = [1116, 1188, 1277, 1356, 1422, 1491, 1557, 1617]
            .iter()
            .map(|&n| Comb::new(((n + spread) as f64 * rate as f64 / 44100.0).round() as usize))
            .collect();
        let allpasses = [556, 441, 341, 225]
            .iter()
            .map(|&n| Allpass::new(((n + spread) as f64 * rate as f64 / 44100.0).round() as usize))
            .collect();
        Self { combs, allpasses }
    }

    fn process(&mut self, input: f64) -> f64 {
        let mut output = 0.0;
        for comb in &mut self.combs {
            output += comb.process(input);
        }
        for filter in &mut self.allpasses {
            output = filter.process(output);
        }
        output
    }

    fn configure(&mut self, params: &EfxReverbParams, rate: u32) {
        // TS: Math.min(0.99, Math.max(0, 1 - p.decayHFRatio) + (limit ? 0.05 : 0)).
        let damping = ((1.0 - params.decay_hf_ratio).max(0.0)
            + if params.decay_hf_limit { 0.05 } else { 0.0 })
        .min(0.99);
        for comb in &mut self.combs {
            comb.feedback = (10f64.powf(
                -3.0 * comb.buffer.len() as f64 / (0.001f64.max(params.decay_time) * rate as f64),
            ))
            .min(0.98);
            comb.damping = damping;
        }
        let diffusion = (params.diffusion * 0.7 + params.density * 0.3).clamp(0.0, 1.0);
        for filter in &mut self.allpasses {
            filter.feedback = 0.6 * diffusion;
        }
    }

    fn reset(&mut self) {
        for comb in &mut self.combs {
            comb.reset();
        }
        for filter in &mut self.allpasses {
            filter.reset();
        }
    }
}

/// `StereoReverb` in `audio/reverb.ts`.
/// A listener owns its delay lines, including when several seats share one device.
#[derive(Clone, Debug)]
pub struct StereoReverb {
    pub sample_rate: u32,
    left: Network,
    right: Network,
    delay_l: Vec<f64>,
    delay_r: Vec<f64>,
    position: usize,
    shelf_l: f64,
    shelf_r: f64,
}

impl StereoReverb {
    pub fn new(sample_rate: u32) -> Self {
        assert!(
            (8000..=192000).contains(&sample_rate),
            "Invalid reverb sample rate"
        );
        Self {
            sample_rate,
            left: Network::new(sample_rate, 0),
            right: Network::new(sample_rate, 23),
            delay_l: vec![0.0; ((sample_rate as f64 * 0.3).ceil() as usize) + 1],
            delay_r: vec![0.0; ((sample_rate as f64 * 0.3).ceil() as usize) + 1],
            position: 0,
            shelf_l: 0.0,
            shelf_r: 0.0,
        }
    }

    /// `StereoReverb.process` in `audio/reverb.ts` (in-place stereo frames).
    pub fn process(&mut self, samples: &mut [f64], params: &EfxReverbParams) {
        assert!(samples.len().is_multiple_of(2));
        let rate = self.sample_rate as f64;
        self.left.configure(params, self.sample_rate);
        self.right.configure(params, self.sample_rate);
        let delay =
            ((params.late_reverb_delay * rate).round() as usize).min(self.delay_l.len() - 1);
        let shelf = 1.0
            - (-2.0 * std::f64::consts::PI * (params.hf_reference.max(20.0).min(rate * 0.45))
                / rate)
                .exp();
        let wet_gain = (params.gain * (params.late_reverb_gain + 0.25 * params.reflections_gain))
            .clamp(0.0, 4.0)
            * 0.12;
        let mut i = 0;
        while i < samples.len() {
            let dry_l = samples[i];
            let dry_r = samples[i + 1];
            self.delay_l[self.position] = dry_l;
            self.delay_r[self.position] = dry_r;
            let index = (self.position + self.delay_l.len() - delay) % self.delay_l.len();
            let mut wet_l = self.left.process(self.delay_l[index] * 0.015);
            let mut wet_r = self.right.process(self.delay_r[index] * 0.015);
            self.position = (self.position + 1) % self.delay_l.len();
            self.shelf_l += shelf * (wet_l - self.shelf_l);
            self.shelf_r += shelf * (wet_r - self.shelf_r);
            wet_l = self.shelf_l + params.gain_hf * (wet_l - self.shelf_l);
            wet_r = self.shelf_r + params.gain_hf * (wet_r - self.shelf_r);
            samples[i] = dry_l + wet_l * wet_gain;
            samples[i + 1] = dry_r + wet_r * wet_gain;
            i += 2;
        }
    }

    pub fn reset(&mut self) {
        self.left.reset();
        self.right.reset();
        self.delay_l.fill(0.0);
        self.delay_r.fill(0.0);
        self.position = 0;
        self.shelf_l = 0.0;
        self.shelf_r = 0.0;
    }
}

/// `UnderwaterFilter` in `audio/reverb.ts`: q2repro dma.c high-shelf
/// coefficients, applied per seat before device summation.
#[derive(Clone, Debug, Default)]
pub struct UnderwaterFilter {
    pub sample_rate: u32,
    left: BiquadState,
    right: BiquadState,
}

#[derive(Clone, Debug, Default)]
struct BiquadState {
    z1: f64,
    z2: f64,
}

impl UnderwaterFilter {
    pub fn new(sample_rate: u32) -> Self {
        Self {
            sample_rate,
            left: BiquadState::default(),
            right: BiquadState::default(),
        }
    }

    pub fn process(&mut self, samples: &mut [f64], high_frequency_gain: f64) {
        let rate = self.sample_rate as f64;
        let gain = high_frequency_gain.clamp(0.001, 1.0);
        let w = (2.0 * std::f64::consts::PI * (5000.0f64.min(rate * 0.45))) / rate;
        let c = w.cos();
        let alpha = (w.sin() / 2.0) * std::f64::consts::SQRT_2;
        let k = 2.0 * gain.sqrt() * alpha;
        let a0 = gain + 1.0 - (gain - 1.0) * c + k;
        let b0 = (gain * (gain + 1.0 + (gain - 1.0) * c + k)) / a0;
        let b1 = (-2.0 * gain * (gain - 1.0 + (gain + 1.0) * c)) / a0;
        let b2 = (gain * (gain + 1.0 + (gain - 1.0) * c - k)) / a0;
        let a1 = (2.0 * (gain - 1.0 - (gain + 1.0) * c)) / a0;
        let a2 = (gain + 1.0 - (gain - 1.0) * c - k) / a0;
        for (index, sample) in samples.iter_mut().enumerate() {
            let state = if index % 2 == 0 {
                &mut self.left
            } else {
                &mut self.right
            };
            let input = *sample;
            let output = input * b0 + state.z1;
            state.z1 = input * b1 - output * a1 + state.z2;
            state.z2 = input * b2 - output * a2;
            *sample = output;
        }
    }

    pub fn reset(&mut self) {
        self.left = BiquadState::default();
        self.right = BiquadState::default();
    }
}

#[cfg(test)]
mod tests;
