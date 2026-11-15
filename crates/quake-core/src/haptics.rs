// SPDX-License-Identifier: GPL-2.0-or-later
//! BNVIB tactile pattern decoding.
//! Pure core of `src/input/haptics.ts`: BNVIB metadata/data parsing,
//! the frequency byte mapping, and the tactile path derivation.

/// One tactile sample.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BnvibSample {
    pub amp_low: u8,
    pub freq_low: u8,
    pub amp_high: u8,
    pub freq_high: u8,
}

/// Loop region.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Loop {
    pub start_sample: i64,
    pub end_sample: i64,
    pub interval_samples: i64,
}

/// BNVIB pattern.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BnvibPattern {
    pub sample_rate_hz: i64,
    pub samples: Vec<BnvibSample>,
    pub loop_: Option<Loop>,
}

struct Cursor<'a> {
    bytes: &'a [u8],
    offset: usize,
}

impl Cursor<'_> {
    fn u8(&mut self) -> Result<u8, String> {
        let value = *self.bytes.get(self.offset).ok_or_else(|| "BNVIB record is truncated".to_string())?;
        self.offset += 1;
        Ok(value)
    }

    fn u16(&mut self) -> Result<u16, String> {
        let high = self.u8()? as u16;
        let low = self.u8()? as u16;
        Ok(high | (low << 8))
    }

    fn u32(&mut self) -> Result<u32, String> {
        let low = self.u16()? as u32;
        let high = self.u16()? as u32;
        Ok(low | (high << 16))
    }
}

/// `parseBnvib`.
pub fn parse_bnvib(bytes: &[u8]) -> Result<BnvibPattern, String> {
    let mut reader = Cursor { bytes, offset: 0 };
    let size = reader.u32()?;
    if size != 4 && size != 12 && size != 16 {
        return Err(format!("Unsupported BNVIB metadata size {size}"));
    }
    if reader.u16()? != 3 {
        return Err("Unsupported BNVIB format".to_string());
    }
    let sample_rate_hz = reader.u16()?;
    if sample_rate_hz == 0 {
        return Err("BNVIB sample rate must be positive".to_string());
    }
    let loop_ = if size == 4 {
        None
    } else {
        Some(Loop {
            start_sample: reader.u32()? as i64,
            end_sample: reader.u32()? as i64,
            interval_samples: if size == 16 { reader.u32()? as i64 } else { 0 },
        })
    };
    let data_size = reader.u32()?;
    if data_size % 4 != 0 {
        return Err("BNVIB data size is not a multiple of four".to_string());
    }
    let mut samples = Vec::with_capacity((data_size / 4) as usize);
    for _ in 0..data_size / 4 {
        samples.push(BnvibSample {
            amp_low: reader.u8()?,
            freq_low: reader.u8()?,
            amp_high: reader.u8()?,
            freq_high: reader.u8()?,
        });
    }
    if let Some(loop_) = loop_ {
        if loop_.start_sample >= loop_.end_sample || loop_.end_sample > samples.len() as i64 {
            return Err("BNVIB loop exceeds sample data".to_string());
        }
    }
    Ok(BnvibPattern { sample_rate_hz: sample_rate_hz as i64, samples, loop_ })
}

/// `bnvibFrequency`.
pub fn bnvib_frequency(byte: u8) -> f64 {
    10.0 * 2_f64.powf(byte as f64 / 32.0)
}

/// `tactilePathForSound`.
pub fn tactile_path_for_sound(sound: &str) -> Option<String> {
    let path = sound.strip_prefix('#').unwrap_or(sound);
    if !path.ends_with(".wav") || path.len() <= 4 {
        return None;
    }
    Some(format!("tactile/{}.bnvib", &path[..path.len() - 4]))
}

/// Scheduler result: motor command or unchanged.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum HapticsResult {
    Motors { low: f64, high: f64, duration_ms: i64 },
    Unchanged,
}

/// Catmull-free BNVIB scheduler (`BnvibScheduler`).
#[derive(Clone, Debug)]
pub struct BnvibScheduler {
    playing: Option<(BnvibPattern, f64)>,
    gain: f64,
    last_index: i64,
    last_output: f64,
}

impl BnvibScheduler {
    pub fn new() -> Self {
        Self {
            playing: None,
            gain: 1.0,
            last_index: -1,
            last_output: f64::NEG_INFINITY,
        }
    }

    pub fn strength(&self) -> f64 {
        self.gain
    }

    pub fn active(&self) -> bool {
        self.playing.is_some()
    }

    pub fn set_strength(&mut self, value: f64, now_ms: f64) -> Result<HapticsResult, String> {
        if !value.is_finite() || !(0.0..=1.0).contains(&value) {
            return Err("Vibration strength must be between 0 and 1".to_string());
        }
        if value == self.gain {
            return Ok(HapticsResult::Unchanged);
        }
        self.gain = value;
        self.last_index = -1;
        Ok(self.update(now_ms))
    }

    pub fn play(&mut self, pattern: BnvibPattern, now_ms: f64) -> HapticsResult {
        self.playing = Some((pattern, now_ms));
        self.last_index = -1;
        self.update(now_ms)
    }

    pub fn stop(&mut self) -> HapticsResult {
        self.playing = None;
        self.last_index = -1;
        HapticsResult::Motors { low: 0.0, high: 0.0, duration_ms: 0 }
    }

    pub fn update(&mut self, now_ms: f64) -> HapticsResult {
        let Some((pattern, started)) = self.playing.clone() else {
            return HapticsResult::Unchanged;
        };
        let period = 1000.0 / pattern.sample_rate_hz as f64;
        let mut index = ((now_ms - started) / period).floor().max(0.0) as i64;
        if index >= pattern.samples.len() as i64 {
            let Some(loop_) = pattern.loop_ else {
                return self.stop();
            };
            let loop_length = loop_.end_sample - loop_.start_sample;
            let position = (index - pattern.samples.len() as i64) % (loop_length + loop_.interval_samples);
            index = if position >= loop_length { -2 } else { loop_.start_sample + position };
        }
        let hold = (period.ceil() as i64 + 20).max(50);
        if index == self.last_index && now_ms - self.last_output < hold as f64 / 2.0 {
            return HapticsResult::Unchanged;
        }
        self.last_index = index;
        self.last_output = now_ms;
        if index == -2 {
            return HapticsResult::Motors { low: 0.0, high: 0.0, duration_ms: hold };
        }
        let Some(sample) = pattern.samples.get(index as usize) else {
            return self.stop();
        };
        HapticsResult::Motors {
            low: sample.amp_low as f64 / 255.0 * self.gain,
            high: sample.amp_high as f64 / 255.0 * self.gain,
            duration_ms: hold,
        }
    }
}

impl Default for BnvibScheduler {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pattern_bytes(size: u32, rate: u16, loop_: Option<(u32, u32, u32)>, samples: &[(u8, u8, u8, u8)]) -> Vec<u8> {
        let mut bytes = Vec::new();
        bytes.extend_from_slice(&size.to_le_bytes());
        bytes.extend_from_slice(&3u16.to_le_bytes());
        bytes.extend_from_slice(&rate.to_le_bytes());
        if let Some((start, end, interval)) = loop_ {
            bytes.extend_from_slice(&start.to_le_bytes());
            bytes.extend_from_slice(&end.to_le_bytes());
            if size == 16 {
                bytes.extend_from_slice(&interval.to_le_bytes());
            }
        }
        bytes.extend_from_slice(&((samples.len() * 4) as u32).to_le_bytes());
        for sample in samples {
            bytes.extend_from_slice(&[sample.0, sample.1, sample.2, sample.3]);
        }
        bytes
    }

    #[test]
    fn minimal_pattern_parses() {
        let bytes = pattern_bytes(4, 1000, None, &[(255, 128, 64, 32)]);
        let pattern = parse_bnvib(&bytes).unwrap();
        assert_eq!(pattern.sample_rate_hz, 1000);
        assert_eq!(pattern.samples.len(), 1);
        assert_eq!(pattern.samples[0].amp_low, 255);
    }

    #[test]
    fn loop_variants_parse() {
        let bytes = pattern_bytes(16, 1000, Some((0, 2, 4)), &[(1, 1, 1, 1), (2, 2, 2, 2), (3, 3, 3, 3)]);
        let pattern = parse_bnvib(&bytes).unwrap();
        assert_eq!(pattern.loop_.unwrap().interval_samples, 4);
        // bad loop
        let bytes = pattern_bytes(12, 1000, Some((2, 2, 0)), &[(1, 1, 1, 1)]);
        assert_eq!(parse_bnvib(&bytes).unwrap_err(), "BNVIB loop exceeds sample data");
    }

    #[test]
    fn metadata_guards() {
        let mut bytes = pattern_bytes(8, 1000, None, &[]);
        bytes[0] = 8; // unsupported size 8
        assert_eq!(parse_bnvib(&bytes).unwrap_err(), "Unsupported BNVIB metadata size 8");
        let bytes = pattern_bytes(4, 0, None, &[]);
        assert_eq!(parse_bnvib(&bytes).unwrap_err(), "BNVIB sample rate must be positive");
    }

    #[test]
    fn frequency_and_paths() {
        assert_eq!(bnvib_frequency(0), 10.0);
        assert_eq!(bnvib_frequency(32), 20.0);
        assert_eq!(tactile_path_for_sound("#sound/explosion.wav"), Some("tactile/sound/explosion.bnvib".to_string()));
        assert_eq!(tactile_path_for_sound("a.wav"), Some("tactile/a.bnvib".to_string()));
        assert_eq!(tactile_path_for_sound(".wav"), None);
        assert_eq!(tactile_path_for_sound("a.ogg"), None);
    }

    #[test]
    fn scheduler_plain_play() {
        let bytes = pattern_bytes(4, 100, None, &[(255, 0, 128, 0), (0, 0, 0, 0)]);
        let pattern = parse_bnvib(&bytes).unwrap();
        let mut scheduler = BnvibScheduler::new();
        let first = scheduler.play(pattern.clone(), 0.0);
        assert!(matches!(first, HapticsResult::Motors { .. }));
        // Same sample within hold half -> unchanged.
        assert_eq!(scheduler.update(5.0), HapticsResult::Unchanged);
        // Past end with no loop -> stop motors.
        assert_eq!(scheduler.update(1000.0), HapticsResult::Motors { low: 0.0, high: 0.0, duration_ms: 0 });
        assert!(!scheduler.active());
    }

    #[test]
    fn scheduler_strength_guard() {
        let mut scheduler = BnvibScheduler::new();
        assert!(scheduler.set_strength(2.0, 0.0).is_err());
        assert_eq!(scheduler.set_strength(0.5, 0.0), Ok(HapticsResult::Unchanged));
    }
}
