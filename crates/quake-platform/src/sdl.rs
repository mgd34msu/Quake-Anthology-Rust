// SPDX-License-Identifier: GPL-2.0-or-later
//! SDL stub: records the surface and posts state, no FFI.
//! Port of `src/platform/` (subset).

use crate::input::KeyCode;

pub struct SdlSurface {
    pub width: u32,
    pub height: u32,
}

pub struct SdlStub {
    surface: SdlSurface,
    keys_pressed: u32,
    quit_requested: bool,
}

impl SdlStub {
    pub fn new(width: u32, height: u32) -> Self {
        Self {
            surface: SdlSurface { width, height },
            keys_pressed: 0,
            quit_requested: false,
        }
    }

    pub fn press_key(&mut self, _key: KeyCode) {
        self.keys_pressed += 1;
    }

    pub fn request_quit(&mut self) {
        self.quit_requested = true;
    }

    pub fn polls_quit(&self) -> bool {
        self.quit_requested
    }

    pub fn keys_pressed(&self) -> u32 {
        self.keys_pressed
    }

    pub fn surface(&self) -> &SdlSurface {
        &self.surface
    }
}

/// `sourceClipboardBytes`: Win32 `strtok(data, "\n\r\b")` keeps
/// leading delimiters; the first token (plus its NUL) is kept.
pub fn source_clipboard_bytes(bytes: &[u8]) -> Vec<u8> {
    let mut length = 0usize;
    let mut token = false;
    for byte in bytes {
        if *byte == 0 {
            break;
        }
        let delimiter = *byte == 10 || *byte == 13 || *byte == 8;
        if delimiter && token {
            break;
        }
        if !delimiter {
            token = true;
        }
        length += 1;
    }
    let mut result = vec![0u8; length + 1];
    result[..length].copy_from_slice(&bytes[..length]);
    result
}

/// `sdlDisplayIndex`: invalid indexes fall back to the main display.
pub fn sdl_display_index(requested: i64, count: i64) -> Result<i64, String> {
    if count <= 0 {
        return Err("SDL has no video displays".to_string());
    }
    Ok(if requested < 0 || requested >= count { 0 } else { requested })
}

/// `SdlDisplayMode` in `src/platform/sdl.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SdlDisplayMode {
    pub width: i64,
    pub height: i64,
    pub color_bits: i64,
    pub refresh_rate: i64,
}

/// `SdlDisplayModeRequest` in `src/platform/sdl.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SdlDisplayModeRequest {
    pub width: i64,
    pub height: i64,
    pub color_bits: i64,
    pub min_refresh: i64,
    pub max_refresh: i64,
}

/// `sdlMatchingDisplayMode`: the last exact matching mode wins.
pub fn sdl_matching_display_mode(
    modes: &[SdlDisplayMode],
    request: &SdlDisplayModeRequest,
) -> Option<usize> {
    let mut selected = None;
    for (index, mode) in modes.iter().enumerate() {
        if mode.width != request.width
            || mode.height != request.height
            || mode.color_bits != request.color_bits
        {
            continue;
        }
        if request.min_refresh != 0 && mode.refresh_rate < request.min_refresh {
            continue;
        }
        if request.max_refresh != 0 && mode.refresh_rate > request.max_refresh {
            continue;
        }
        selected = Some(index);
    }
    selected
}

/// `SdlEvent` in `src/platform/sdl.ts`: the decoded `SDL_Event` layout.
#[derive(Clone, Debug, PartialEq)]
pub enum SdlEvent {
    Quit { timestamp: u32 },
    Window { timestamp: u32, event: u8, data1: i32, data2: i32 },
    Key { timestamp: u32, down: bool, repeat: bool, scancode: i32, keycode: i32, modifiers: u16 },
    Text { timestamp: u32, text: String },
    MouseMotion { timestamp: u32, buttons: u32, x: i32, y: i32, dx: i32, dy: i32 },
    MouseButton { timestamp: u32, down: bool, button: u8, clicks: u8, x: i32, y: i32 },
    MouseWheel { timestamp: u32, x: i32, y: i32, precise_x: f32, precise_y: f32, flipped: bool },
    JoystickAxis { timestamp: u32, instance: i32, axis: u8, value: i16 },
    JoystickHat { timestamp: u32, instance: i32, hat: u8, value: u8 },
    JoystickButton { timestamp: u32, instance: i32, button: u8, down: bool },
    JoystickRemoved { timestamp: u32, instance: i32 },
    Unsupported { timestamp: u32, event_type: u32 },
}

fn sdl_u32(bytes: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap())
}

fn sdl_i32(bytes: &[u8], offset: usize) -> i32 {
    i32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap())
}

fn sdl_f32(bytes: &[u8], offset: usize) -> f32 {
    f32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap())
}

/// `decodeSdlEvent` in `src/platform/sdl.ts`.
pub fn decode_sdl_event(bytes: &[u8]) -> Result<SdlEvent, String> {
    let event_type = sdl_u32(bytes, 0);
    let timestamp = sdl_u32(bytes, 4);
    Ok(match event_type {
        0x100 => SdlEvent::Quit { timestamp },
        0x200 => SdlEvent::Window {
            timestamp,
            event: bytes[12],
            data1: sdl_i32(bytes, 16),
            data2: sdl_i32(bytes, 20),
        },
        0x300 | 0x301 => SdlEvent::Key {
            timestamp,
            down: event_type == 0x300,
            repeat: bytes[13] != 0,
            scancode: sdl_i32(bytes, 16),
            keycode: sdl_i32(bytes, 20),
            modifiers: u16::from_le_bytes(bytes[24..26].try_into().unwrap()),
        },
        0x303 => {
            let text_bytes = &bytes[12..44];
            let end = text_bytes.iter().position(|byte| *byte == 0).unwrap_or(text_bytes.len());
            let text = String::from_utf8(text_bytes[..end].to_vec())
                .map_err(|_| "Invalid SDL text event".to_string())?;
            SdlEvent::Text { timestamp, text }
        }
        0x400 => SdlEvent::MouseMotion {
            timestamp,
            buttons: sdl_u32(bytes, 16),
            x: sdl_i32(bytes, 20),
            y: sdl_i32(bytes, 24),
            dx: sdl_i32(bytes, 28),
            dy: sdl_i32(bytes, 32),
        },
        0x401 | 0x402 => SdlEvent::MouseButton {
            timestamp,
            down: event_type == 0x401,
            button: bytes[16],
            clicks: bytes[18],
            x: sdl_i32(bytes, 20),
            y: sdl_i32(bytes, 24),
        },
        0x403 => SdlEvent::MouseWheel {
            timestamp,
            x: sdl_i32(bytes, 16),
            y: sdl_i32(bytes, 20),
            precise_x: sdl_f32(bytes, 28),
            precise_y: sdl_f32(bytes, 32),
            flipped: sdl_u32(bytes, 24) == 1,
        },
        0x600 => SdlEvent::JoystickAxis {
            timestamp,
            instance: sdl_i32(bytes, 8),
            axis: bytes[12],
            value: i16::from_le_bytes(bytes[16..18].try_into().unwrap()),
        },
        0x602 => SdlEvent::JoystickHat {
            timestamp,
            instance: sdl_i32(bytes, 8),
            hat: bytes[12],
            value: bytes[13],
        },
        0x603 | 0x604 => SdlEvent::JoystickButton {
            timestamp,
            instance: sdl_i32(bytes, 8),
            button: bytes[12],
            down: event_type == 0x603,
        },
        0x606 => SdlEvent::JoystickRemoved {
            timestamp,
            instance: sdl_i32(bytes, 8),
        },
        _ => SdlEvent::Unsupported {
            timestamp,
            event_type,
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_helpers() {
        assert_eq!(sdl_display_index(1, 2).unwrap(), 1);
        assert_eq!(sdl_display_index(5, 2).unwrap(), 0);
        assert_eq!(sdl_display_index(-1, 2).unwrap(), 0);
        assert!(sdl_display_index(0, 0).is_err());
        let modes = [
            SdlDisplayMode { width: 1920, height: 1080, color_bits: 32, refresh_rate: 144 },
            SdlDisplayMode { width: 1920, height: 1080, color_bits: 32, refresh_rate: 240 },
        ];
        let request = SdlDisplayModeRequest {
            width: 1920,
            height: 1080,
            color_bits: 32,
            min_refresh: 100,
            max_refresh: 0,
        };
        assert_eq!(sdl_matching_display_mode(&modes, &request), Some(1));
        assert_eq!(sdl_matching_display_mode(&modes[..1], &request), Some(0));
    }

    #[test]
    fn event_decode() {
        let mut quit = vec![0u8; 56];
        quit[0..4].copy_from_slice(&0x100u32.to_le_bytes());
        quit[4..8].copy_from_slice(&42u32.to_le_bytes());
        assert_eq!(decode_sdl_event(&quit).unwrap(), SdlEvent::Quit { timestamp: 42 });
        let mut key = vec![0u8; 56];
        key[0..4].copy_from_slice(&0x300u32.to_le_bytes());
        key[4..8].copy_from_slice(&7u32.to_le_bytes());
        key[13] = 1;
        key[16..20].copy_from_slice(&65i32.to_le_bytes());
        key[20..24].copy_from_slice(&97i32.to_le_bytes());
        key[24..26].copy_from_slice(&5u16.to_le_bytes());
        assert_eq!(
            decode_sdl_event(&key).unwrap(),
            SdlEvent::Key {
                timestamp: 7,
                down: true,
                repeat: true,
                scancode: 65,
                keycode: 97,
                modifiers: 5,
            }
        );
        let mut unknown = vec![0u8; 56];
        unknown[0..4].copy_from_slice(&0x999u32.to_le_bytes());
        unknown[4..8].copy_from_slice(&1u32.to_le_bytes());
        assert_eq!(
            decode_sdl_event(&unknown).unwrap(),
            SdlEvent::Unsupported { timestamp: 1, event_type: 0x999 }
        );
    }

    #[test]
    fn clipboard_token() {
        assert_eq!(source_clipboard_bytes(b"hello world\0"), b"hello world\0");
        assert_eq!(source_clipboard_bytes(b"first\nsecond\0"), b"first\0");
        assert_eq!(source_clipboard_bytes(b"\nlead\0"), b"\nlead\0");
    }

    #[test]
    fn stub_records_surface_and_quit() {
        let mut stub = SdlStub::new(800, 600);
        stub.press_key(KeyCode::Up);
        assert_eq!(stub.keys_pressed(), 1);
        assert_eq!(stub.surface().width, 800);
        stub.request_quit();
        assert!(stub.polls_quit());
    }
}

// ---------------------------------------------------------------------------
// Buffered SDL audio device. Port of `src/platform/audio.ts`
// (`SdlAudioOptions`, `SdlAudioDevice`, `SdlAudioUnavailableError`).
// No SDL FFI backend exists in this crate (`SdlStub` states it as
// "no FFI"), so the queued audio lives in memory: the device exposes
// the exact format validation, probing, queueing, pause and playback
// accounting of the TS class over a buffered port. SDL2/SDL3 library
// loading, device enumeration, hardware buffer negotiation and the
// performance-counter clock are the OS-backend remainder; the buffered
// device accepts any valid device name and reports an empty output
// list until that backend lands.

/// `SdlAudioOptions` in `src/platform/audio.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct SdlAudioOptions {
    pub sample_rate: i64,
    pub channels: u8,
    pub sample_bits: u8,
    pub device_name: Option<String>,
    pub buffer_frames: i64,
}

impl Default for SdlAudioOptions {
    fn default() -> Self {
        Self {
            sample_rate: 44100,
            channels: 2,
            sample_bits: 16,
            device_name: None,
            buffer_frames: 1024,
        }
    }
}

/// An unavailable native device leaves source `SNDDMA_Init`
/// unstarted (`SdlAudioUnavailableError`).
#[derive(Clone, Debug, PartialEq)]
pub struct SdlAudioUnavailableError(pub String);

impl std::fmt::Display for SdlAudioUnavailableError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl std::error::Error for SdlAudioUnavailableError {}

/// Audio open failure: `Invalid` mirrors the plain `Error`s the TS
/// class throws for bad options, `Unavailable` the
/// `SdlAudioUnavailableError` device failures.
#[derive(Clone, Debug, PartialEq)]
pub enum SdlAudioError {
    Invalid(String),
    Unavailable(SdlAudioUnavailableError),
}

impl std::fmt::Display for SdlAudioError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SdlAudioError::Invalid(message) => write!(f, "{message}"),
            SdlAudioError::Unavailable(error) => write!(f, "{error}"),
        }
    }
}

impl std::error::Error for SdlAudioError {}

impl SdlAudioError {
    pub fn invalid(message: &str) -> Self {
        Self::Invalid(message.to_string())
    }

    pub fn unavailable(message: &str) -> Self {
        Self::Unavailable(SdlAudioUnavailableError(message.to_string()))
    }

    pub fn is_unavailable(&self) -> bool {
        matches!(self, Self::Unavailable(_))
    }
}

/// `state` in `src/platform/audio.ts`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SdlAudioState {
    Paused,
    Playing,
    Closed,
}

struct BufferedPort {
    queue: std::collections::VecDeque<u8>,
}

impl BufferedPort {
    fn queued_bytes(&self) -> usize {
        self.queue.len()
    }

    fn put(&mut self, bytes: &[u8]) {
        self.queue.extend(bytes.iter().copied());
    }

    fn clear(&mut self) {
        self.queue.clear();
    }
}

/// Buffered `SdlAudioDevice` (`src/platform/audio.ts`).
pub struct SdlAudioDevice {
    device: Option<BufferedPort>,
    pub sample_rate: i64,
    pub channels: u8,
    pub sample_bits: u8,
    pub device_name: Option<String>,
    pub buffer_frames: i64,
    pub max_queued_frames: i64,
    elapsed_playing: std::time::Duration,
    playing_since: Option<std::time::Instant>,
}

pub const SDL_AUDIO_MAX_SAFE_FRAMES: i64 = 9_007_199_254_740_991;

impl SdlAudioDevice {
    fn validate(options: &SdlAudioOptions) -> Result<(), SdlAudioError> {
        if !(8000..=192000).contains(&options.sample_rate) {
            return Err(SdlAudioError::invalid(
                "Audio sample rate must be an integer in 8000..192000 Hz",
            ));
        }
        if options.channels != 1 && options.channels != 2 {
            return Err(SdlAudioError::invalid("Audio channels must be mono or stereo"));
        }
        if options.sample_bits != 8 && options.sample_bits != 16 {
            return Err(SdlAudioError::invalid("Audio sample bits must be 8 or 16"));
        }
        if let Some(name) = &options.device_name {
            if name.is_empty() || name.contains('\0') {
                return Err(SdlAudioError::invalid(
                    "Audio device name must be nonempty and contain no NUL",
                ));
            }
        }
        if !(1..=32768).contains(&options.buffer_frames) {
            return Err(SdlAudioError::invalid(
                "Audio buffer frames must be an integer in 1..32768",
            ));
        }
        Ok(())
    }

    /// Enumerated output names. The SDL backend is the OS-backend
    /// remainder, so the buffered device enumerates none.
    pub fn output_device_names() -> Vec<String> {
        Vec::new()
    }

    /// `SdlAudioDevice.open` over the buffered port.
    pub fn open(options: SdlAudioOptions) -> Result<Self, SdlAudioError> {
        Self::validate(&options)?;
        let mut port = BufferedPort {
            queue: std::collections::VecDeque::new(),
        };
        // Both adapters must expose exact input-byte counts while
        // paused, including resampling tails: probe then clear.
        let channels = options.channels as usize;
        let probe_bytes: Vec<u8> = if options.sample_bits == 16 {
            vec![0u8; channels * 8 * 2]
        } else {
            vec![128u8; channels * 8]
        };
        port.put(&probe_bytes);
        let queued_bytes = port.queued_bytes();
        port.clear();
        if queued_bytes != probe_bytes.len() || port.queued_bytes() != 0 {
            return Err(SdlAudioError::unavailable(
                "SDL audio driver cannot report exact queued input frames at this sample rate",
            ));
        }
        Ok(Self {
            device: Some(port),
            sample_rate: options.sample_rate,
            channels: options.channels,
            sample_bits: options.sample_bits,
            device_name: options.device_name,
            buffer_frames: options.buffer_frames,
            max_queued_frames: options.sample_rate * 2,
            elapsed_playing: std::time::Duration::ZERO,
            playing_since: None,
        })
    }

    fn opened(&self) -> Result<(), String> {
        if self.device.is_none() {
            return Err("SDL audio device is closed".to_string());
        }
        Ok(())
    }

    fn frame_bytes(&self) -> usize {
        self.channels as usize * (self.sample_bits as usize / 8)
    }

    fn playing_duration(&self) -> std::time::Duration {
        match self.playing_since {
            None => self.elapsed_playing,
            Some(started) => self.elapsed_playing + started.elapsed(),
        }
    }

    /// Queued input frames, `SdlAudioDevice.queuedFrames`.
    pub fn queued_frames(&self) -> Result<i64, String> {
        self.opened()?;
        let bytes = self.device.as_ref().map(|port| port.queued_bytes()).unwrap_or(0);
        let frame_bytes = self.frame_bytes();
        if frame_bytes == 0 || bytes % frame_bytes != 0 {
            return Err("SDL queued audio size is not frame aligned".to_string());
        }
        Ok((bytes / frame_bytes) as i64)
    }

    /// Logical playing time, including empty-queue silence; not a
    /// speaker-position measurement (`playbackFrames`).
    pub fn playback_frames(&self) -> Result<i64, String> {
        self.opened()?;
        let nanos = self.playing_duration().as_nanos() as u128;
        let frames = nanos * self.sample_rate as u128 / 1_000_000_000u128;
        if frames > SDL_AUDIO_MAX_SAFE_FRAMES as u128 {
            return Err("SDL playback clock exceeds safe frame positions".to_string());
        }
        Ok(frames as i64)
    }

    fn queue_bytes(&mut self, bytes: &[u8], format16: bool) -> Result<(), String> {
        self.opened()?;
        if format16 != (self.sample_bits == 16) {
            return Err("Audio samples do not match the device format".to_string());
        }
        let channels = self.channels as usize;
        let samples = if format16 { bytes.len() / 2 } else { bytes.len() };
        if samples % channels != 0 {
            return Err("Audio sample count is not channel aligned".to_string());
        }
        let frames = (samples / channels) as i64;
        if self.queued_frames()? + frames > self.max_queued_frames {
            return Err("SDL audio queue exceeds the two-second limit".to_string());
        }
        if !bytes.is_empty() {
            if let Some(port) = self.device.as_mut() {
                port.put(bytes);
            }
        }
        Ok(())
    }

    /// Queue 16-bit samples (`Int16Array` leg of `queue`).
    pub fn queue_i16(&mut self, samples: &[i16]) -> Result<(), String> {
        if self.sample_bits != 16 {
            return Err("Audio samples do not match the device format".to_string());
        }
        let mut bytes = Vec::with_capacity(samples.len() * 2);
        for sample in samples {
            bytes.extend_from_slice(&sample.to_le_bytes());
        }
        self.queue_bytes(&bytes, true)
    }

    /// Queue 8-bit samples (`Uint8Array` leg of `queue`).
    pub fn queue_u8(&mut self, samples: &[u8]) -> Result<(), String> {
        if self.sample_bits != 8 {
            return Err("Audio samples do not match the device format".to_string());
        }
        self.queue_bytes(samples, false)
    }

    pub fn clear(&mut self) -> Result<(), String> {
        self.opened()?;
        if let Some(port) = self.device.as_mut() {
            port.clear();
        }
        Ok(())
    }

    pub fn pause(&mut self) -> Result<(), String> {
        self.opened()?;
        if self.playing_since.is_none() {
            return Ok(());
        }
        self.elapsed_playing = self.playing_duration();
        self.playing_since = None;
        Ok(())
    }

    pub fn resume(&mut self) -> Result<(), String> {
        self.opened()?;
        if self.playing_since.is_some() {
            return Ok(());
        }
        self.playing_since = Some(std::time::Instant::now());
        Ok(())
    }

    pub fn start(&mut self) -> Result<(), String> {
        self.resume()
    }

    /// True when a named output is no longer enumerated (unplugged);
    /// the system default follows SDL's own rerouting. The buffered
    /// device has no enumeration to compare against.
    pub fn removed(&self) -> Result<bool, String> {
        self.opened()?;
        Ok(false)
    }

    pub fn state(&self) -> SdlAudioState {
        match &self.device {
            None => SdlAudioState::Closed,
            Some(_) if self.playing_since.is_none() => SdlAudioState::Paused,
            Some(_) => SdlAudioState::Playing,
        }
    }

    pub fn close(&mut self) -> Result<(), String> {
        let device = self.device.take();
        if device.is_none() {
            return Ok(());
        }
        self.playing_since = None;
        Ok(())
    }

    /// `queuedBytes`: bytes the port would report to SDL.
    pub fn queued_bytes(&self) -> Result<usize, String> {
        self.opened()?;
        Ok(self.device.as_ref().map(|port| port.queued_bytes()).unwrap_or(0))
    }
}

impl Drop for SdlAudioDevice {
    fn drop(&mut self) {
        let _ = self.close();
    }
}

#[cfg(test)]
mod sdl_audio_tests {
    use super::*;

    fn stereo16() -> SdlAudioOptions {
        SdlAudioOptions::default()
    }

    #[test]
    fn open_defaults_and_probes() {
        let device = SdlAudioDevice::open(stereo16()).unwrap();
        assert_eq!(device.sample_rate, 44100);
        assert_eq!(device.channels, 2);
        assert_eq!(device.sample_bits, 16);
        assert_eq!(device.buffer_frames, 1024);
        assert_eq!(device.max_queued_frames, 88200);
        assert_eq!(device.state(), SdlAudioState::Paused);
        assert_eq!(device.queued_frames().unwrap(), 0);
        assert_eq!(device.queued_bytes().unwrap(), 0);
        assert_eq!(SdlAudioDevice::output_device_names(), Vec::<String>::new());
    }

    #[test]
    fn open_rejects_bad_options() {
        let mut too_low = stereo16();
        too_low.sample_rate = 7999;
        assert_eq!(
            SdlAudioDevice::open(too_low).err().unwrap().to_string(),
            "Audio sample rate must be an integer in 8000..192000 Hz"
        );
        let mut bad_channels = stereo16();
        bad_channels.channels = 3;
        assert_eq!(
            SdlAudioDevice::open(bad_channels).err().unwrap().to_string(),
            "Audio channels must be mono or stereo"
        );
        let mut bad_bits = stereo16();
        bad_bits.sample_bits = 24;
        assert_eq!(
            SdlAudioDevice::open(bad_bits).err().unwrap().to_string(),
            "Audio sample bits must be 8 or 16"
        );
        let mut bad_name = stereo16();
        bad_name.device_name = Some("".to_string());
        assert_eq!(
            SdlAudioDevice::open(bad_name).err().unwrap().to_string(),
            "Audio device name must be nonempty and contain no NUL"
        );
        let mut bad_buffer = stereo16();
        bad_buffer.buffer_frames = 0;
        assert_eq!(
            SdlAudioDevice::open(bad_buffer).err().unwrap().to_string(),
            "Audio buffer frames must be an integer in 1..32768"
        );
        assert!(!SdlAudioError::invalid("x").is_unavailable());
        assert!(SdlAudioError::unavailable("x").is_unavailable());
    }

    #[test]
    fn queues_aligns_and_caps() {
        let mut device = SdlAudioDevice::open(stereo16()).unwrap();
        device.queue_i16(&[100, -100, 200, -200]).unwrap();
        assert_eq!(device.queued_frames().unwrap(), 2);
        assert_eq!(device.queued_bytes().unwrap(), 8);
        // Odd sample count is not channel aligned.
        assert_eq!(
            device.queue_i16(&[1, 2, 3]).unwrap_err(),
            "Audio sample count is not channel aligned"
        );
        // 8-bit leg mismatches a 16-bit device.
        assert_eq!(
            device.queue_u8(&[128]).unwrap_err(),
            "Audio samples do not match the device format"
        );
        // The two-second cap holds.
        let mut capped = SdlAudioDevice::open(stereo16()).unwrap();
        capped.queue_i16(&vec![0i16; (capped.max_queued_frames as usize) * 2]).unwrap();
        assert_eq!(capped.queued_frames().unwrap(), capped.max_queued_frames);
        assert_eq!(
            capped.queue_i16(&[0, 0]).unwrap_err(),
            "SDL audio queue exceeds the two-second limit"
        );
        // Empty queue is a no-op success.
        capped.clear().unwrap();
        assert_eq!(capped.queued_frames().unwrap(), 0);
    }

    #[test]
    fn eight_bit_and_mono() {
        let mut device = SdlAudioDevice::open(SdlAudioOptions {
            sample_rate: 8000,
            channels: 1,
            sample_bits: 8,
            device_name: Some("device-a".to_string()),
            buffer_frames: 64,
        })
        .unwrap();
        assert_eq!(device.device_name.as_deref(), Some("device-a"));
        device.queue_u8(&[0, 255, 128]).unwrap();
        assert_eq!(device.queued_frames().unwrap(), 3);
        assert_eq!(device.queued_bytes().unwrap(), 3);
    }

    #[test]
    fn pause_resume_close() {
        let mut device = SdlAudioDevice::open(stereo16()).unwrap();
        device.pause().unwrap();
        assert_eq!(device.state(), SdlAudioState::Paused);
        device.resume().unwrap();
        assert_eq!(device.state(), SdlAudioState::Playing);
        device.start().unwrap();
        assert_eq!(device.state(), SdlAudioState::Playing);
        let first = device.playback_frames().unwrap();
        std::thread::sleep(std::time::Duration::from_millis(5));
        assert!(device.playback_frames().unwrap() >= first);
        device.pause().unwrap();
        assert_eq!(device.state(), SdlAudioState::Paused);
        let frozen = device.playback_frames().unwrap();
        std::thread::sleep(std::time::Duration::from_millis(2));
        assert_eq!(device.playback_frames().unwrap(), frozen);
        assert_eq!(device.removed().unwrap(), false);
        device.close().unwrap();
        assert_eq!(device.state(), SdlAudioState::Closed);
        device.close().unwrap();
        assert_eq!(device.queued_frames().unwrap_err(), "SDL audio device is closed");
    }
}

// ---------------------------------------------------------------------------
// Dynamic loader records. Port of `src/platform/native-libraries.ts`
// (`NativeLibrary`, `nativeLibraryCandidates`, `openNativeLibrary`,
// `defaultOpenGlDriver`) plus the symbol tables of
// `src/platform/audio.ts` (SDL2/SDL3 audio) and `src/platform/sdl.ts`
// (SDL2 video). `std` has no `dlopen`, so the records model the
// candidates and symbols; the real `dlopen` is the named remainder
// below (`DlopenRemainder`).

/// `NativeLibrary` in `src/platform/native-libraries.ts`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeLibrary {
    Sdl2,
    Sdl3,
    Gl,
    VorbisFile,
    TheoraDec,
    Freetype,
}

impl NativeLibrary {
    pub fn name(self) -> &'static str {
        match self {
            Self::Sdl2 => "sdl2",
            Self::Sdl3 => "sdl3",
            Self::Gl => "gl",
            Self::VorbisFile => "vorbisfile",
            Self::TheoraDec => "theoradec",
            Self::Freetype => "freetype",
        }
    }

    /// Override environment variable (`variables` in TS).
    pub fn env_var(self) -> &'static str {
        match self {
            Self::Sdl2 => "QUAKE_SDL2_LIBRARY",
            Self::Sdl3 => "QUAKE_SDL3_LIBRARY",
            Self::Gl => "QUAKE_GL_LIBRARY",
            Self::VorbisFile => "QUAKE_VORBISFILE_LIBRARY",
            Self::TheoraDec => "QUAKE_THEORA_LIBRARY",
            Self::Freetype => "QUAKE_FREETYPE_LIBRARY",
        }
    }

    /// Linux sonames (`linuxNames` in TS).
    pub fn linux_names(self) -> &'static [&'static str] {
        match self {
            Self::Sdl2 => &["libSDL2-2.0.so.0", "libSDL2.so"],
            Self::Sdl3 => &["libSDL3.so.0", "libSDL3.so"],
            Self::Gl => &["libGL.so.1", "libGL.so"],
            Self::VorbisFile => &["libvorbisfile.so.3", "libvorbisfile.so"],
            Self::TheoraDec => &["libtheoradec.so.2", "libtheoradec.so"],
            Self::Freetype => &["libfreetype.so.6", "libfreetype.so"],
        }
    }

    /// Windows DLL names (`win32` leg of `nativeLibraryCandidates`).
    pub fn windows_names(self) -> &'static [&'static str] {
        match self {
            Self::Sdl3 => &["SDL3.dll"],
            Self::Sdl2 => &["SDL2.dll"],
            Self::Gl => &["opengl32.dll"],
            Self::VorbisFile => &["libvorbisfile-3.dll", "vorbisfile.dll"],
            Self::TheoraDec => &["libtheoradec-1.dll", "theoradec.dll"],
            Self::Freetype => &["freetype.dll", "libfreetype-6.dll", "freetype6.dll"],
        }
    }

    /// macOS bundle names (`darwin` leg, GL uses the system driver).
    pub fn darwin_names(self) -> &'static [&'static str] {
        match self {
            Self::Sdl3 => &["libSDL3.0.dylib", "libSDL3.dylib"],
            Self::Sdl2 => &["libSDL2-2.0.0.dylib", "libSDL2.dylib"],
            Self::Gl => &["/System/Library/Frameworks/OpenGL.framework/Libraries/libGL.dylib"],
            Self::VorbisFile => &["libvorbisfile.3.dylib", "libvorbisfile.dylib"],
            Self::TheoraDec => &["libtheoradec.2.dylib", "libtheoradec.dylib"],
            Self::Freetype => &["libfreetype.6.dylib", "libfreetype.dylib"],
        }
    }
}

/// `NativeLibraryOptions` in `src/platform/native-libraries.ts`.
#[derive(Clone, Debug, Default)]
pub struct NativeLibraryOptions {
    pub platform: Option<String>,
    pub exec_path: Option<String>,
    pub home_directory: Option<String>,
    pub environment: std::collections::HashMap<String, String>,
}

impl NativeLibraryOptions {
    /// Options from the process environment (`process.env` leg).
    pub fn from_process(exec_path: &str, home_directory: &str) -> Self {
        let mut environment = std::collections::HashMap::new();
        for name in ["QUAKE_SDL2_LIBRARY", "QUAKE_SDL3_LIBRARY", "QUAKE_GL_LIBRARY", "QUAKE_VORBISFILE_LIBRARY", "QUAKE_THEORA_LIBRARY", "QUAKE_FREETYPE_LIBRARY"] {
            if let Ok(value) = std::env::var(name) {
                environment.insert(name.to_string(), value);
            }
        }
        Self {
            platform: None,
            exec_path: Some(exec_path.to_string()),
            home_directory: Some(home_directory.to_string()),
            environment,
        }
    }

    pub fn resolve_platform(&self) -> String {
        self.platform.clone().unwrap_or_else(|| {
            if cfg!(target_os = "windows") {
                "win32".to_string()
            } else if cfg!(target_os = "macos") {
                "darwin".to_string()
            } else if cfg!(target_os = "linux") {
                "linux".to_string()
            } else {
                std::env::consts::OS.to_string()
            }
        })
    }
}

fn join_posix(directory: &str, name: &str) -> String {
    if directory.ends_with('/') {
        format!("{directory}{name}")
    } else {
        format!("{directory}/{name}")
    }
}

fn posix_dirname(path: &str) -> String {
    match path.rfind('/') {
        Some(0) => "/".to_string(),
        Some(index) => path[..index].to_string(),
        None => ".".to_string(),
    }
}

/// `nativeLibraryCandidates` (`native-libraries.ts`): ordered loader
/// inputs, not evidence that a library exists or can be loaded.
pub fn native_library_candidates(kind: NativeLibrary, options: &NativeLibraryOptions) -> Result<Vec<String>, String> {
    let variable = kind.env_var();
    if let Some(override_value) = options.environment.get(variable) {
        if override_value.is_empty() || override_value.contains('\0') {
            return Err(format!("{variable} must be nonempty and contain no NUL"));
        }
        return Ok(vec![override_value.clone()]);
    }
    let platform = options.resolve_platform();
    let exec_path = options.exec_path.clone().unwrap_or_else(|| "/quake-anthology".to_string());
    let executable_directory = posix_dirname(&exec_path);
    let mut names: Vec<String> = Vec::new();
    let mut installed: Vec<String> = Vec::new();
    match platform.as_str() {
        "linux" => names.extend(kind.linux_names().iter().map(ToString::to_string)),
        "win32" => names.extend(kind.windows_names().iter().map(ToString::to_string)),
        "darwin" => {
            names.extend(kind.darwin_names().iter().map(ToString::to_string));
            for directory in ["/opt/homebrew/lib", "/usr/local/lib"] {
                for name in &names {
                    if !name.starts_with('/') {
                        installed.push(join_posix(directory, name));
                    }
                }
            }
            if kind == NativeLibrary::Sdl2 || kind == NativeLibrary::Sdl3 {
                let framework = if kind == NativeLibrary::Sdl3 { "SDL3.framework/SDL3" } else { "SDL2.framework/SDL2" };
                let home = options.home_directory.clone().unwrap_or_else(|| "/home/user".to_string());
                for directory in [
                    executable_directory.clone(),
                    join_posix(&home, "Library/Frameworks"),
                    "/Library/Frameworks".to_string(),
                ] {
                    installed.push(join_posix(&directory, framework));
                }
            }
        }
        other => return Err(format!("Native {} libraries are unsupported on {other}", kind.name())),
    }
    let mut candidates: Vec<String> = names.iter().map(|name| join_posix(&executable_directory, name)).collect();
    candidates.extend(installed);
    candidates.extend(names);
    Ok(candidates)
}

/// `defaultOpenGlDriver` (`native-libraries.ts`).
pub fn default_open_gl_driver(platform: &str) -> Result<String, String> {
    match platform {
        "linux" => Ok("libGL.so.1".to_string()),
        "darwin" => Ok("/System/Library/Frameworks/OpenGL.framework/Libraries/libGL.dylib".to_string()),
        "win32" => Ok("opengl32.dll".to_string()),
        other => Err(format!("OpenGL is unsupported on {other}")),
    }
}

/// Aggregate loader failure (`openNativeLibrary`): every attempted
/// candidate with its failure message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeLoadFailure {
    pub candidate: String,
    pub message: String,
}

/// `openNativeLibrary` (`native-libraries.ts`): try each candidate
/// through `opener` (the `dlopen` call site). The real `dlopen`
/// needs an FFI crate, so the opener is injected; a build without
/// one passes a closure that always fails and receives the full
/// aggregate error.
pub fn open_native_library<T>(
    kind: NativeLibrary,
    options: &NativeLibraryOptions,
    opener: &mut dyn FnMut(&str) -> Result<T, String>,
) -> Result<T, Vec<NativeLoadFailure>> {
    let candidates = native_library_candidates(kind, options).map_err(|message| {
        vec![NativeLoadFailure { candidate: String::new(), message }]
    })?;
    let mut failures = Vec::new();
    for candidate in &candidates {
        match opener(candidate) {
            Ok(loaded) => return Ok(loaded),
            Err(message) => failures.push(NativeLoadFailure { candidate: candidate.clone(), message }),
        }
    }
    Err(failures)
}

/// Named remainder: real `dlopen` symbol resolution. `std` has no
/// `dlopen`/`dlsym`; a build with an FFI crate implements `opener`
/// as `dlopen(path, table)` and resolves `table` below. Until then
/// every candidate fails and the aggregate above is the error.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DlopenRemainder;

impl std::fmt::Display for DlopenRemainder {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "dlopen is unavailable in this build; pass a real loader opener to open_native_library")
    }
}

impl std::error::Error for DlopenRemainder {}

/// One `dlopen` symbol record: name plus argument/return shapes
/// (`args`/`returns` in the TS `dlopen` tables).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SdlSymbol {
    pub name: &'static str,
    pub args: &'static [&'static str],
    pub returns: &'static str,
}

const fn sym(name: &'static str, args: &'static [&'static str], returns: &'static str) -> SdlSymbol {
    SdlSymbol { name, args, returns }
}

/// SDL2 audio symbol table (`loadSdl2` in `audio.ts`).
pub const SDL2_AUDIO_SYMBOLS: &[SdlSymbol] = &[
    sym("SDL_SetMainReady", &[], "void"),
    sym("SDL_InitSubSystem", &["u32"], "i32"),
    sym("SDL_SetHint", &["buffer", "buffer"], "i32"),
    sym("SDL_GetHint", &["buffer"], "ptr"),
    sym("SDL_QuitSubSystem", &["u32"], "void"),
    sym("SDL_GetError", &[], "cstring"),
    sym("SDL_GetNumAudioDevices", &["i32"], "i32"),
    sym("SDL_GetAudioDeviceName", &["i32", "i32"], "cstring"),
    sym("SDL_GetPerformanceCounter", &[], "u64"),
    sym("SDL_GetPerformanceFrequency", &[], "u64"),
    sym("SDL_OpenAudioDevice", &["ptr", "i32", "buffer", "buffer", "i32"], "u32"),
    sym("SDL_QueueAudio", &["u32", "buffer", "u32"], "i32"),
    sym("SDL_GetQueuedAudioSize", &["u32"], "u32"),
    sym("SDL_PauseAudioDevice", &["u32", "i32"], "void"),
    sym("SDL_ClearQueuedAudio", &["u32"], "void"),
    sym("SDL_CloseAudioDevice", &["u32"], "void"),
];

/// SDL3 audio symbol table (`loadSdl3` in `audio.ts`).
pub const SDL3_AUDIO_SYMBOLS: &[SdlSymbol] = &[
    sym("SDL_SetMainReady", &[], "void"),
    sym("SDL_InitSubSystem", &["u32"], "bool"),
    sym("SDL_SetHint", &["buffer", "buffer"], "bool"),
    sym("SDL_GetHint", &["buffer"], "ptr"),
    sym("SDL_QuitSubSystem", &["u32"], "void"),
    sym("SDL_GetError", &[], "cstring"),
    sym("SDL_GetAudioPlaybackDevices", &["buffer"], "ptr"),
    sym("SDL_GetAudioDeviceName", &["u32"], "cstring"),
    sym("SDL_free", &["ptr"], "void"),
    sym("SDL_GetAudioDeviceFormat", &["u32", "buffer", "buffer"], "bool"),
    sym("SDL_GetAudioStreamDevice", &["ptr"], "u32"),
    sym("SDL_GetAudioStreamFormat", &["ptr", "buffer", "ptr"], "bool"),
    sym("SDL_OpenAudioDeviceStream", &["u32", "buffer", "ptr", "ptr"], "ptr"),
    sym("SDL_GetAudioStreamQueued", &["ptr"], "i32"),
    sym("SDL_PutAudioStreamData", &["ptr", "buffer", "i32"], "bool"),
    sym("SDL_ClearAudioStream", &["ptr"], "bool"),
    sym("SDL_PauseAudioStreamDevice", &["ptr"], "bool"),
    sym("SDL_ResumeAudioStreamDevice", &["ptr"], "bool"),
    sym("SDL_DestroyAudioStream", &["ptr"], "void"),
    sym("SDL_GetPerformanceCounter", &[], "u64"),
    sym("SDL_GetPerformanceFrequency", &[], "u64"),
];

/// SDL2 video symbol table (`loadSdl` in `sdl.ts`, window/context,
/// clipboard, display, input, renderer, events, GL). Audio shares
/// `SDL_InitSubSystem`/`SDL_SetHint` with the audio tables above.
pub const SDL2_VIDEO_SYMBOLS: &[SdlSymbol] = &[
    sym("SDL_SetMainReady", &[], "void"),
    sym("SDL_InitSubSystem", &["u32"], "i32"),
    sym("SDL_SetHint", &["buffer", "buffer"], "i32"),
    sym("SDL_QuitSubSystem", &["u32"], "void"),
    sym("SDL_GetError", &[], "cstring"),
    sym("SDL_OpenURL", &["buffer"], "i32"),
    sym("SDL_GetClipboardText", &[], "ptr"),
    sym("SDL_SetClipboardText", &["buffer"], "i32"),
    sym("SDL_free", &["ptr"], "void"),
    sym("SDL_ShowWindow", &["ptr"], "void"),
    sym("SDL_GetWindowPosition", &["ptr", "buffer", "buffer"], "void"),
    sym("SDL_SetWindowPosition", &["ptr", "i32", "i32"], "void"),
    sym("SDL_RaiseWindow", &["ptr"], "void"),
    sym("SDL_MaximizeWindow", &["ptr"], "void"),
    sym("SDL_MinimizeWindow", &["ptr"], "void"),
    sym("SDL_RestoreWindow", &["ptr"], "void"),
    sym("SDL_GetWindowDisplayMode", &["ptr", "buffer"], "i32"),
    sym("SDL_HideWindow", &["ptr"], "void"),
    sym("SDL_CreateWindow", &["buffer", "i32", "i32", "i32", "i32", "u32"], "ptr"),
    sym("SDL_DestroyWindow", &["ptr"], "void"),
    sym("SDL_GetWindowID", &["ptr"], "u32"),
    sym("SDL_GetWindowFlags", &["ptr"], "u32"),
    sym("SDL_SetWindowSize", &["ptr", "i32", "i32"], "void"),
    sym("SDL_GetWindowSize", &["ptr", "buffer", "buffer"], "void"),
    sym("SDL_GetWindowSizeInPixels", &["ptr", "buffer", "buffer"], "void"),
    sym("SDL_SetWindowFullscreen", &["ptr", "u32"], "i32"),
    sym("SDL_GetWindowDisplayIndex", &["ptr"], "i32"),
    sym("SDL_GetNumVideoDisplays", &[], "i32"),
    sym("SDL_GetDisplayBounds", &["i32", "buffer"], "i32"),
    sym("SDL_GetDisplayName", &["i32"], "cstring"),
    sym("SDL_GetNumDisplayModes", &["i32"], "i32"),
    sym("SDL_GetDisplayMode", &["i32", "i32", "buffer"], "i32"),
    sym("SDL_GetCurrentDisplayMode", &["i32", "buffer"], "i32"),
    sym("SDL_GetClosestDisplayMode", &["i32", "buffer", "buffer"], "ptr"),
    sym("SDL_SetWindowDisplayMode", &["ptr", "buffer"], "i32"),
    sym("SDL_GetWindowGammaRamp", &["ptr", "buffer", "buffer", "buffer"], "i32"),
    sym("SDL_SetWindowGammaRamp", &["ptr", "buffer", "buffer", "buffer"], "i32"),
    sym("SDL_CalculateGammaRamp", &["f32", "buffer"], "void"),
    sym("SDL_GetTicks", &[], "u32"),
    sym("SDL_SetRelativeMouseMode", &["i32"], "i32"),
    sym("SDL_GetRelativeMouseMode", &[], "i32"),
    sym("SDL_StartTextInput", &[], "void"),
    sym("SDL_StopTextInput", &[], "void"),
    sym("SDL_NumJoysticks", &[], "i32"),
    sym("SDL_JoystickOpen", &["i32"], "ptr"),
    sym("SDL_JoystickClose", &["ptr"], "void"),
    sym("SDL_JoystickInstanceID", &["ptr"], "i32"),
    sym("SDL_JoystickName", &["ptr"], "cstring"),
    sym("SDL_JoystickNumAxes", &["ptr"], "i32"),
    sym("SDL_JoystickNumButtons", &["ptr"], "i32"),
    sym("SDL_JoystickNumHats", &["ptr"], "i32"),
    sym("SDL_JoystickNumBalls", &["ptr"], "i32"),
    sym("SDL_JoystickGetAxis", &["ptr", "i32"], "i16"),
    sym("SDL_JoystickGetHat", &["ptr", "i32"], "u8"),
    sym("SDL_JoystickGetButton", &["ptr", "i32"], "u8"),
    sym("SDL_JoystickUpdate", &[], "void"),
    sym("SDL_CreateRenderer", &["ptr", "i32", "u32"], "ptr"),
    sym("SDL_DestroyRenderer", &["ptr"], "void"),
    sym("SDL_GetRendererOutputSize", &["ptr", "buffer", "buffer"], "i32"),
    sym("SDL_CreateTexture", &["ptr", "u32", "i32", "i32", "i32"], "ptr"),
    sym("SDL_DestroyTexture", &["ptr"], "void"),
    sym("SDL_SetTextureBlendMode", &["ptr", "i32"], "i32"),
    sym("SDL_UpdateTexture", &["ptr", "ptr", "buffer", "i32"], "i32"),
    sym("SDL_RenderCopy", &["ptr", "ptr", "ptr", "ptr"], "i32"),
    sym("SDL_RenderPresent", &["ptr"], "void"),
    sym("SDL_RenderReadPixels", &["ptr", "ptr", "u32", "buffer", "i32"], "i32"),
    sym("SDL_PumpEvents", &[], "void"),
    sym("SDL_PeepEvents", &["buffer", "i32", "i32", "u32", "u32"], "i32"),
    sym("SDL_PushEvent", &["buffer"], "i32"),
    sym("SDL_EventState", &["u32", "i32"], "u8"),
    sym("SDL_GL_SetAttribute", &["i32", "i32"], "i32"),
    sym("SDL_GL_LoadLibrary", &["ptr"], "i32"),
    sym("SDL_GL_UnloadLibrary", &[], "void"),
    sym("SDL_GL_GetAttribute", &["i32", "buffer"], "i32"),
    sym("SDL_GL_CreateContext", &["ptr"], "ptr"),
    sym("SDL_GL_DeleteContext", &["ptr"], "void"),
    sym("SDL_GL_MakeCurrent", &["ptr", "ptr"], "i32"),
    sym("SDL_GL_GetDrawableSize", &["ptr", "buffer", "buffer"], "void"),
    sym("SDL_GL_GetProcAddress", &["buffer"], "ptr"),
    sym("SDL_GL_SwapWindow", &["ptr"], "void"),
    sym("SDL_GL_SetSwapInterval", &["i32"], "i32"),
    sym("SDL_GL_GetSwapInterval", &[], "i32"),
];

/// Audio/Video subsystems (`audioSubsystem`/`videoSubsystem`).
pub const SDL_AUDIO_SUBSYSTEM: u32 = 0x10;
pub const SDL_VIDEO_SUBSYSTEM: u32 = 0x20;

/// Native signed-16 audio format (`signed16Native` in `audio.ts`).
pub fn signed16_native(little_endian: bool) -> u32 {
    if little_endian { 0x8010 } else { 0x9010 }
}

/// `visualAttempts` in `src/platform/sdl.ts`: GLW_SetMode's sixteen
/// visual attempts, including the depth/stencil fallthrough.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VisualAttempt {
    pub component: i64,
    pub depth: i64,
    pub stencil: i64,
}

fn reduce_bits(bits: i64) -> i64 {
    if bits == 24 {
        16
    } else if bits == 16 {
        8
    } else {
        bits
    }
}

/// Enumerate the sixteen GL visual attempts for the requested
/// color/depth/stencil precisions.
pub fn visual_attempts(requested_color: i64, requested_depth: i64, requested_stencil: i64) -> Vec<VisualAttempt> {
    let mut color = requested_color;
    let mut depth = requested_depth;
    let mut stencil = requested_stencil;
    let mut out = Vec::with_capacity(16);
    for index in 0..16 {
        if index == 4 {
            depth = reduce_bits(depth);
            stencil = reduce_bits(stencil);
        }
        if index == 8 && color == 24 {
            color = 16;
        }
        if index == 12 {
            stencil = reduce_bits(stencil);
        }
        let candidate_color = if index % 4 == 3 && color == 24 { 16 } else { color };
        out.push(VisualAttempt {
            component: if candidate_color == 24 { 8 } else { 4 },
            depth: if index % 4 == 2 { reduce_bits(depth) } else { depth },
            stencil: if index % 4 == 1 {
                if stencil == 24 {
                    16
                } else if stencil == 16 {
                    8
                } else {
                    0
                }
            } else {
                stencil
            },
        });
    }
    out
}

/// `sourceVisualPrecision` (`sdl.ts`): a zero cvar float selects 24;
/// otherwise truncate toward zero as a signed 32-bit integer.
pub fn source_visual_precision(value: f64) -> Result<i64, String> {
    let numeric = value as f32;
    if numeric == 0.0 {
        return Ok(24);
    }
    let integer = numeric.trunc() as i64;
    if !(-0x8000_0000..=0x7fff_ffff).contains(&integer) {
        return Err("Must be a signed 32-bit integer".to_string());
    }
    Ok(integer)
}

/// `validateRefreshLimits` (`sdl.ts`).
pub fn validate_refresh_limits(min: i64, max: i64) -> Result<(), String> {
    if !(-0x8000_0000..=0x7fff_ffff).contains(&min) || !(-0x8000_0000..=0x7fff_ffff).contains(&max) {
        return Err("Must be a signed 32-bit integer".to_string());
    }
    if min != 0 && max != 0 && min > max {
        return Err("r_minDisplayRefresh must be less than or equal to r_maxDisplayRefresh".to_string());
    }
    Ok(())
}

/// Backend selection (`audio()` in `audio.ts`): explicit SDL3
/// overrides are authoritative; otherwise SDL3 wins with an SDL2
/// fallback. Pure record; the `dlopen` is the remainder.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SdlAudioBackendKind {
    Sdl3,
    Sdl2,
}

pub fn prefer_audio_backend(has_sdl3_override: bool, sdl3_loadable: bool) -> SdlAudioBackendKind {
    if sdl3_loadable || has_sdl3_override {
        SdlAudioBackendKind::Sdl3
    } else {
        SdlAudioBackendKind::Sdl2
    }
}

#[cfg(test)]
mod sdl_loader_tests {
    use super::*;

    #[test]
    fn candidates_linux_override_and_order() {
        let mut options = NativeLibraryOptions::default();
        options.platform = Some("linux".to_string());
        options.exec_path = Some("/games/quake/quake-anthology".to_string());
        options.environment.insert("QUAKE_SDL3_LIBRARY".to_string(), "/opt/sdl3/lib.so".to_string());
        assert_eq!(
            native_library_candidates(NativeLibrary::Sdl3, &options).unwrap(),
            vec!["/opt/sdl3/lib.so".to_string()]
        );
        options.environment.clear();
        let candidates = native_library_candidates(NativeLibrary::Sdl2, &options).unwrap();
        assert_eq!(candidates[0], "/games/quake/libSDL2-2.0.so.0");
        assert_eq!(candidates[1], "/games/quake/libSDL2.so");
        assert_eq!(candidates[2], "libSDL2-2.0.so.0");
        assert_eq!(default_open_gl_driver("linux").unwrap(), "libGL.so.1");
        assert!(default_open_gl_driver("plan9").is_err());
        assert_eq!(NativeLibrary::Sdl3.env_var(), "QUAKE_SDL3_LIBRARY");
        assert_eq!(NativeLibrary::Gl.linux_names(), &["libGL.so.1", "libGL.so"]);
    }

    #[test]
    fn candidates_darwin_and_windows() {
        let mut options = NativeLibraryOptions::default();
        options.platform = Some("darwin".to_string());
        options.exec_path = Some("/app/quake".to_string());
        options.home_directory = Some("/home/u".to_string());
        let darwin = native_library_candidates(NativeLibrary::Sdl3, &options).unwrap();
        assert!(darwin.iter().any(|path| path == "/opt/homebrew/lib/libSDL3.0.dylib"));
        assert!(darwin.iter().any(|path| path.contains("SDL3.framework/SDL3")));
        options.platform = Some("win32".to_string());
        let windows = native_library_candidates(NativeLibrary::Sdl2, &options).unwrap();
        assert!(windows.iter().any(|path| path == "SDL2.dll"));
        options.platform = Some("freebsd".to_string());
        assert!(native_library_candidates(NativeLibrary::Sdl2, &options).is_err());
    }

    #[test]
    fn opener_aggregate() {
        let mut options = NativeLibraryOptions::default();
        options.platform = Some("linux".to_string());
        options.exec_path = Some("/x/y".to_string());
        let mut opener = |path: &str| -> Result<String, String> {
            if path.ends_with("libSDL2.so") {
                Ok(path.to_string())
            } else {
                Err("not found".to_string())
            }
        };
        assert_eq!(open_native_library(NativeLibrary::Sdl2, &options, &mut opener).unwrap(), "/x/libSDL2.so");
        let mut failing = |_: &str| -> Result<String, String> { Err("nope".to_string()) };
        let failures = open_native_library(NativeLibrary::Sdl2, &options, &mut failing).unwrap_err();
        assert!(!failures.is_empty());
        assert!(failures.iter().all(|failure| failure.message == "nope"));
    }

    #[test]
    fn symbol_tables_and_visuals() {
        assert_eq!(SDL2_AUDIO_SYMBOLS.len(), 16);
        assert_eq!(SDL3_AUDIO_SYMBOLS.len(), 21);
        assert_eq!(SDL2_VIDEO_SYMBOLS.len(), 82);
        assert_eq!(SDL_AUDIO_SUBSYSTEM, 0x10);
        assert_eq!(SDL_VIDEO_SUBSYSTEM, 0x20);
        assert_eq!(signed16_native(true), 0x8010);
        assert_eq!(signed16_native(false), 0x9010);
        let attempts = visual_attempts(24, 24, 24);
        assert_eq!(attempts.len(), 16);
        assert_eq!(attempts[0], VisualAttempt { component: 8, depth: 24, stencil: 24 });
        assert_eq!(attempts[1], VisualAttempt { component: 8, depth: 24, stencil: 16 });
        assert_eq!(source_visual_precision(0.0).unwrap(), 24);
        assert_eq!(source_visual_precision(24.9).unwrap(), 24);
        assert!(validate_refresh_limits(200, 100).is_err());
        assert!(validate_refresh_limits(0, 100).is_ok());
        assert_eq!(prefer_audio_backend(false, true), SdlAudioBackendKind::Sdl3);
        assert_eq!(prefer_audio_backend(false, false), SdlAudioBackendKind::Sdl2);
        assert_eq!(prefer_audio_backend(true, false), SdlAudioBackendKind::Sdl3);
    }
}
