// SPDX-License-Identifier: GPL-2.0-or-later
//! PCM streams and the resampling raw stream (port of `src/audio/streams.ts`).
//! The Vorbis stream owner (`VorbisPcmStream`) and its decode leg run over
//! the [`VorbisHost`] seam (see `vorbis.rs`); the `OggS` byte path in
//! `openPcmBytes`/`decodeSoundBytes` stays host-side (native FFI), since
//! bytes need a temp-file + FFI open. The memory stream and the
//! `RawAudioStream` resampler are pure. All math is f64 to match TS.
//! Fractional frame/rate inputs are unrepresentable in the i64 parameters
//! (the TS RangeError branches for them cannot be observed here).

use crate::vorbis::{VorbisHost, VorbisMetadata};
use crate::wav::PcmSound;
use quake_persistence::save_value::SaveReader;
use serde_json::{json, Value};

/// `StreamPcm` in `audio/types.ts`: a chunk pushed into `RawAudioStream`.
#[derive(Clone, Debug, PartialEq)]
pub struct StreamPcm {
    pub samples: StreamSamples,
    pub channels: u16,
    pub sample_rate: i64,
    pub source_sample: i64,
    pub reset_stream: bool,
}

/// `samples` in `StreamPcm`: native i16 or raw u8 bytes.
#[derive(Clone, Debug, PartialEq)]
pub enum StreamSamples {
    I16(Vec<i16>),
    U8(Vec<u8>),
}

impl StreamSamples {
    #[allow(clippy::len_without_is_empty)]
    pub fn len(&self) -> usize {
        match self {
            StreamSamples::I16(v) => v.len(),
            StreamSamples::U8(v) => v.len(),
        }
    }
}

/// `PcmStream` in `audio/streams.ts`, memory branch.
pub struct MemoryPcmStream {
    pcm: PcmSound,
    position: usize,
    closed: bool,
}

/// `decodeSoundBytes` in `audio/streams.ts` (WAV branch).
/// The `OggS` Vorbis branch stays host-bound (native FFI); the
/// path-based decode leg is [`decode_vorbis_sound`] over [`VorbisHost`].
pub fn decode_sound_bytes(bytes: &[u8], source: &str) -> Result<PcmSound, String> {
    if bytes.len() >= 4 && bytes[0..4] == [0x4f, 0x67, 0x67, 0x53] {
        return Err("Vorbis decoding requires the native audio host".to_string());
    }
    let decoded = crate::wav::decode_wav_source(bytes, source).map_err(|err| err.message)?;
    Ok(decoded.pcm)
}

/// `openPcmBytes` in `audio/streams.ts` (WAV branch).
pub fn open_pcm_bytes(bytes: &[u8], source: &str) -> Result<MemoryPcmStream, String> {
    Ok(MemoryPcmStream::new(decode_sound_bytes(bytes, source)?))
}

impl MemoryPcmStream {
    pub fn new(pcm: PcmSound) -> Self {
        Self {
            pcm,
            position: 0,
            closed: false,
        }
    }

    pub fn sample_rate(&self) -> u32 {
        self.pcm.sample_rate
    }

    pub fn channels(&self) -> u16 {
        self.pcm.channels
    }

    pub fn frame_count(&self) -> usize {
        self.pcm.frame_count
    }

    pub fn position_frames(&self) -> usize {
        self.position
    }

    fn check(&self) -> Result<(), String> {
        if self.closed {
            return Err("PCM stream closed".to_string());
        }
        Ok(())
    }

    pub fn read(&mut self, max_frames: i64) -> Result<Option<PcmSound>, String> {
        self.check()?;
        if max_frames < 1 {
            return Err("Invalid PCM frame request".to_string());
        }
        let count = (max_frames as usize).min(self.pcm.frame_count - self.position);
        if count == 0 {
            return Ok(None);
        }
        let channels = self.pcm.channels as usize;
        let samples =
            self.pcm.samples[self.position * channels..(self.position + count) * channels].to_vec();
        self.position += count;
        Ok(Some(PcmSound {
            samples,
            channels: self.pcm.channels,
            sample_rate: self.pcm.sample_rate,
            frame_count: count,
            loop_start: None,
        }))
    }

    pub fn seek(&mut self, frame: i64) -> Result<(), String> {
        self.check()?;
        if frame < 0 || frame > self.pcm.frame_count as i64 {
            return Err("PCM seek outside stream".to_string());
        }
        self.position = frame as usize;
        Ok(())
    }

    pub fn close(&mut self) {
        self.closed = true;
    }
}

/// `VorbisPcmStream` in `audio/streams.ts`: the Vorbis branch of the
/// `PcmStream` interface, owning a [`VorbisHost`] decoder. Opening a
/// path, reading, seeking, and closing delegate to the host; the `OggS`
/// byte path stays host-side (see the module docs).
pub struct VorbisPcmStream<H: VorbisHost> {
    host: H,
    metadata: VorbisMetadata,
    closed: bool,
}

impl<H: VorbisHost> VorbisPcmStream<H> {
    /// `VorbisPcmStream.open` in `audio/streams.ts`.
    pub fn open(mut host: H, path: &str) -> Result<Self, String> {
        let metadata = host.open(path).map_err(|err| err.to_string())?;
        Ok(Self {
            host,
            metadata,
            closed: false,
        })
    }

    /// Sample rate in Hz (`decoder.metadata.sampleRate`).
    pub fn sample_rate(&self) -> u32 {
        self.metadata.sample_rate
    }

    /// Channel count (`decoder.metadata.channels`).
    pub fn channels(&self) -> u8 {
        self.metadata.channels
    }

    /// Total PCM frames (`decoder.metadata.totalFrames`; 0 until the
    /// host reports a total, which in the TS always holds post-open).
    pub fn frame_count(&self) -> i64 {
        self.metadata.total_frames.unwrap_or(0)
    }

    /// Current PCM position (`decoder.positionFrames`).
    pub fn position_frames(&self) -> Result<i64, String> {
        if self.closed {
            return Err("PCM stream closed".to_string());
        }
        self.host.position_frames().map_err(|err| err.to_string())
    }

    /// `PcmStream.read` delegating to `decoder.read`.
    pub fn read(&mut self, max_frames: i64) -> Result<Option<PcmSound>, String> {
        if self.closed {
            return Err("PCM stream closed".to_string());
        }
        if !(1..=1_048_576).contains(&max_frames) {
            return Err("Vorbis read frame limit must be in 1..1048576".to_string());
        }
        let Some(chunk) = self
            .host
            .read(max_frames as usize)
            .map_err(|err| err.to_string())?
        else {
            return Ok(None);
        };
        Ok(Some(PcmSound {
            samples: chunk.samples,
            channels: chunk.channels as u16,
            sample_rate: chunk.sample_rate,
            frame_count: chunk.frames,
            loop_start: None,
        }))
    }

    /// `PcmStream.seek` delegating to `decoder.seek`.
    pub fn seek(&mut self, frame: i64) -> Result<(), String> {
        if self.closed {
            return Err("PCM stream closed".to_string());
        }
        if frame < 0
            || self
                .metadata
                .total_frames
                .is_some_and(|total| frame > total)
        {
            return Err("Vorbis seek frame is outside the stream".to_string());
        }
        self.host.seek(frame).map_err(|err| err.to_string())
    }

    /// `PcmStream.close` delegating to `decoder.close` (idempotent).
    pub fn close(&mut self) -> Result<(), String> {
        if self.closed {
            return Ok(());
        }
        self.closed = true;
        self.host.close().map_err(|err| err.to_string())
    }
}

impl<H: VorbisHost> Drop for VorbisPcmStream<H> {
    fn drop(&mut self) {
        let _ = self.close();
    }
}

/// `decodeSoundBytes` Vorbis decode leg in `audio/streams.ts`: reads the
/// whole stream through [`VorbisPcmStream`] until EOF.
pub fn decode_vorbis_sound<H: VorbisHost>(host: H, path: &str) -> Result<PcmSound, String> {
    let mut stream = VorbisPcmStream::open(host, path)?;
    let mut samples = Vec::new();
    let read_res: Result<(), String> = (|| {
        while let Some(chunk) = stream.read(16384)? {
            samples.extend_from_slice(&chunk.samples);
        }
        Ok(())
    })();
    let channels = stream.channels();
    let sample_rate = stream.sample_rate();
    let close_res = stream.close();
    read_res?;
    close_res?;
    let frame_count = samples.len() / (channels as usize).max(1);
    Ok(PcmSound {
        samples,
        channels: channels as u16,
        sample_rate,
        frame_count,
        loop_start: None,
    })
}

#[derive(Clone, Debug, PartialEq)]
struct Segment {
    begin: i64,
    end: i64,
    samples: Vec<i16>,
}

/// `RawAudioStream` in `audio/streams.ts`: resamples queued input to the
/// output device rate. Chunk boundaries do not reset resampling phase.
pub struct RawAudioStream {
    pub output_rate: i64,
    segments: Vec<Segment>,
    input_rate: i64,
    channels: u16,
    origin: f64,
    output_frames: i64,
    end: i64,
    pub paused: bool,
}

impl RawAudioStream {
    pub fn new(output_rate: i64) -> Self {
        Self {
            output_rate,
            segments: Vec::new(),
            input_rate: 0,
            channels: 2,
            origin: 0.0,
            output_frames: 0,
            end: 0,
            paused: false,
        }
    }

    /// `captureCheckpoint` in `audio/streams.ts` (JSON value form).
    pub fn capture_checkpoint(&self) -> Value {
        json!({
            "outputRate": self.output_rate,
            "inputRate": self.input_rate,
            "channels": self.channels,
            "origin": self.origin,
            "outputFrames": self.output_frames,
            "end": self.end,
            "paused": self.paused,
            "segments": self.segments.iter().map(|segment| json!({
                "begin": segment.begin,
                "end": segment.end,
                "samples": segment.samples,
            })).collect::<Vec<_>>(),
        })
    }

    /// `restoreCheckpoint` in `audio/streams.ts`.
    pub fn restore_checkpoint(value: &Value, output_rate: i64) -> Result<Self, SaveError> {
        let reader = SaveReader::with_path(value, "raw-pcm");
        let rate = reader.field("outputRate")?.integer(1)?;
        let mut stream = Self::new(rate);
        stream.input_rate = reader.field("inputRate")?.integer(0)?;
        stream.channels = reader.field("channels")?.choice_i64(&[1, 2])? as u16;
        stream.origin = reader.field("origin")?.finite()?;
        stream.output_frames = reader.field("outputFrames")?.integer(0)?;
        stream.end = reader.field("end")?.integer(0)?;
        stream.paused = reader.field("paused")?.boolean()?;
        stream.segments = reader.field("segments")?.list(|s| {
            let begin = s.field("begin")?.integer(0)?;
            let end = s.field("end")?.integer(begin)?;
            let samples = s.field("samples")?.list(|item| {
                let sample = item.integer(-32768)?;
                if sample > 32767 {
                    return item.fail("sample exceeds signed PCM");
                }
                Ok(sample as i16)
            })?;
            if (samples.len() as i64) != (end - begin) * i64::from(stream.channels) || begin == end
            {
                return s.fail::<Segment>("invalid PCM segment extent");
            }
            Ok(Segment {
                begin,
                end,
                samples,
            })
        })?;
        for index in 1..stream.segments.len() {
            if stream.segments[index - 1].end != stream.segments[index].begin {
                return Err(SaveError::from(
                    reader.fail::<()>("discontinuous PCM segments").unwrap_err(),
                ));
            }
        }
        let first = stream.segments.first();
        let last = stream.segments.last();
        if stream.origin < 0.0
            || first.is_some_and(|first| stream.source_position() < first.begin as f64)
            || last.is_some_and(|last| last.end != stream.end)
            || (stream.input_rate == 0 && !stream.segments.is_empty())
        {
            return Err(SaveError::from(
                reader.fail::<()>("invalid PCM cursor").unwrap_err(),
            ));
        }
        if !(1..=i64::MAX).contains(&output_rate) {
            return Err(SaveError::Range("Invalid PCM output rate".to_string()));
        }
        if rate == output_rate {
            Ok(stream)
        } else {
            Ok(stream.with_output_rate(output_rate))
        }
    }

    pub fn initialized(&self) -> bool {
        self.input_rate != 0
    }

    pub fn queued_source_frames(&self) -> i64 {
        (self.end as f64 - self.source_position()).max(0.0) as i64
    }

    pub fn source_position(&self) -> f64 {
        (self.origin
            + (self.output_frames as f64 * self.input_rate as f64) / (self.output_rate as f64))
            .floor()
    }

    /// Retain queued input and fractional phase when only the output device
    /// rate changes.
    pub fn with_output_rate(&self, output_rate: i64) -> Self {
        let mut next = Self::new(output_rate);
        next.segments.clone_from(&self.segments);
        next.input_rate = self.input_rate;
        next.channels = self.channels;
        next.origin = self.origin
            + (self.output_frames as f64 * self.input_rate as f64) / (self.output_rate as f64);
        next.end = self.end;
        next.paused = self.paused;
        next
    }

    pub fn queue(&mut self, chunk: &StreamPcm) -> Result<(), String> {
        if chunk.sample_rate < 1
            || chunk.source_sample < 0
            || !chunk.samples.len().is_multiple_of(chunk.channels as usize)
        {
            return Err("Invalid streamed PCM".to_string());
        }
        if chunk.reset_stream || self.input_rate == 0 {
            self.segments.clear();
            self.input_rate = chunk.sample_rate;
            self.channels = chunk.channels;
            self.origin = chunk.source_sample as f64;
            self.output_frames = 0;
            self.end = chunk.source_sample;
        }
        if chunk.sample_rate != self.input_rate || chunk.channels != self.channels {
            return Err("PCM stream format changed without reset".to_string());
        }
        if chunk.source_sample != self.end {
            return Err(format!(
                "PCM source discontinuity: expected {}, received {}",
                self.end, chunk.source_sample
            ));
        }
        let samples: Vec<i16> = match &chunk.samples {
            StreamSamples::I16(samples) => samples.clone(),
            StreamSamples::U8(bytes) => bytes
                .iter()
                .map(|value| ((i32::from(*value) - 128) << 8) as i16)
                .collect(),
        };
        let end = chunk.source_sample + (samples.len() as i64) / i64::from(chunk.channels);
        if end > chunk.source_sample {
            self.segments.push(Segment {
                begin: chunk.source_sample,
                end,
                samples,
            });
        }
        self.end = end;
        Ok(())
    }

    /// Music refills on demand; only a reset chunk starts a new resampling phase.
    pub fn mix(
        &mut self,
        frames: i64,
        gain: f64,
        refill: Option<&mut dyn FnMut() -> Option<StreamPcm>>,
    ) -> Result<Vec<f64>, String> {
        if frames < 0 {
            return Err("length cannot be negative".to_string());
        }
        let mut output = vec![0.0f64; (frames as usize) * 2];
        if self.paused {
            return Ok(output);
        }
        let mut refill = refill;
        for frame in 0..frames {
            let mut segment_index = 0;
            let mut position = self.source_position();
            loop {
                let segment = self.segments.get(segment_index);
                if segment.is_some_and(|segment| position < segment.end as f64) {
                    break;
                }
                if segment.is_some() {
                    self.segments.remove(0);
                    segment_index = 0;
                }
                if self.segments.get(segment_index).is_none() {
                    match refill.as_mut().and_then(|fill| fill()) {
                        Some(chunk) => self.queue(&chunk)?,
                        None => return Ok(output),
                    }
                }
                position = self.source_position();
            }
            let segment = &self.segments[segment_index];
            let index = ((position as i64 - segment.begin) * i64::from(self.channels)) as usize;
            let left = segment.samples.get(index);
            let right = if self.channels == 1 {
                left
            } else {
                segment.samples.get(index + 1)
            };
            let (left, right) = match (left, right) {
                (Some(a), Some(b)) => (*a, *b),
                _ => return Err("PCM source position outside queued segment".to_string()),
            };
            output[(frame as usize) * 2] = f64::from(left) * gain;
            output[(frame as usize) * 2 + 1] = f64::from(right) * gain;
            self.output_frames += 1;
        }
        Ok(output)
    }
}

/// Error type for checkpoint restore: `SaveFormatError` or the output-rate RangeError.
#[derive(Debug)]
pub enum SaveError {
    Format(quake_persistence::save_value::SaveFormatError),
    Range(String),
}

impl From<quake_persistence::save_value::SaveFormatError> for SaveError {
    fn from(error: quake_persistence::save_value::SaveFormatError) -> Self {
        SaveError::Format(error)
    }
}

impl std::fmt::Display for SaveError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SaveError::Format(error) => write!(f, "{error}"),
            SaveError::Range(message) => write!(f, "{message}"),
        }
    }
}

/// `AudioStreamTarget` in `audio/types.ts`: where a stream plays and how loud.
#[derive(Clone, Debug, PartialEq)]
pub struct AudioStreamTarget {
    pub id: String,
    pub audience: AudioAudience,
    pub gain: f64,
}

/// `AudioAudience` in `audio/types.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum AudioAudience {
    Seat(String),
    World,
}

/// Cinematic PCM lane target for one movie. A seat target stays on its seat;
/// every other target plays in the world audience. Gain defaults to 1.
pub fn cinematic_audio_target(
    id: &str,
    seat: Option<&str>,
    gain: Option<f64>,
) -> AudioStreamTarget {
    AudioStreamTarget {
        id: id.to_string(),
        audience: seat
            .map(|seat| AudioAudience::Seat(seat.to_string()))
            .unwrap_or(AudioAudience::World),
        gain: gain.unwrap_or(1.0),
    }
}
