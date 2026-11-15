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
