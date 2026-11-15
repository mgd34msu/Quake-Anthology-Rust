// SPDX-License-Identifier: GPL-2.0-or-later
//! Audio output format, PCM encoding and queue resampling
//! (port of `src/audio/output.ts`).
//! All math is f64 to match TS; `encode_output_pcm` truncates like
//! `Math.trunc` and saturates via the u8 conversion like TS.

use crate::streams::{RawAudioStream, StreamPcm, StreamSamples};

/// `AudioOutputFormat` in `audio/output.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AudioOutputFormat {
    pub sample_rate: i64,
    pub channels: u16,
    pub sample_bits: u16,
}

pub const DEFAULT_AUDIO_OUTPUT_FORMAT: AudioOutputFormat = AudioOutputFormat {
    sample_rate: 44100,
    channels: 2,
    sample_bits: 16,
};

pub const AUDIO_OUTPUT_RATES: [i64; 4] = [11025, 22050, 44100, 48000];

/// `audioOutputFormat` in `audio/output.ts`.
pub fn audio_output_format(
    sample_rate: i64,
    channels: i64,
    sample_bits: i64,
) -> Result<AudioOutputFormat, String> {
    if !(8000..=192000).contains(&sample_rate)
        || !(1..=2).contains(&channels)
        || ![8, 16].contains(&sample_bits)
    {
        return Err(
            "Audio output requires 8000–192000 Hz, 1 or 2 channels, and 8 or 16 bits".to_string(),
        );
    }
    Ok(AudioOutputFormat {
        sample_rate,
        channels: channels as u16,
        sample_bits: sample_bits as u16,
    })
}

/// `audioKhzRate` in `audio/output.ts` (`Number(value)` parses decimal,
/// hex/binary/octal and exponent forms).
pub fn audio_khz_rate(value: &str) -> Option<i64> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return None;
    }
    let parsed = if let Some(hex) = trimmed
        .strip_prefix("0x")
        .or_else(|| trimmed.strip_prefix("0X"))
    {
        i64::from_str_radix(hex, 16).ok().map(|v| v as f64)
    } else if let Some(bin) = trimmed
        .strip_prefix("0b")
        .or_else(|| trimmed.strip_prefix("0B"))
    {
        i64::from_str_radix(bin, 2).ok().map(|v| v as f64)
    } else if let Some(oct) = trimmed
        .strip_prefix("0o")
        .or_else(|| trimmed.strip_prefix("0O"))
    {
        i64::from_str_radix(oct, 8).ok().map(|v| v as f64)
    } else {
        trimmed.parse::<f64>().ok()
    };
    match parsed? {
        11.0 => Some(11025),
        22.0 => Some(22050),
        44.0 => Some(44100),
        48.0 => Some(48000),
        _ => None,
    }
}

/// Encoded output PCM: 16-bit stereo frames or mono/8-bit variants.
#[derive(Clone, Debug, PartialEq)]
pub enum EncodedPcm {
    I16(Vec<i16>),
    U8(Vec<u8>),
}

impl EncodedPcm {
    pub fn as_i16(&self) -> Option<&[i16]> {
        match self {
            EncodedPcm::I16(samples) => Some(samples),
            EncodedPcm::U8(_) => None,
        }
    }

    pub fn as_u8(&self) -> Option<&[u8]> {
        match self {
            EncodedPcm::U8(samples) => Some(samples),
            EncodedPcm::I16(_) => None,
        }
    }
}

/// `encodeOutputPcm` in `audio/output.ts`.
pub fn encode_output_pcm(stereo: &[i16], format: &AudioOutputFormat) -> Result<EncodedPcm, String> {
    if !stereo.len().is_multiple_of(2) {
        return Err("Output PCM must contain stereo frames".to_string());
    }
    if format.channels == 2 && format.sample_bits == 16 {
        return Ok(EncodedPcm::I16(stereo.to_vec()));
    }
    let frames = stereo.len() / 2;
    if format.sample_bits == 16 {
        let mut samples = vec![0i16; frames * format.channels as usize];
        for frame in 0..frames {
            let left = i64::from(stereo[frame * 2]);
            let right = i64::from(stereo[frame * 2 + 1]);
            for channel in 0..format.channels {
                let value = if format.channels == 1 {
                    ((left + right) / 2) as i16
                } else if channel == 0 {
                    stereo[frame * 2]
                } else {
                    stereo[frame * 2 + 1]
                };
                samples[frame * format.channels as usize + channel as usize] = value;
            }
        }
        Ok(EncodedPcm::I16(samples))
    } else {
        let mut samples = vec![0u8; frames * format.channels as usize];
        for frame in 0..frames {
            let left = i64::from(stereo[frame * 2]);
            let right = i64::from(stereo[frame * 2 + 1]);
            for channel in 0..format.channels {
                let value = if format.channels == 1 {
                    (left + right) / 2
                } else if channel == 0 {
                    left
                } else {
                    right
                };
                samples[frame * format.channels as usize + channel as usize] =
                    ((value + 32768) >> 8) as u8;
            }
        }
        Ok(EncodedPcm::U8(samples))
    }
}

/// `resampleQueuedPcm` in `audio/output.ts`, via the `RawAudioStream` resampler.
pub fn resample_queued_pcm(
    samples: &[i16],
    previous_rate: i64,
    next_rate: i64,
) -> Result<Vec<i16>, String> {
    if previous_rate == next_rate || samples.is_empty() {
        return Ok(samples.to_vec());
    }
    let mut stream = RawAudioStream::new(next_rate);
    stream.queue(&StreamPcm {
        samples: StreamSamples::I16(samples.to_vec()),
        channels: 2,
        sample_rate: previous_rate,
        source_sample: 0,
        reset_stream: true,
    })?;
    let frames =
        (((samples.len() / 2) as f64 * next_rate as f64) / previous_rate as f64).ceil() as i64;
    let mixed = stream.mix(frames, 1.0, None)?;
    Ok(mixed.iter().map(|value| *value as i16).collect())
}

#[cfg(test)]
mod tests;
