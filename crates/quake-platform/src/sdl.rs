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
    sdl_native_integer(requested, "SDL display index")?;
    if count <= 0 {
        return Err("SDL has no video displays".to_string());
    }
    Ok(if requested < 0 || requested >= count {
        0
    } else {
        requested
    })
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
    Quit {
        timestamp: u32,
    },
    Window {
        timestamp: u32,
        event: u8,
        data1: i32,
        data2: i32,
    },
    Key {
        timestamp: u32,
        down: bool,
        repeat: bool,
        scancode: i32,
        keycode: i32,
        modifiers: u16,
    },
    Text {
        timestamp: u32,
        text: String,
    },
    MouseMotion {
        timestamp: u32,
        buttons: u32,
        x: i32,
        y: i32,
        dx: i32,
        dy: i32,
    },
    MouseButton {
        timestamp: u32,
        down: bool,
        button: u8,
        clicks: u8,
        x: i32,
        y: i32,
    },
    MouseWheel {
        timestamp: u32,
        x: i32,
        y: i32,
        precise_x: f32,
        precise_y: f32,
        flipped: bool,
    },
    JoystickAxis {
        timestamp: u32,
        instance: i32,
        axis: u8,
        value: i16,
    },
    JoystickHat {
        timestamp: u32,
        instance: i32,
        hat: u8,
        value: u8,
    },
    JoystickButton {
        timestamp: u32,
        instance: i32,
        button: u8,
        down: bool,
    },
    JoystickRemoved {
        timestamp: u32,
        instance: i32,
    },
    Unsupported {
        timestamp: u32,
        event_type: u32,
    },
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
    if bytes.len() < 56 {
        return Err(format!(
            "Truncated SDL event buffer: expected 56 bytes, got {}",
            bytes.len()
        ));
    }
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
            let end = text_bytes
                .iter()
                .position(|byte| *byte == 0)
                .unwrap_or(text_bytes.len());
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
            return Err(SdlAudioError::invalid(
                "Audio channels must be mono or stereo",
            ));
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
        let bytes = self
            .device
            .as_ref()
            .map(|port| port.queued_bytes())
            .unwrap_or(0);
        let frame_bytes = self.frame_bytes();
        if frame_bytes == 0 || !bytes.is_multiple_of(frame_bytes) {
            return Err("SDL queued audio size is not frame aligned".to_string());
        }
        Ok((bytes / frame_bytes) as i64)
    }

    /// Logical playing time, including empty-queue silence; not a
    /// speaker-position measurement (`playbackFrames`).
    pub fn playback_frames(&self) -> Result<i64, String> {
        self.opened()?;
        let nanos = self.playing_duration().as_nanos();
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
        let samples = if format16 {
            bytes.len() / 2
        } else {
            bytes.len()
        };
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
        Ok(self
            .device
            .as_ref()
            .map(|port| port.queued_bytes())
            .unwrap_or(0))
    }
}

impl Drop for SdlAudioDevice {
    fn drop(&mut self) {
        let _ = self.close();
    }
}

// ---------------------------------------------------------------------------
// Dynamic loader records. Port of `src/platform/native-libraries.ts`
// (`NativeLibrary`, `nativeLibraryCandidates`, `openNativeLibrary`,
// `defaultOpenGlDriver`) plus the symbol tables of
// `src/platform/audio.ts` (SDL2/SDL3 audio) and `src/platform/sdl.ts`
// (SDL2 video). The records model the candidates and symbols; the
// real `dlopen` loader over those records is below
// ([`native_library_opener`], unix only).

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
        for name in [
            "QUAKE_SDL2_LIBRARY",
            "QUAKE_SDL3_LIBRARY",
            "QUAKE_GL_LIBRARY",
            "QUAKE_VORBISFILE_LIBRARY",
            "QUAKE_THEORA_LIBRARY",
            "QUAKE_FREETYPE_LIBRARY",
        ] {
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
pub fn native_library_candidates(
    kind: NativeLibrary,
    options: &NativeLibraryOptions,
) -> Result<Vec<String>, String> {
    let variable = kind.env_var();
    if let Some(override_value) = options.environment.get(variable) {
        if override_value.is_empty() || override_value.contains('\0') {
            return Err(format!("{variable} must be nonempty and contain no NUL"));
        }
        return Ok(vec![override_value.clone()]);
    }
    let platform = options.resolve_platform();
    let exec_path = options
        .exec_path
        .clone()
        .unwrap_or_else(|| "/quake-anthology".to_string());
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
                let framework = if kind == NativeLibrary::Sdl3 {
                    "SDL3.framework/SDL3"
                } else {
                    "SDL2.framework/SDL2"
                };
                let home = options
                    .home_directory
                    .clone()
                    .unwrap_or_else(|| "/home/user".to_string());
                for directory in [
                    executable_directory.clone(),
                    join_posix(&home, "Library/Frameworks"),
                    "/Library/Frameworks".to_string(),
                ] {
                    installed.push(join_posix(&directory, framework));
                }
            }
        }
        other => {
            return Err(format!(
                "Native {} libraries are unsupported on {other}",
                kind.name()
            ))
        }
    }
    let mut candidates: Vec<String> = names
        .iter()
        .map(|name| join_posix(&executable_directory, name))
        .collect();
    candidates.extend(installed);
    candidates.extend(names);
    Ok(candidates)
}

/// `defaultOpenGlDriver` (`native-libraries.ts`).
pub fn default_open_gl_driver(platform: &str) -> Result<String, String> {
    match platform {
        "linux" => Ok("libGL.so.1".to_string()),
        "darwin" => {
            Ok("/System/Library/Frameworks/OpenGL.framework/Libraries/libGL.dylib".to_string())
        }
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
/// through `opener` (the `dlopen` call site). [`native_library_opener`]
/// is the real `dlopen` opener over a symbol table; other builds
/// pass a closure that always fails and receive the full aggregate
/// error.
pub fn open_native_library<T>(
    kind: NativeLibrary,
    options: &NativeLibraryOptions,
    opener: &mut dyn FnMut(&str) -> Result<T, String>,
) -> Result<T, Vec<NativeLoadFailure>> {
    let candidates = native_library_candidates(kind, options).map_err(|message| {
        vec![NativeLoadFailure {
            candidate: String::new(),
            message,
        }]
    })?;
    let mut failures = Vec::new();
    for candidate in &candidates {
        match opener(candidate) {
            Ok(loaded) => return Ok(loaded),
            Err(message) => failures.push(NativeLoadFailure {
                candidate: candidate.clone(),
                message,
            }),
        }
    }
    Err(failures)
}

/// Unavailable-loader error: the non-unix stub (and any injected
/// opener that passes it) reports this; on unix [`native_library_opener`]
/// performs the real `dlopen` instead.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DlopenRemainder;

impl std::fmt::Display for DlopenRemainder {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "dlopen is unavailable in this build; pass a real loader opener to open_native_library"
        )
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

const fn sym(
    name: &'static str,
    args: &'static [&'static str],
    returns: &'static str,
) -> SdlSymbol {
    SdlSymbol {
        name,
        args,
        returns,
    }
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
    sym(
        "SDL_OpenAudioDevice",
        &["ptr", "i32", "buffer", "buffer", "i32"],
        "u32",
    ),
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
    sym(
        "SDL_GetAudioDeviceFormat",
        &["u32", "buffer", "buffer"],
        "bool",
    ),
    sym("SDL_GetAudioStreamDevice", &["ptr"], "u32"),
    sym(
        "SDL_GetAudioStreamFormat",
        &["ptr", "buffer", "ptr"],
        "bool",
    ),
    sym(
        "SDL_OpenAudioDeviceStream",
        &["u32", "buffer", "ptr", "ptr"],
        "ptr",
    ),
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
    sym(
        "SDL_GetWindowPosition",
        &["ptr", "buffer", "buffer"],
        "void",
    ),
    sym("SDL_SetWindowPosition", &["ptr", "i32", "i32"], "void"),
    sym("SDL_RaiseWindow", &["ptr"], "void"),
    sym("SDL_MaximizeWindow", &["ptr"], "void"),
    sym("SDL_MinimizeWindow", &["ptr"], "void"),
    sym("SDL_RestoreWindow", &["ptr"], "void"),
    sym("SDL_GetWindowDisplayMode", &["ptr", "buffer"], "i32"),
    sym("SDL_HideWindow", &["ptr"], "void"),
    sym(
        "SDL_CreateWindow",
        &["buffer", "i32", "i32", "i32", "i32", "u32"],
        "ptr",
    ),
    sym("SDL_DestroyWindow", &["ptr"], "void"),
    sym("SDL_SetWindowIcon", &["ptr", "ptr"], "void"),
    sym(
        "SDL_CreateRGBSurfaceFrom",
        &[
            "buffer", "i32", "i32", "i32", "i32", "u32", "u32", "u32", "u32",
        ],
        "ptr",
    ),
    sym("SDL_FreeSurface", &["ptr"], "void"),
    sym("SDL_GetWindowID", &["ptr"], "u32"),
    sym("SDL_GetWindowFlags", &["ptr"], "u32"),
    sym("SDL_SetWindowSize", &["ptr", "i32", "i32"], "void"),
    sym("SDL_GetWindowSize", &["ptr", "buffer", "buffer"], "void"),
    sym(
        "SDL_GetWindowSizeInPixels",
        &["ptr", "buffer", "buffer"],
        "void",
    ),
    sym("SDL_SetWindowFullscreen", &["ptr", "u32"], "i32"),
    sym("SDL_GetWindowDisplayIndex", &["ptr"], "i32"),
    sym("SDL_GetNumVideoDisplays", &[], "i32"),
    sym("SDL_GetDisplayBounds", &["i32", "buffer"], "i32"),
    sym("SDL_GetDisplayName", &["i32"], "cstring"),
    sym("SDL_GetNumDisplayModes", &["i32"], "i32"),
    sym("SDL_GetDisplayMode", &["i32", "i32", "buffer"], "i32"),
    sym("SDL_GetCurrentDisplayMode", &["i32", "buffer"], "i32"),
    sym(
        "SDL_GetClosestDisplayMode",
        &["i32", "buffer", "buffer"],
        "ptr",
    ),
    sym("SDL_SetWindowDisplayMode", &["ptr", "buffer"], "i32"),
    sym(
        "SDL_GetWindowGammaRamp",
        &["ptr", "buffer", "buffer", "buffer"],
        "i32",
    ),
    sym(
        "SDL_SetWindowGammaRamp",
        &["ptr", "buffer", "buffer", "buffer"],
        "i32",
    ),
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
    sym(
        "SDL_GetRendererOutputSize",
        &["ptr", "buffer", "buffer"],
        "i32",
    ),
    sym(
        "SDL_CreateTexture",
        &["ptr", "u32", "i32", "i32", "i32"],
        "ptr",
    ),
    sym("SDL_DestroyTexture", &["ptr"], "void"),
    sym("SDL_SetTextureBlendMode", &["ptr", "i32"], "i32"),
    sym("SDL_UpdateTexture", &["ptr", "ptr", "buffer", "i32"], "i32"),
    sym("SDL_RenderCopy", &["ptr", "ptr", "ptr", "ptr"], "i32"),
    sym("SDL_RenderPresent", &["ptr"], "void"),
    sym(
        "SDL_RenderReadPixels",
        &["ptr", "ptr", "u32", "buffer", "i32"],
        "i32",
    ),
    sym("SDL_PumpEvents", &[], "void"),
    sym(
        "SDL_PeepEvents",
        &["buffer", "i32", "i32", "u32", "u32"],
        "i32",
    ),
    sym("SDL_PushEvent", &["buffer"], "i32"),
    sym("SDL_EventState", &["u32", "i32"], "u8"),
    sym("SDL_GL_SetAttribute", &["i32", "i32"], "i32"),
    sym("SDL_GL_LoadLibrary", &["ptr"], "i32"),
    sym("SDL_GL_UnloadLibrary", &[], "void"),
    sym("SDL_GL_GetAttribute", &["i32", "buffer"], "i32"),
    sym("SDL_GL_CreateContext", &["ptr"], "ptr"),
    sym("SDL_GL_DeleteContext", &["ptr"], "void"),
    sym("SDL_GL_MakeCurrent", &["ptr", "ptr"], "i32"),
    sym(
        "SDL_GL_GetDrawableSize",
        &["ptr", "buffer", "buffer"],
        "void",
    ),
    sym("SDL_GL_GetProcAddress", &["buffer"], "ptr"),
    sym("SDL_GL_SwapWindow", &["ptr"], "void"),
    sym("SDL_GL_SetSwapInterval", &["i32"], "i32"),
    sym("SDL_GL_GetSwapInterval", &[], "i32"),
];

/// Audio/Video subsystems (`audioSubsystem`/`videoSubsystem`).
pub const SDL_AUDIO_SUBSYSTEM: u32 = 0x10;
pub const SDL_VIDEO_SUBSYSTEM: u32 = 0x20;

/// CPU texture format (`rgba32` in `src/platform/sdl.ts`).
pub const SDL_RGBA32: u32 = if cfg!(target_endian = "little") {
    0x16762004
} else {
    0x16462004
};

/// Native signed-16 audio format (`signed16Native` in `audio.ts`).
pub fn signed16_native(little_endian: bool) -> u32 {
    if little_endian {
        0x8010
    } else {
        0x9010
    }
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
pub fn visual_attempts(
    requested_color: i64,
    requested_depth: i64,
    requested_stencil: i64,
) -> Vec<VisualAttempt> {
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
        let candidate_color = if index % 4 == 3 && color == 24 {
            16
        } else {
            color
        };
        out.push(VisualAttempt {
            component: if candidate_color == 24 { 8 } else { 4 },
            depth: if index % 4 == 2 {
                reduce_bits(depth)
            } else {
                depth
            },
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
    if !(-0x8000_0000..=0x7fff_ffff).contains(&min) || !(-0x8000_0000..=0x7fff_ffff).contains(&max)
    {
        return Err("Must be a signed 32-bit integer".to_string());
    }
    if min != 0 && max != 0 && min > max {
        return Err(
            "r_minDisplayRefresh must be less than or equal to r_maxDisplayRefresh".to_string(),
        );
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

// ---------------------------------------------------------------------------
// Real dlopen loader over the symbol tables above (unix only). Mirrors the
// Bun `dlopen(path, table)` calls in `loadSdl` (`src/platform/sdl.ts`),
// `loadSdl2`/`loadSdl3` (`src/platform/audio.ts`): open with
// `RTLD_NOW | RTLD_LOCAL`, resolve every table record eagerly with
// `dlsym`, close with `dlclose` on failure. The returned
// [`NativeLibraryHandle`] owns the handle and the resolved addresses;
// callers transmute [`NativeLibraryHandle::address`] to the concrete
// `unsafe extern "C"` signature (`args`/`returns` in [`SdlSymbol`]).
// `dlsym` on some runtimes returns `NULL` for a genuinely null
// symbol, so a NULL lookup is always cleared and checked through
// `dlerror` before it counts as failure. The GL library has no static
// table in the TS sources either (entries come from
// `SDL_GL_GetProcAddress`), so `Gl`-kind opens pass an explicit table.
// On non-unix there is no `dlopen`; the opener returns
// [`DlopenRemainder`] and the handle never exists.

/// A loaded native library plus its resolved SDL symbol addresses.
/// The `dlclose` runs on drop; do not `dlclose`
/// [`NativeLibraryHandle::raw_handle`] yourself.
#[cfg(unix)]
pub struct NativeLibraryHandle {
    handle: *mut libc::c_void,
    table: &'static [SdlSymbol],
    symbols: Vec<*mut libc::c_void>,
}

/// A loaded native library plus its resolved SDL symbol addresses.
/// Non-unix build: no loader exists, so this is never constructed
/// (see [`DlopenRemainder`]).
#[cfg(not(unix))]
pub struct NativeLibraryHandle {
    table: &'static [SdlSymbol],
}

#[cfg(unix)]
unsafe impl Send for NativeLibraryHandle {}

#[cfg(unix)]
unsafe impl Sync for NativeLibraryHandle {}

impl NativeLibraryHandle {
    /// The symbol table this handle resolved, in TS `dlopen` order.
    pub fn table(&self) -> &'static [SdlSymbol] {
        self.table
    }

    /// Table index of `name`, or `None` when the table has no such record.
    pub fn symbol_index(&self, name: &str) -> Option<usize> {
        self.table.iter().position(|symbol| symbol.name == name)
    }

    /// Whether the table carries a record for `name`.
    pub fn contains(&self, name: &str) -> bool {
        self.symbol_index(name).is_some()
    }

    /// Calls the resolved `SDL_SetMainReady` (`loadSdl`/`loadSdl2`
    /// do this immediately after `dlopen`).
    #[cfg(unix)]
    pub fn call_set_main_ready(&self) {
        if let Some(address) = self.address("SDL_SetMainReady") {
            // `unsafe`: the address came from `dlsym` on an
            // `RTLD_NOW` open; calling convention is the C ABI.
            unsafe {
                let function: unsafe extern "C" fn() = std::mem::transmute(address);
                function();
            }
        }
    }

    /// Non-unix stub: no library was ever loaded.
    #[cfg(not(unix))]
    pub fn call_set_main_ready(&self) {}

    /// Resolved address as a raw pointer (unix). Transmute to the
    /// concrete `unsafe extern "C"` signature before calling.
    #[cfg(unix)]
    pub fn address(&self, name: &str) -> Option<*mut libc::c_void> {
        self.symbol_index(name).map(|index| self.symbols[index])
    }

    /// Resolved address as a raw pointer; always `None` on non-unix.
    #[cfg(not(unix))]
    pub fn address(&self, _name: &str) -> Option<*mut std::ffi::c_void> {
        None
    }

    /// Resolved address as an integer (for `SdlVideoHost`-style
    /// pointer plumbing, e.g. `SdlWindowDevice` handles).
    #[cfg(unix)]
    pub fn addr(&self, name: &str) -> Option<usize> {
        self.address(name).map(|pointer| pointer as usize)
    }

    /// Resolved address as an integer; always `None` on non-unix.
    #[cfg(not(unix))]
    pub fn addr(&self, name: &str) -> Option<usize> {
        let _ = name;
        None
    }

    /// The `dlopen` handle (unix). Do not `dlclose` it; drop does.
    #[cfg(unix)]
    pub fn raw_handle(&self) -> *mut libc::c_void {
        self.handle
    }
}

#[cfg(unix)]
impl Drop for NativeLibraryHandle {
    fn drop(&mut self) {
        // `unsafe`: `handle` came straight from `dlopen` in
        // `dlopen_symbols` and is only ever closed here.
        unsafe {
            if !self.handle.is_null() {
                let _ = libc::dlclose(self.handle);
                self.handle = std::ptr::null_mut();
            }
        }
    }
}

/// Text of the last `dlerror` (unix helper).
#[cfg(unix)]
fn dlerror_text() -> String {
    // `unsafe`: `dlerror` returns a caller-owned `char*` (or NULL).
    unsafe {
        let pointer = libc::dlerror();
        if pointer.is_null() {
            "unknown dlopen error".to_string()
        } else {
            std::ffi::CStr::from_ptr(pointer)
                .to_string_lossy()
                .into_owned()
        }
    }
}

/// `dlopen(path, table)` (unix): open `path` and resolve every
/// record of `table` eagerly, like the TS `dlopen` calls. Any
/// failure closes the handle and returns the `dlerror` text.
#[cfg(unix)]
fn dlopen_symbols(path: &str, table: &'static [SdlSymbol]) -> Result<NativeLibraryHandle, String> {
    if path.contains('\0') {
        return Err("invalid library path".to_string());
    }
    let c_path = std::ffi::CString::new(path).map_err(|_| "invalid library path".to_string())?;
    let flags = libc::RTLD_NOW | libc::RTLD_LOCAL;
    // `unsafe`: raw `dlopen` FFI; `c_path` outlives the call.
    let handle = unsafe { libc::dlopen(c_path.as_ptr(), flags) };
    if handle.is_null() {
        return Err(dlerror_text());
    }
    let mut symbols = Vec::with_capacity(table.len());
    for symbol in table {
        // `unsafe`: raw `dlsym` FFI; `handle` is live for this call.
        let pointer = unsafe {
            let _ = libc::dlerror();
            let c_name =
                std::ffi::CString::new(symbol.name).expect("symbol table names contain no NUL");
            libc::dlsym(handle, c_name.as_ptr())
        };
        if pointer.is_null() {
            let message = dlerror_text();
            // `unsafe`: closing the just-opened handle on failure.
            unsafe {
                let _ = libc::dlclose(handle);
            }
            if message == "unknown dlopen error" {
                return Err(format!("undefined symbol: {}", symbol.name));
            }
            return Err(format!("undefined symbol: {}: {}", symbol.name, message));
        }
        symbols.push(pointer);
    }
    Ok(NativeLibraryHandle {
        handle,
        table,
        symbols,
    })
}

/// Returns an `open_native_library` opener over `table` (unix: the
/// real `dlopen`; non-unix: always [`DlopenRemainder`]).
#[cfg(unix)]
pub fn native_library_opener(
    table: &'static [SdlSymbol],
) -> impl FnMut(&str) -> Result<NativeLibraryHandle, String> {
    move |path: &str| dlopen_symbols(path, table)
}

/// Non-unix stub of [`native_library_opener`]: no `dlopen` exists,
/// so every candidate fails with the existing unavailable error.
#[cfg(not(unix))]
pub fn native_library_opener(
    table: &'static [SdlSymbol],
) -> impl FnMut(&str) -> Result<NativeLibraryHandle, String> {
    let _ = table;
    |_: &str| Err(DlopenRemainder.to_string())
}

/// Opens `kind` with the real (unix) or stub (non-unix) loader
/// over `table`, aggregating one [`NativeLoadFailure`] per failed
/// candidate exactly like `open_native_library`.
pub fn open_native_library_with_loader(
    kind: NativeLibrary,
    options: &NativeLibraryOptions,
    table: &'static [SdlSymbol],
) -> Result<NativeLibraryHandle, Vec<NativeLoadFailure>> {
    let mut opener = native_library_opener(table);
    open_native_library(kind, options, &mut opener)
}

/// `loadSdl` in `src/platform/sdl.ts`: the SDL2 video library,
/// SDL2 video table, then `SDL_SetMainReady`.
pub fn open_sdl2_video_library(
    options: &NativeLibraryOptions,
) -> Result<NativeLibraryHandle, Vec<NativeLoadFailure>> {
    let handle = open_native_library_with_loader(NativeLibrary::Sdl2, options, SDL2_VIDEO_SYMBOLS)?;
    handle.call_set_main_ready();
    Ok(handle)
}

/// `loadSdl2` in `src/platform/audio.ts`: the SDL2 audio library,
/// SDL2 audio table, then `SDL_SetMainReady`.
pub fn open_sdl2_audio_library(
    options: &NativeLibraryOptions,
) -> Result<NativeLibraryHandle, Vec<NativeLoadFailure>> {
    let handle = open_native_library_with_loader(NativeLibrary::Sdl2, options, SDL2_AUDIO_SYMBOLS)?;
    handle.call_set_main_ready();
    Ok(handle)
}

/// `loadSdl3` in `src/platform/audio.ts`: the SDL3 audio library
/// and SDL3 audio table (no `SetMainReady` call there).
pub fn open_sdl3_audio_library(
    options: &NativeLibraryOptions,
) -> Result<NativeLibraryHandle, Vec<NativeLoadFailure>> {
    open_native_library_with_loader(NativeLibrary::Sdl3, options, SDL3_AUDIO_SYMBOLS)
}

// ---------------------------------------------------------------------------
// SDL window and joystick devices. Port of the `SdlWindow`/`SdlJoystick`
// classes in `src/platform/sdl.ts` over the SDL2 video symbol table
// above. `std` has no SDL FFI, so the SDL calls are the named remainder
// behind [`SdlVideoHost`]: a real SDL loader implements the trait; the
// kernel here owns everything *around* the calls — option validation,
// the GL visual-attempt loop, fullscreen fallback, event routing,
// CPU presentation framing, the gamma/input leases, and the open/close
// error discipline. No canned success: every check the TS class makes
// is enforced here before the host is asked to act.

/// `cString` in `src/platform/sdl.ts`: the NUL-terminated SDL string.
pub fn sdl_cstring(value: &str) -> Result<Vec<u8>, String> {
    if value.contains('\0') {
        return Err("SDL string contains NUL".to_string());
    }
    let mut bytes = value.as_bytes().to_vec();
    bytes.push(0);
    Ok(bytes)
}

/// `nativeInteger` in `src/platform/sdl.ts`.
pub fn sdl_native_integer(value: i64, name: &str) -> Result<(), String> {
    if !(-0x8000_0000..=0x7fff_ffff).contains(&value) {
        return Err(format!("{name} must be a signed 32-bit integer"));
    }
    Ok(())
}

/// The system OpenGL driver (`defaultOpenGlDriver` on this host).
pub fn system_open_gl_driver() -> Result<String, String> {
    if cfg!(target_os = "windows") {
        default_open_gl_driver("win32")
    } else if cfg!(target_os = "macos") {
        default_open_gl_driver("darwin")
    } else if cfg!(target_os = "linux") {
        default_open_gl_driver("linux")
    } else {
        default_open_gl_driver(std::env::consts::OS)
    }
}

/// Window backend (`SdlWindowOptions.backend`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SdlWindowBackend {
    Cpu,
    Gl,
}

/// SDL2 GL attribute for multisample buffer count (`SDL_GL_MULTISAMPLEBUFFERS`).
pub const SDL_GL_MULTISAMPLEBUFFERS: i64 = 13;
/// SDL2 GL attribute for multisample sample count (`SDL_GL_MULTISAMPLESAMPLES`).
pub const SDL_GL_MULTISAMPLESAMPLES: i64 = 14;
/// SDL2 hint disabling warp emulation in relative mouse mode (`SDL_HINT_MOUSE_RELATIVE_MODE_WARP`).
pub const SDL_HINT_MOUSE_RELATIVE_MODE_WARP: &str = "SDL_MOUSE_RELATIVE_MODE_WARP";
/// SDL2 hint disabling OS pointer scaling in relative mouse mode (`SDL_HINT_MOUSE_RELATIVE_SYSTEM_SCALE`).
pub const SDL_HINT_MOUSE_RELATIVE_SYSTEM_SCALE: &str = "SDL_MOUSE_RELATIVE_SYSTEM_SCALE";

/// `SdlWindowOptions` in `src/platform/sdl.ts`.
#[derive(Clone, Debug)]
pub struct SdlWindowOptions {
    pub title: String,
    pub width: i64,
    pub height: i64,
    pub hidden: bool,
    pub resizable: bool,
    pub fullscreen: bool,
    pub display_refresh: i64,
    pub display_index: i64,
    pub min_display_refresh: i64,
    pub max_display_refresh: i64,
    pub position: Option<(i64, i64)>,
    pub backend: SdlWindowBackend,
    pub stereo: bool,
    pub stencil_bits: i64,
    pub color_bits: i64,
    pub depth_bits: i64,
    pub multisample_buffers: i64,
    pub multisample_samples: i64,
    pub driver: Option<String>,
    pub allow_software_gl: bool,
}

impl SdlWindowOptions {
    /// Minimal CPU window options.
    pub fn cpu(title: &str, width: i64, height: i64) -> Self {
        Self {
            title: title.to_string(),
            width,
            height,
            hidden: false,
            resizable: false,
            fullscreen: false,
            display_refresh: 0,
            display_index: -1,
            min_display_refresh: 0,
            max_display_refresh: 0,
            position: None,
            backend: SdlWindowBackend::Cpu,
            stereo: false,
            stencil_bits: 0,
            color_bits: 0,
            depth_bits: 0,
            multisample_buffers: 0,
            multisample_samples: 0,
            driver: None,
            allow_software_gl: true,
        }
    }
}

/// Validates `SdlWindowOptions` exactly as `SdlWindow.open` does before
/// any SDL call (error messages match the source).
pub fn validate_window_options(options: &SdlWindowOptions) -> Result<(), String> {
    for dimension in [options.width, options.height] {
        if !(1..=16384).contains(&dimension) {
            return Err("SDL window dimensions must be integers in 1..16384".to_string());
        }
    }
    sdl_native_integer(options.display_refresh, "SDL display refresh")?;
    sdl_native_integer(options.display_index, "SDL display index")?;
    validate_refresh_limits(options.min_display_refresh, options.max_display_refresh)?;
    if let Some((x, y)) = options.position {
        sdl_native_integer(x, "SDL window x")?;
        sdl_native_integer(y, "SDL window y")?;
    }
    if options.backend == SdlWindowBackend::Gl && !(0..=32).contains(&options.stencil_bits) {
        return Err("SDL stencil precision must be an integer in 0..32".to_string());
    }
    if options.multisample_buffers < 0 || options.multisample_samples < 0 {
        return Err("SDL multisample attributes must be non-negative".to_string());
    }
    sdl_cstring(&options.title)?;
    if let Some(driver) = &options.driver {
        sdl_cstring(driver)?;
        if driver.is_empty() {
            return Err("SDL GL driver name is empty".to_string());
        }
        let system = system_open_gl_driver()?;
        if driver.to_lowercase() != system.to_lowercase() {
            return Err(format!("Unsupported SDL system OpenGL driver: {}", driver));
        }
    }
    Ok(())
}

/// Window creation flags (`SDL_CreateWindow` flags in `SdlWindow.open`).
pub fn window_create_flags(hidden: bool, gl: bool, resizable: bool) -> u32 {
    (if hidden { 0x8 } else { 0x4 })
        | (if gl { 0x2 } else { 0 })
        | (if resizable { 0x20 } else { 0 })
}

/// Fullscreen mode decoded from window flags (`capturePresentation`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SdlFullscreenMode {
    Windowed,
    Desktop,
    Exclusive,
}

/// Decodes the `flags` getter bits into presentation state.
pub fn presentation_from_flags(flags: u32) -> (SdlFullscreenMode, bool, bool, bool, bool) {
    let mode = if (flags & 0x1001) == 0x1001 {
        SdlFullscreenMode::Desktop
    } else if (flags & 1) != 0 {
        SdlFullscreenMode::Exclusive
    } else {
        SdlFullscreenMode::Windowed
    };
    let visible = (flags & 4) != 0 && (flags & 8) == 0;
    let maximized = (flags & 0x80) != 0;
    let minimized = (flags & 0x40) != 0;
    let focused = (flags & 0x200) != 0;
    (mode, visible, maximized, minimized, focused)
}

/// `SDL_DisplayMode` bytes (four 32-bit fields): color bits, width,
/// height, refresh rate (`displayMode` in `src/platform/sdl.ts`).
pub fn decode_sdl_display_mode(bytes: &[u8]) -> Result<SdlDisplayMode, String> {
    if bytes.len() < 16 {
        return Err("SDL display mode is truncated".to_string());
    }
    let format = u32::from_le_bytes(bytes[0..4].try_into().unwrap());
    Ok(SdlDisplayMode {
        width: i32::from_le_bytes(bytes[4..8].try_into().unwrap()) as i64,
        height: i32::from_le_bytes(bytes[8..12].try_into().unwrap()) as i64,
        color_bits: ((format >> 8) & 255) as i64,
        refresh_rate: i32::from_le_bytes(bytes[12..16].try_into().unwrap()) as i64,
    })
}

/// One `SDL_GL_GetAttribute` check in the visual loop: the attribute
/// must read back at least `minimum` bits.
pub fn visual_attribute_ok(actual: Option<i64>, minimum: i64) -> bool {
    matches!(actual, Some(bits) if bits >= 0 && bits >= minimum)
}

/// `present`/`readPixels` frame size check.
pub fn validate_cpu_frame(rgba_len: usize, width: i64, height: i64) -> Result<(), String> {
    if width <= 0 || height <= 0 {
        return Err("SDL returned invalid drawable dimensions".to_string());
    }
    if rgba_len != (width * height * 4) as usize {
        return Err("RGBA framebuffer size does not match the window".to_string());
    }
    Ok(())
}

/// Swap-interval gate (`setSwapInterval`): only -1, 0, or 1.
pub fn validate_swap_interval(interval: i64) -> Result<(), String> {
    if !matches!(interval, -1..=1) {
        return Err("SDL swap interval must be -1, 0, or 1".to_string());
    }
    Ok(())
}

/// Swap-interval readback gate (`get swapInterval`).
pub fn check_swap_interval_readback(value: i64) -> Result<i64, String> {
    if !matches!(value, -1..=1) {
        return Err(format!("Unsupported SDL swap interval: {}", value));
    }
    Ok(value)
}

/// Gamma capability decision (`beginGamma`).
#[derive(Clone, Debug, PartialEq)]
pub enum SdlGammaCapability {
    ApiAccepted {
        display_index: i64,
        display_name: String,
    },
    Unsupported {
        reason: String,
    },
    Unavailable {
        reason: String,
    },
    Retired {
        reason: String,
    },
}

impl SdlGammaCapability {
    /// Human-readable kind (for the `SDL gamma is <kind>` error).
    pub fn kind(&self) -> &'static str {
        match self {
            SdlGammaCapability::ApiAccepted { .. } => "api-accepted",
            SdlGammaCapability::Unsupported { .. } => "unsupported",
            SdlGammaCapability::Unavailable { .. } => "unavailable",
            SdlGammaCapability::Retired { .. } => "retired",
        }
    }

    pub fn reason(&self) -> &str {
        match self {
            SdlGammaCapability::ApiAccepted { .. } => "",
            SdlGammaCapability::Unsupported { reason }
            | SdlGammaCapability::Unavailable { reason }
            | SdlGammaCapability::Retired { reason } => reason,
        }
    }
}

/// Gamma value gate (`SdlGammaLease.apply`).
pub fn validate_gamma(gamma: f64) -> Result<(), String> {
    if !gamma.is_finite() || gamma < 0.5 || gamma > 3.0 {
        return Err("Gamma requires a finite value in 0.5..3".to_string());
    }
    Ok(())
}

/// Host seam for the SDL video calls (`SdlWindow`/`SdlJoystick`
/// branches that touch FFI). The real SDL2 loader implements this
/// trait; the device below owns the window state, validation, and
/// error discipline around each call.
pub trait SdlVideoHost {
    /// `SDL_InitSubSystem` (video or joystick subsystem).
    fn init_subsystem(&mut self, subsystem: u32) -> Result<(), String>;
    /// `SDL_QuitSubSystem`.
    fn quit_subsystem(&mut self, subsystem: u32);
    /// `SDL_GetNumVideoDisplays`.
    fn num_video_displays(&mut self) -> Result<i64, String>;
    /// `SDL_GetDisplayBounds`: (x, y, width, height).
    fn display_bounds(&mut self, index: i64) -> Result<(i64, i64, i64, i64), String>;
    /// `SDL_EventState`.
    fn event_state(&mut self, event_type: u32, state: i32);
    /// `SDL_CreateWindow`.
    fn create_window(
        &mut self,
        title: &str,
        x: i64,
        y: i64,
        w: i64,
        h: i64,
        flags: u32,
    ) -> Result<usize, String>;
    /// `SDL_DestroyWindow`.
    fn destroy_window(&mut self, window: usize);
    /// `SDL_GetWindowID`.
    fn window_id(&mut self, window: usize) -> Result<u32, String>;
    /// `SDL_GetWindowFlags`.
    fn window_flags(&mut self, window: usize) -> Result<u32, String>;
    /// `SDL_GL_LoadLibrary`.
    fn gl_load_library(&mut self, driver: Option<&str>) -> Result<(), String>;
    /// `SDL_GL_UnloadLibrary`.
    fn gl_unload_library(&mut self);
    /// `SDL_GL_SetAttribute`.
    fn gl_set_attribute(&mut self, attribute: i64, value: i64) -> Result<(), String>;
    /// `SDL_GL_CreateContext`.
    fn gl_create_context(&mut self, window: usize) -> Result<usize, String>;
    /// `SDL_GL_DeleteContext`.
    fn gl_delete_context(&mut self, context: usize);
    /// `SDL_GL_MakeCurrent`.
    fn gl_make_current(&mut self, window: usize, context: Option<usize>) -> Result<(), String>;
    /// `SDL_GL_GetAttribute`: one attribute readback (None when SDL
    /// reports the slot as missing).
    fn gl_get_attribute(&mut self, attribute: i64) -> Result<Option<i64>, String>;
    /// `SDL_GL_GetProcAddress` for one name (`getGlProcAddress`).
    fn gl_get_proc_address(&mut self, _name: &str) -> Result<usize, String> {
        Err("SDL_GL_GetProcAddress is not implemented".to_string())
    }
    /// `SDL_GL_GetProcAddress("glGetString")`, invoked once to read the
    /// renderer name for the software-Mesa gate.
    fn gl_get_renderer_name(&mut self) -> Result<String, String>;
    /// `SDL_CreateRenderer` (software).
    fn create_renderer(&mut self, window: usize) -> Result<usize, String>;
    /// `SDL_DestroyRenderer`.
    fn destroy_renderer(&mut self, renderer: usize);
    /// `SDL_GetRendererOutputSize`.
    fn renderer_output_size(&mut self, renderer: usize) -> Result<(i64, i64), String>;
    /// `SDL_CreateTexture`.
    fn create_texture(&mut self, renderer: usize, width: i64, height: i64)
        -> Result<usize, String>;
    /// `SDL_DestroyTexture`.
    fn destroy_texture(&mut self, texture: usize);
    /// `SDL_SetTextureBlendMode`.
    fn set_texture_blend_mode(&mut self, texture: usize, mode: i64) -> Result<(), String>;
    /// `SDL_UpdateTexture`.
    fn update_texture(&mut self, texture: usize, width: i64, rgba: &[u8]) -> Result<(), String>;
    /// `SDL_RenderCopy`.
    fn render_copy(&mut self, renderer: usize, texture: usize) -> Result<(), String>;
    /// `SDL_RenderPresent`.
    fn render_present(&mut self, renderer: usize);
    /// `SDL_RenderReadPixels`.
    fn render_read_pixels(
        &mut self,
        renderer: usize,
        width: i64,
        height: i64,
    ) -> Result<Vec<u8>, String>;
    /// `SDL_GetWindowSizeInPixels` / `SDL_GL_GetDrawableSize`.
    fn drawable_size(
        &mut self,
        window: usize,
        backend: SdlWindowBackend,
    ) -> Result<(i64, i64), String>;
    /// `SDL_GetWindowSize` (logical size).
    fn logical_size(&mut self, window: usize) -> Result<(i64, i64), String>;
    /// `SDL_SetWindowSize`.
    fn set_window_size(&mut self, window: usize, width: i64, height: i64);
    /// `SDL_SetWindowFullscreen`.
    fn set_window_fullscreen(&mut self, window: usize, flags: u32) -> Result<(), String>;
    /// `SDL_ShowWindow` / `SDL_HideWindow`.
    fn show_window(&mut self, window: usize);
    /// `SDL_HideWindow`.
    fn hide_window(&mut self, window: usize);
    /// `SDL_GetWindowPosition`.
    fn window_position(&mut self, window: usize) -> Result<(i64, i64), String>;
    /// `SDL_SetWindowPosition` (`restorePresentation`).
    fn set_window_position(&mut self, _window: usize, _x: i64, _y: i64) -> Result<(), String> {
        Err("SDL_SetWindowPosition is not implemented".to_string())
    }
    /// `SDL_GetWindowDisplayIndex`.
    fn window_display_index(&mut self, window: usize) -> Result<i64, String>;
    /// `SDL_GetWindowDisplayMode` raw 24-byte record.
    fn window_display_mode(&mut self, window: usize) -> Result<Vec<u8>, String>;
    /// `SDL_GetCurrentDisplayMode` raw 24-byte record.
    fn current_display_mode(&mut self, display: i64) -> Result<Vec<u8>, String>;
    /// `SDL_GetNumDisplayModes`.
    fn num_display_modes(&mut self, display: i64) -> Result<i64, String>;
    /// `SDL_GetDisplayMode` raw 24-byte record.
    fn display_mode(&mut self, display: i64, ordinal: i64) -> Result<Vec<u8>, String>;
    /// `SDL_GetClosestDisplayMode`.
    fn closest_display_mode(
        &mut self,
        display: i64,
        requested: &[u8],
    ) -> Result<Option<Vec<u8>>, String>;
    /// `SDL_SetWindowDisplayMode`.
    fn set_window_display_mode(&mut self, window: usize, mode: &[u8]) -> Result<(), String>;
    /// `SDL_GetDisplayName`.
    fn display_name(&mut self, display: i64) -> Result<String, String>;
    /// `SDL_MaximizeWindow` / `SDL_MinimizeWindow` /
    /// `SDL_RestoreWindow` / `SDL_RaiseWindow`.
    fn window_op(&mut self, window: usize, op: &str);
    /// `SDL_GL_SwapWindow`.
    fn gl_swap_window(&mut self, window: usize);
    /// `SDL_GL_SetSwapInterval` / `SDL_GL_GetSwapInterval`.
    fn gl_set_swap_interval(&mut self, interval: i64) -> Result<(), String>;
    /// `SDL_GL_GetSwapInterval`.
    fn gl_get_swap_interval(&mut self) -> Result<i64, String>;
    /// `SDL_GetTicks`.
    fn ticks(&mut self) -> u32;
    /// `SDL_PumpEvents`.
    fn pump_events(&mut self);
    /// `SDL_PeepEvents` over `[minimum, maximum]`: drains at most
    /// `count` 56-byte events per call.
    fn peep_events(&mut self, minimum: u32, maximum: u32) -> Result<Vec<[u8; 56]>, String>;
    /// `SDL_PushEvent` for one 56-byte event.
    fn push_event(&mut self, bytes: &[u8; 56]) -> Result<(), String>;
    /// `SDL_SetRelativeMouseMode` / `SDL_GetRelativeMouseMode`.
    fn set_relative_mouse_mode(&mut self, enabled: bool) -> Result<(), String>;
    /// `SDL_GetRelativeMouseMode`.
    fn relative_mouse_mode(&mut self) -> i32;
    /// `SDL_StartTextInput` / `SDL_StopTextInput`.
    fn start_text_input(&mut self);
    /// `SDL_StopTextInput`.
    fn stop_text_input(&mut self);
    /// `SDL_GetWindowGammaRamp` / `SDL_SetWindowGammaRamp`.
    fn window_gamma_ramp(&mut self, window: usize, write: &[u16; 256]) -> Result<(), String>;
    /// `SDL_CalculateGammaRamp`.
    fn calculate_gamma_ramp(&mut self, gamma: f32, ramp: &mut [u16; 256]);
    /// Gamma readback for `beginGamma` (None on SDL failure).
    fn read_window_gamma_ramp(&mut self, window: usize) -> Option<[u16; 256]>;
    /// `SDL_NumJoysticks`.
    fn num_joysticks(&mut self) -> Result<i64, String>;
    /// `SDL_JoystickOpen`.
    fn joystick_open(&mut self, index: i64) -> Result<Option<usize>, String>;
    /// `SDL_JoystickClose`.
    fn joystick_close(&mut self, joystick: usize);
    /// `SDL_JoystickInstanceID` / counts / name.
    fn joystick_description(
        &mut self,
        joystick: usize,
    ) -> Result<(i32, i64, i64, i64, i64, String), String>;
    /// `SDL_JoystickUpdate`.
    fn joystick_update(&mut self);
    /// `SDL_JoystickGetButton` / `SDL_JoystickGetAxis` /
    /// `SDL_JoystickGetHat`.
    fn joystick_button(&mut self, joystick: usize, button: i64) -> Result<i64, String>;
    /// `SDL_JoystickGetAxis`.
    fn joystick_axis(&mut self, joystick: usize, axis: i64) -> Result<i64, String>;
    /// `SDL_JoystickGetHat`.
    fn joystick_hat(&mut self, joystick: usize, hat: i64) -> Result<i64, String>;
    /// `SDL_OpenURL` (`Ok` means a zero return).
    fn open_url(&mut self, _url: &str) -> Result<(), String> {
        Err("SDL_OpenURL is not implemented".to_string())
    }
    /// `SDL_SetWindowIcon` from packed RGBA8888 pixels (`width * height * 4` bytes).
    fn set_window_icon_rgba(
        &mut self,
        _window: usize,
        _width: i32,
        _height: i32,
        _rgba: &[u8],
    ) -> Result<(), String> {
        Ok(())
    }
    /// `SDL_SetClipboardText`.
    fn set_clipboard_text(&mut self, _text: &str) -> Result<(), String> {
        Err("SDL_SetClipboardText is not implemented".to_string())
    }
    /// `SDL_GetClipboardText` with `SDL_free` copy semantics: the host
    /// copies the SDL-owned NUL-terminated allocation before freeing it
    /// and returns the owned bytes (`None` when SDL returns `NULL`).
    fn get_clipboard_text(&mut self) -> Option<Vec<u8>> {
        None
    }
}

/// SDL subsystems (`audioSubsystem`/`videoSubsystem` in `sdl.ts`).
pub const SDL_JOYSTICK_SUBSYSTEM: u32 = 0x200;

/// Fullscreen request outcome: the failure keeps the window windowed.
#[derive(Clone, Debug, PartialEq)]
pub enum SdlFullscreenOutcome {
    /// Entered.
    Ok,
    /// Continued windowed with this failure message.
    Failure(String),
}

/// Resolves the fullscreen request (`fullscreen` in `sdl.ts`). When the
/// refresh limits are set, the mode is selected with
/// `sdl_matching_display_mode` over the enumerated modes; otherwise
/// `SDL_GetClosestDisplayMode` decides.
pub fn resolve_fullscreen(
    host: &mut impl SdlVideoHost,
    window: usize,
    options: &SdlWindowOptions,
) -> Result<SdlFullscreenOutcome, String> {
    if !options.fullscreen {
        return Ok(SdlFullscreenOutcome::Ok);
    }
    let display = host.window_display_index(window)?;
    if display < 0 {
        return Err("SDL_GetWindowDisplayIndex failed".to_string());
    }
    let (min, max) = (options.min_display_refresh, options.max_display_refresh);
    let closest: Option<Vec<u8>>;
    let failure: String;
    if min != 0 || max != 0 {
        let count = host.num_display_modes(display)?;
        if count < 0 {
            return Err("SDL_GetNumDisplayModes failed".to_string());
        }
        let desktop = host.current_display_mode(display)?;
        let requested_color = if options.backend == SdlWindowBackend::Gl {
            options.color_bits
        } else {
            0
        };
        let color_bits = if requested_color < 16 {
            decode_sdl_display_mode(&desktop)?.color_bits
        } else {
            requested_color
        };
        let mut native_modes = Vec::new();
        let mut modes = Vec::new();
        for ordinal in 0..count {
            let bytes = host.display_mode(display, ordinal)?;
            modes.push(decode_sdl_display_mode(&bytes)?);
            native_modes.push(bytes);
        }
        let request = SdlDisplayModeRequest {
            width: options.width,
            height: options.height,
            color_bits,
            min_refresh: min,
            max_refresh: max,
        };
        match sdl_matching_display_mode(&modes, &request) {
            Some(index) => closest = native_modes.get(index).cloned(),
            None => closest = None,
        }
        failure = "No suitable display mode available within the refresh limits.".to_string();
    } else {
        let mut requested = vec![0u8; 24];
        requested[4..8].copy_from_slice(&(options.width as i32).to_le_bytes());
        requested[8..12].copy_from_slice(&(options.height as i32).to_le_bytes());
        requested[12..16].copy_from_slice(&(options.display_refresh as i32).to_le_bytes());
        closest = host.closest_display_mode(display, &requested)?;
        failure = "SDL_GetClosestDisplayMode failed".to_string();
    }
    let Some(closest_bytes) = closest else {
        if (host.window_flags(window)? & 1) != 0 {
            return Err(format!(
                "{}; SDL's newly created window is unexpectedly fullscreen",
                failure
            ));
        }
        return Ok(SdlFullscreenOutcome::Failure(failure));
    };
    let failure = if host
        .set_window_display_mode(window, &closest_bytes)
        .is_err()
    {
        "SDL_SetWindowDisplayMode failed".to_string()
    } else if host.set_window_fullscreen(window, 1).is_err() {
        "SDL_SetWindowFullscreen failed".to_string()
    } else if (host.window_flags(window)? & 1) != 0 {
        return Ok(SdlFullscreenOutcome::Ok);
    } else {
        "SDL did not enter the requested fullscreen mode".to_string()
    };
    host.set_window_fullscreen(window, 0)?;
    if (host.window_flags(window)? & 1) != 0 {
        return Err(format!("{}; SDL did not restore windowed mode", failure));
    }
    Ok(SdlFullscreenOutcome::Failure(failure))
}

/// Injected events (`SdlInjectedEvent` in `sdl.ts`): native text and
/// wheel input is never synthetically injected, so only these kinds
/// can be encoded.
#[derive(Clone, Debug, PartialEq)]
pub enum SdlInjectedEvent {
    Quit {
        timestamp: u32,
    },
    Window {
        timestamp: u32,
        event: u8,
        data1: i32,
        data2: i32,
    },
    Key {
        timestamp: u32,
        down: bool,
        repeat: bool,
        scancode: i32,
        keycode: i32,
        modifiers: u16,
    },
    MouseMotion {
        timestamp: u32,
        buttons: u32,
        x: i32,
        y: i32,
        dx: i32,
        dy: i32,
    },
    MouseButton {
        timestamp: u32,
        down: bool,
        button: u8,
        clicks: u8,
        x: i32,
        y: i32,
    },
}

fn put_u32(bytes: &mut [u8; 56], offset: usize, value: u32) {
    bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
}

fn put_i32(bytes: &mut [u8; 56], offset: usize, value: i32) {
    bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
}

fn put_u8(bytes: &mut [u8; 56], offset: usize, value: u8) {
    bytes[offset] = value;
}

/// Encodes one injected event into its 56-byte `SDL_Event`
/// (`pushEvent` in `sdl.ts`), with the TS range checks.
pub fn encode_injected_event(event: &SdlInjectedEvent, window_id: u32) -> Result<[u8; 56], String> {
    let mut bytes = [0u8; 56];
    match event {
        SdlInjectedEvent::Quit { timestamp } => {
            put_u32(&mut bytes, 0, 0x100);
            put_u32(&mut bytes, 4, *timestamp);
        }
        SdlInjectedEvent::Window {
            timestamp,
            event,
            data1,
            data2,
        } => {
            put_u32(&mut bytes, 0, 0x200);
            put_u32(&mut bytes, 4, *timestamp);
            put_u8(&mut bytes, 12, *event);
            put_i32(&mut bytes, 16, *data1);
            put_i32(&mut bytes, 20, *data2);
        }
        SdlInjectedEvent::Key {
            timestamp,
            down,
            repeat,
            scancode,
            keycode,
            modifiers,
        } => {
            put_u32(&mut bytes, 0, if *down { 0x300 } else { 0x301 });
            put_u32(&mut bytes, 4, *timestamp);
            put_u8(&mut bytes, 12, if *down { 1 } else { 0 });
            put_u8(&mut bytes, 13, if *repeat { 1 } else { 0 });
            put_i32(&mut bytes, 16, *scancode);
            put_i32(&mut bytes, 20, *keycode);
            bytes[24..26].copy_from_slice(&modifiers.to_le_bytes());
        }
        SdlInjectedEvent::MouseMotion {
            timestamp,
            buttons,
            x,
            y,
            dx,
            dy,
        } => {
            put_u32(&mut bytes, 0, 0x400);
            put_u32(&mut bytes, 4, *timestamp);
            put_u32(&mut bytes, 16, *buttons);
            put_i32(&mut bytes, 20, *x);
            put_i32(&mut bytes, 24, *y);
            put_i32(&mut bytes, 28, *dx);
            put_i32(&mut bytes, 32, *dy);
        }
        SdlInjectedEvent::MouseButton {
            timestamp,
            down,
            button,
            clicks,
            x,
            y,
        } => {
            put_u32(&mut bytes, 0, if *down { 0x401 } else { 0x402 });
            put_u32(&mut bytes, 4, *timestamp);
            put_u8(&mut bytes, 16, *button);
            put_u8(&mut bytes, 17, if *down { 1 } else { 0 });
            put_u8(&mut bytes, 18, *clicks);
            put_i32(&mut bytes, 20, *x);
            put_i32(&mut bytes, 24, *y);
        }
    }
    put_u32(&mut bytes, 8, window_id);
    Ok(bytes)
}

/// Whether an event type targets one window (`pollEvents` in `sdl.ts`).
pub fn is_targeted_event_type(event_type: u32) -> bool {
    event_type == 0x200
        || (0x300..=0x305).contains(&event_type)
        || (0x400..=0x403).contains(&event_type)
}

/// Joystick event types (`SdlJoystick.queueEvent`).
pub fn is_joystick_event_type(event_type: u32) -> bool {
    matches!(event_type, 0x600..=0x606)
}

/// Routes decoded poll frames to one window (`SdlWindow.pollEvents`
/// routing): joystick frames belong to device owners, targeted frames
/// only to the named window, everything else broadcasts. The caller
/// owns the per-window pending queues.
pub fn route_window_events(frames: &[(u32, u32, SdlEvent)], window_id: u32) -> Vec<SdlEvent> {
    let mut routed = Vec::new();
    for (raw_type, target, event) in frames {
        if matches!(
            event,
            SdlEvent::JoystickAxis { .. }
                | SdlEvent::JoystickHat { .. }
                | SdlEvent::JoystickButton { .. }
                | SdlEvent::JoystickRemoved { .. }
        ) {
            continue;
        }
        if is_targeted_event_type(*raw_type) && *target != window_id {
            continue;
        }
        routed.push(event.clone());
    }
    routed
}

/// Joystick profile (`SdlJoystick.openFirst`/`pollEvents`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SdlJoystickProfile {
    Linux,
    Windows,
}

/// Joystick open diagnostic messages (`SdlJoystick.openFirst`).
pub fn joystick_open_messages(profile: SdlJoystickProfile, hats: i64, balls: i64) -> Vec<String> {
    let mut messages = Vec::new();
    if profile == SdlJoystickProfile::Linux && (hats != 0 || balls != 0) {
        messages.push(format!(
            "SDL joystick has {} hats and {} balls; this Unix axis/button profile does not map them.",
            hats, balls
        ));
    }
    if profile == SdlJoystickProfile::Windows && balls != 0 {
        messages.push(format!(
            "SDL joystick has {} relative balls; Windows source mouse motion uses absolute U/V axes.",
            balls
        ));
    }
    messages
}

// Windows-profile polling synthesizes the current state in
// `SdlJoystickDevice::poll` (`SdlJoystick.pollEvents` windows leg).

/// The SDL window device (`SdlWindow` in `src/platform/sdl.ts`).
/// Owns the window state around the [`SdlVideoHost`] FFI seam: the
/// host performs the SDL call, this device enforces the validation,
/// error messages, and bookkeeping the TS class performs.
pub struct SdlWindowDevice {
    open: bool,
    window: usize,
    context: Option<usize>,
    renderer: Option<usize>,
    texture: Option<usize>,
    pub id: u32,
    pub backend: SdlWindowBackend,
    pub fullscreen_failure: Option<String>,
    /// CPU drawable size (texture size); GL windows read through the host.
    cpu_width: i64,
    cpu_height: i64,
    has_frame: bool,
    pub pending: Vec<SdlEvent>,
    procedure_leases: usize,
    render_enabled: bool,
    render_context_reserved: bool,
    input_owner: bool,
    gamma_owner: bool,
    gamma_original: Option<Box<[u16; 256]>>,
    gamma_capability: Option<SdlGammaCapability>,
    gamma_display_index: i64,
    gamma_display_name: String,
    driver: Option<String>,
    driver_loaded: bool,
}

impl SdlWindowDevice {
    /// Configured OpenGL library/driver override, if any.
    pub fn driver(&self) -> Option<&str> {
        self.driver.as_deref()
    }
    fn opened(&self) -> Result<(), String> {
        if !self.open {
            return Err("SDL window is closed".to_string());
        }
        Ok(())
    }

    /// Whether the window is closed.
    pub fn is_closed(&self) -> bool {
        !self.open
    }

    /// Opens the window (`SdlWindow.open`).
    pub fn open(
        host: &mut impl SdlVideoHost,
        options: &SdlWindowOptions,
        existing_gl_driver: Option<&str>,
    ) -> Result<Self, String> {
        validate_window_options(options)?;
        if options.backend == SdlWindowBackend::Gl {
            if let Some(existing) = existing_gl_driver {
                if existing != options.driver.as_deref().unwrap_or(existing)
                    && options.driver.as_deref().is_some_and(|d| d != existing)
                {
                    return Err(
                        "SDL cannot select different GL libraries for concurrent windows"
                            .to_string(),
                    );
                }
            }
        }
        host.init_subsystem(SDL_VIDEO_SUBSYSTEM)?;
        let mut window = 0usize;
        let mut context = 0usize;
        let mut renderer = 0usize;
        let mut texture = 0usize;
        let mut driver_loaded = false;
        let mut window_open = false;
        let mut context_open = false;
        let mut renderer_open = false;
        let mut texture_open = false;
        // The TS `try`/`catch` around everything after subsystem init:
        // a failure destroys what was created and quits the subsystem.
        let result = (|| -> Result<Self, String> {
            let display_index =
                sdl_display_index(options.display_index, host.num_video_displays()?)?;
            let (origin_x, origin_y, _, _) = host.display_bounds(display_index)?;
            let centered = 0x1fff0000i64 | display_index;
            let (x, y) = match options.position {
                Some((px, py)) if !options.fullscreen => (origin_x + px, origin_y + py),
                _ => (centered, centered),
            };
            sdl_native_integer(x, "SDL window x")?;
            sdl_native_integer(y, "SDL window y")?;
            host.event_state(0x1000, 0);
            host.event_state(0x1001, 0);
            host.event_state(0x305, 0);
            let flags = window_create_flags(
                options.hidden,
                options.backend == SdlWindowBackend::Gl,
                options.resizable,
            );
            let share_driver =
                existing_gl_driver.is_some() && options.driver.as_deref() == existing_gl_driver;
            if options.backend == SdlWindowBackend::Gl {
                if options.driver.is_some() {
                    let driver = options.driver.as_deref();
                    host.gl_load_library(if share_driver { None } else { driver })?;
                    driver_loaded = true;
                }
                host.gl_set_attribute(17, 2)?;
                host.gl_set_attribute(18, 1)?;
                host.gl_set_attribute(21, 2)?;
                host.gl_set_attribute(5, 1)?;
                host.gl_set_attribute(12, if options.stereo { 1 } else { 0 })?;
                host.gl_set_attribute(3, 0)?;
                let color_bits = source_visual_precision(options.color_bits as f64)?;
                let depth_bits = source_visual_precision(options.depth_bits as f64)?;
                let msaa_requested =
                    options.multisample_buffers > 0 && options.multisample_samples > 0;
                let msaa_candidates: Vec<(i64, i64)> = if msaa_requested {
                    vec![
                        (options.multisample_buffers, options.multisample_samples),
                        (0, 0),
                    ]
                } else {
                    vec![(0, 0)]
                };
                let mut failures: Vec<String> = Vec::new();
                let mut opened = false;
                'msaa: for &(ms_buffers, ms_samples) in &msaa_candidates {
                    if msaa_requested {
                        if let Err(err) = host
                            .gl_set_attribute(SDL_GL_MULTISAMPLEBUFFERS, ms_buffers)
                            .and_then(|()| {
                                host.gl_set_attribute(SDL_GL_MULTISAMPLESAMPLES, ms_samples)
                            })
                        {
                            failures.push(err);
                            continue;
                        }
                    }
                    for visual in visual_attempts(color_bits, depth_bits, options.stencil_bits) {
                        let attempt = (|| -> Result<(), String> {
                            for attribute in [0, 1, 2] {
                                host.gl_set_attribute(attribute, visual.component)?;
                            }
                            host.gl_set_attribute(6, visual.depth)?;
                            host.gl_set_attribute(7, visual.stencil)?;
                            window = host.create_window(
                                &options.title,
                                x,
                                y,
                                options.width,
                                options.height,
                                flags,
                            )?;
                            window_open = true;
                            context = host.gl_create_context(window)?;
                            context_open = true;
                            host.gl_make_current(window, Some(context))?;
                            let attributes: [(i64, i64); 6] = [
                                (0, visual.component),
                                (1, visual.component),
                                (2, visual.component),
                                (3, 0),
                                (6, visual.depth),
                                (7, visual.stencil),
                            ];
                            for (attribute, minimum) in attributes {
                                let actual = host.gl_get_attribute(attribute)?;
                                if !visual_attribute_ok(actual, minimum) {
                                    return Err(format!(
                                        "SDL visual attribute {} did not satisfy {} bits",
                                        attribute, minimum
                                    ));
                                }
                            }
                            Ok(())
                        })();
                        match attempt {
                            Ok(()) => {
                                opened = true;
                                break 'msaa;
                            }
                            Err(error) => {
                                failures.push(error);
                                if context_open {
                                    host.gl_delete_context(context);
                                    context_open = false;
                                }
                                if window_open {
                                    host.destroy_window(window);
                                    window_open = false;
                                }
                            }
                        }
                    }
                }
                if !opened {
                    return Err(format!(
                        "SDL could not create any source GL visual candidate: {:?}",
                        failures
                    ));
                }
                if !options.allow_software_gl {
                    let renderer_name = host.gl_get_renderer_name()?.to_lowercase();
                    if renderer_name == "mesa x11" || renderer_name == "mesa glx indirect" {
                        return Err("You are using software Mesa; add +set r_allowSoftwareGL 1 to allow this driver".to_string());
                    }
                }
            } else {
                window =
                    host.create_window(&options.title, x, y, options.width, options.height, flags)?;
                window_open = true;
            }
            let fullscreen_failure = match resolve_fullscreen(host, window, options)? {
                SdlFullscreenOutcome::Ok => None,
                SdlFullscreenOutcome::Failure(message) => Some(message),
            };
            let (cpu_width, cpu_height) = if options.backend == SdlWindowBackend::Cpu {
                renderer = host.create_renderer(window)?;
                renderer_open = true;
                let (width, height) = host.renderer_output_size(renderer)?;
                if width <= 0 || height <= 0 {
                    return Err("SDL returned invalid drawable dimensions".to_string());
                }
                texture = host.create_texture(renderer, width, height)?;
                texture_open = true;
                host.set_texture_blend_mode(texture, 0)?;
                (width, height)
            } else {
                host.drawable_size(window, options.backend)?
            };
            let id = host.window_id(window)?;
            if id == 0 {
                return Err("SDL_GetWindowID: window has no id".to_string());
            }
            let size = host.drawable_size(window, options.backend)?;
            if size.0 <= 0 || size.1 <= 0 {
                return Err("SDL returned invalid drawable dimensions".to_string());
            }
            Ok(Self {
                open: true,
                window,
                context: if options.backend == SdlWindowBackend::Gl {
                    Some(context)
                } else {
                    None
                },
                renderer: if options.backend == SdlWindowBackend::Cpu {
                    Some(renderer)
                } else {
                    None
                },
                texture: if options.backend == SdlWindowBackend::Cpu {
                    Some(texture)
                } else {
                    None
                },
                id,
                backend: options.backend,
                fullscreen_failure,
                cpu_width: if options.backend == SdlWindowBackend::Cpu {
                    cpu_width
                } else {
                    size.0
                },
                cpu_height: if options.backend == SdlWindowBackend::Cpu {
                    cpu_height
                } else {
                    size.1
                },
                has_frame: false,
                pending: Vec::new(),
                procedure_leases: 0,
                render_enabled: true,
                render_context_reserved: false,
                input_owner: false,
                gamma_owner: false,
                gamma_original: None,
                gamma_capability: None,
                gamma_display_index: 0,
                gamma_display_name: String::new(),
                driver: options.driver.clone(),
                driver_loaded,
            })
        })();
        match result {
            Ok(device) => Ok(device),
            Err(error) => {
                if texture_open {
                    host.destroy_texture(texture);
                }
                if renderer_open {
                    host.destroy_renderer(renderer);
                }
                if context_open {
                    host.gl_delete_context(context);
                }
                if window_open {
                    host.destroy_window(window);
                }
                if driver_loaded {
                    host.gl_unload_library();
                }
                host.quit_subsystem(SDL_VIDEO_SUBSYSTEM);
                Err(error)
            }
        }
    }

    /// Closes the window (`close`). GL procedure tables must be closed
    /// first, and the render context must not be reserved.
    pub fn close(&mut self, host: &mut impl SdlVideoHost) -> Result<(), String> {
        if !self.open {
            return Ok(());
        }
        if self.procedure_leases != 0 {
            return Err("Close GL procedure tables before closing the window".to_string());
        }
        if self.render_context_reserved {
            return Err("SDL render context is reserved for the worker".to_string());
        }
        let mut errors: Vec<String> = Vec::new();
        if self.gamma_owner {
            if let Err(error) = self.gamma_close(host) {
                errors.push(error);
            }
        }
        if self.input_owner {
            if let Err(error) = self.input_close(host) {
                errors.push(error);
            }
        }
        self.open = false;
        self.pending.clear();
        if self.backend == SdlWindowBackend::Cpu {
            if let Some(texture) = self.texture.take() {
                host.destroy_texture(texture);
            }
            if let Some(renderer) = self.renderer.take() {
                host.destroy_renderer(renderer);
            }
        } else if let Some(context) = self.context.take() {
            host.gl_delete_context(context);
        }
        host.destroy_window(self.window);
        if self.driver_loaded {
            host.gl_unload_library();
        }
        host.quit_subsystem(SDL_VIDEO_SUBSYSTEM);
        if errors.is_empty() {
            Ok(())
        } else {
            Err(format!("SDL window cleanup failed: {:?}", errors))
        }
    }

    /// `drawableSize`.
    pub fn drawable_size(&self, host: &mut impl SdlVideoHost) -> Result<(i64, i64), String> {
        self.opened()?;
        let (width, height) = host.drawable_size(self.window, self.backend)?;
        if width <= 0 || height <= 0 {
            return Err("SDL returned invalid drawable dimensions".to_string());
        }
        Ok((width, height))
    }

    /// `logicalSize`.
    pub fn logical_size(&self, host: &mut impl SdlVideoHost) -> Result<(i64, i64), String> {
        self.opened()?;
        let (width, height) = host.logical_size(self.window)?;
        if width <= 0 || height <= 0 {
            return Err("SDL returned invalid window dimensions".to_string());
        }
        Ok((width, height))
    }

    /// `setSize`.
    pub fn set_size(
        &self,
        host: &mut impl SdlVideoHost,
        width: i64,
        height: i64,
    ) -> Result<(), String> {
        self.opened()?;
        if !(1..=16384).contains(&width) || !(1..=16384).contains(&height) {
            return Err("SDL window dimensions must be integers in 1..16384".to_string());
        }
        if self.render_context_reserved {
            return Err("SDL render context is reserved for the worker".to_string());
        }
        host.set_window_size(self.window, width, height);
        Ok(())
    }

    /// `setVisible`.
    pub fn set_visible(&self, host: &mut impl SdlVideoHost, visible: bool) {
        if visible {
            host.show_window(self.window);
        } else {
            host.hide_window(self.window);
        }
    }

    /// `flags` getter.
    pub fn flags(&self, host: &mut impl SdlVideoHost) -> Result<u32, String> {
        self.opened()?;
        host.window_flags(self.window)
    }

    /// `ticks` getter.
    pub fn ticks(&self, host: &mut impl SdlVideoHost) -> Result<u32, String> {
        self.opened()?;
        Ok(host.ticks())
    }

    /// `renderingEnabled` getter.
    pub fn rendering_enabled(&self) -> bool {
        self.render_enabled
    }

    /// `getGlProcAddress`.
    pub fn get_gl_proc_address(
        &self,
        host: &mut impl SdlVideoHost,
        name: &str,
    ) -> Result<usize, String> {
        sdl_cstring(name)?;
        if name.is_empty() {
            return Err("GL procedure name is empty".to_string());
        }
        self.make_current(host)?;
        host.gl_get_proc_address(name)
    }

    /// `present` (CPU): uploads, recreates the texture on resize,
    /// and presents.
    pub fn present(&mut self, host: &mut impl SdlVideoHost, rgba: &[u8]) -> Result<(), String> {
        self.opened()?;
        if self.backend != SdlWindowBackend::Cpu {
            return Err("present requires a CPU window".to_string());
        }
        let (width, height) = self.drawable_size(host)?;
        validate_cpu_frame(rgba.len(), width, height)?;
        let (renderer, texture) = match (self.renderer, self.texture) {
            (Some(renderer), Some(texture)) => (renderer, texture),
            _ => return Err("SDL window is closed".to_string()),
        };
        if self.cpu_width != width || self.cpu_height != height {
            let new_texture = host.create_texture(renderer, width, height)?;
            host.set_texture_blend_mode(new_texture, 0)?;
            host.destroy_texture(texture);
            self.texture = Some(new_texture);
            self.cpu_width = width;
            self.cpu_height = height;
            self.has_frame = false;
        }
        let texture = self
            .texture
            .ok_or_else(|| "SDL window is closed".to_string())?;
        host.update_texture(texture, width, rgba)?;
        host.render_copy(renderer, texture)?;
        host.render_present(renderer);
        self.has_frame = true;
        Ok(())
    }

    /// `readPixels` (CPU): replays the retained texture before reading.
    pub fn read_pixels(&self, host: &mut impl SdlVideoHost) -> Result<Vec<u8>, String> {
        self.opened()?;
        if self.backend != SdlWindowBackend::Cpu {
            return Err("readPixels requires a CPU window".to_string());
        }
        if !self.has_frame {
            return Err("No framebuffer has been presented".to_string());
        }
        let (renderer, texture) = match (self.renderer, self.texture) {
            (Some(renderer), Some(texture)) => (renderer, texture),
            _ => return Err("SDL window is closed".to_string()),
        };
        let (width, height) = self.drawable_size(host)?;
        host.render_copy(renderer, texture)?;
        host.render_read_pixels(renderer, width, height)
    }

    /// `makeCurrent` (GL, main thread).
    pub fn make_current(&self, host: &mut impl SdlVideoHost) -> Result<(), String> {
        self.opened()?;
        if self.backend != SdlWindowBackend::Gl {
            return Err("makeCurrent requires a GL window".to_string());
        }
        if self.render_context_reserved {
            return Err("SDL render context is reserved for the worker".to_string());
        }
        let context = if self.render_enabled {
            self.context
        } else {
            None
        };
        host.gl_make_current(self.window, context)
    }

    /// `setRenderingEnabled` (GL, main thread).
    pub fn set_rendering_enabled(
        &mut self,
        host: &mut impl SdlVideoHost,
        enabled: bool,
    ) -> Result<(), String> {
        self.opened()?;
        if self.backend != SdlWindowBackend::Gl {
            return Err("setRenderingEnabled requires a GL window".to_string());
        }
        if self.render_context_reserved {
            return Err("SDL render context is reserved for the worker".to_string());
        }
        let context = if enabled { self.context } else { None };
        host.gl_make_current(self.window, context)?;
        self.render_enabled = enabled;
        Ok(())
    }

    /// `swap` (GL, main thread, diagnostic null-context dance).
    pub fn swap(&self, host: &mut impl SdlVideoHost) -> Result<(), String> {
        self.make_current(host)?;
        if self.backend != SdlWindowBackend::Gl {
            return Err("swap requires a GL window".to_string());
        }
        if !self.render_enabled {
            host.gl_make_current(self.window, self.context)?;
        }
        host.gl_swap_window(self.window);
        if !self.render_enabled {
            host.gl_make_current(self.window, None)?;
        }
        Ok(())
    }

    /// `setSwapInterval`: -1, 0, or 1 only.
    pub fn set_swap_interval(
        &self,
        host: &mut impl SdlVideoHost,
        interval: i64,
    ) -> Result<(), String> {
        self.opened()?;
        validate_swap_interval(interval)?;
        self.make_current(host)?;
        host.gl_set_swap_interval(interval)
    }

    /// Sets the OS window icon from packed RGBA8888 pixel data (`width * height * 4` bytes).
    pub fn set_icon_rgba(
        &self,
        host: &mut impl SdlVideoHost,
        width: i32,
        height: i32,
        rgba: &[u8],
    ) -> Result<(), String> {
        self.opened()?;
        host.set_window_icon_rgba(self.window, width, height, rgba)
    }

    /// `swapInterval` readback: -1, 0, or 1 only.
    pub fn swap_interval(&self, host: &mut impl SdlVideoHost) -> Result<i64, String> {
        self.make_current(host)?;
        check_swap_interval_readback(host.gl_get_swap_interval()?)
    }

    /// Retains GL procedures (`retainProcedures`).
    pub fn retain_procedures(&mut self, host: &mut impl SdlVideoHost) -> Result<(), String> {
        self.make_current(host)?;
        self.procedure_leases += 1;
        Ok(())
    }

    /// Releases one procedure retention.
    pub fn release_procedure(&mut self) {
        self.procedure_leases = self.procedure_leases.saturating_sub(1);
    }

    /// `detachRenderContext`: reserves the GL context for the worker.
    /// The transfer token and lease state live in
    /// `sdl_render_context.rs`; this device enforces the window-side
    /// checks and makings-current around the handoff.
    pub fn detach_render_context(&mut self, host: &mut impl SdlVideoHost) -> Result<(), String> {
        self.opened()?;
        if self.backend != SdlWindowBackend::Gl {
            return Err("detachRenderContext requires a GL window".to_string());
        }
        if self.render_context_reserved {
            return Err("SDL render context is reserved for the worker".to_string());
        }
        if self.procedure_leases != 0 {
            return Err("Close GL procedure tables before transferring the context".to_string());
        }
        host.gl_make_current(self.window, self.context)?;
        self.render_context_reserved = true;
        Ok(())
    }

    /// `restoreRenderContext`.
    pub fn restore_render_context(&mut self, host: &mut impl SdlVideoHost) -> Result<(), String> {
        self.opened()?;
        self.render_context_reserved = false;
        if !self.render_enabled {
            self.make_current(host)?;
        }
        Ok(())
    }

    /// `pushEvent`.
    pub fn push_event(
        &self,
        host: &mut impl SdlVideoHost,
        event: &SdlInjectedEvent,
    ) -> Result<(), String> {
        self.opened()?;
        let bytes = encode_injected_event(event, self.id)?;
        host.push_event(&bytes)?;
        Ok(())
    }

    /// Drains one poll frame: window routing is applied by the
    /// caller; joystick frames are consumed by the joystick device.
    /// Returns the decoded events and their raw types.
    pub fn poll(
        &mut self,
        host: &mut impl SdlVideoHost,
    ) -> Result<Vec<(u32, u32, SdlEvent)>, String> {
        self.opened()?;
        self.gamma_synchronize(host)?;
        host.pump_events();
        let mut frames = Vec::new();
        for (minimum, maximum) in [(0u32, 0x64fu32), (0x670, 0xffff)] {
            loop {
                let batch = host.peep_events(minimum, maximum)?;
                if batch.is_empty() {
                    break;
                }
                for bytes in batch {
                    let raw_type = u32::from_le_bytes(bytes[0..4].try_into().unwrap());
                    let window_id = u32::from_le_bytes(bytes[8..12].try_into().unwrap());
                    let event = decode_sdl_event(&bytes)?;
                    frames.push((raw_type, window_id, event));
                }
            }
        }
        self.gamma_synchronize(host)?;
        Ok(frames)
    }

    /// `beginInput`: leases text + relative mouse for gameplay.
    pub fn begin_input(&mut self, host: &mut impl SdlVideoHost) -> Result<bool, String> {
        self.opened()?;
        if self.input_owner {
            return Err("SDL gameplay input already has an owner".to_string());
        }
        host.start_text_input();
        self.input_owner = true;
        Ok(true)
    }

    /// `SdlInputLease.setRelativeMouse`.
    pub fn set_relative_mouse(
        &mut self,
        host: &mut impl SdlVideoHost,
        enabled: bool,
    ) -> Result<(), String> {
        self.opened()?;
        if !self.input_owner {
            return Err("SDL input lease is closed".to_string());
        }
        host.set_relative_mouse_mode(enabled)?;
        Ok(())
    }

    /// `relativeMouse` getter.
    pub fn relative_mouse(&self, host: &mut impl SdlVideoHost) -> bool {
        if !self.input_owner {
            return false;
        }
        host.relative_mouse_mode() != 0
    }

    fn input_close(&mut self, host: &mut impl SdlVideoHost) -> Result<(), String> {
        if !self.input_owner {
            return Ok(());
        }
        let mut errors: Vec<String> = Vec::new();
        if host.relative_mouse_mode() != 0 {
            if let Err(error) = host.set_relative_mouse_mode(false) {
                errors.push(error);
            }
        }
        host.stop_text_input();
        self.input_owner = false;
        if errors.is_empty() {
            Ok(())
        } else {
            Err(format!("SDL input release failed: {:?}", errors))
        }
    }

    /// `beginGamma`: one gamma window on one display.
    pub fn begin_gamma(
        &mut self,
        host: &mut impl SdlVideoHost,
    ) -> Result<SdlGammaCapability, String> {
        self.opened()?;
        if self.gamma_owner {
            return Err("SDL display gamma already has an owner".to_string());
        }
        let display = host.window_display_index(self.window)?;
        let count = host.num_video_displays()?;
        let flags = host.window_flags(self.window)?;
        let name = host.display_name(display).unwrap_or_default();
        let capability = if count != 1 {
            SdlGammaCapability::Unavailable {
                reason: "Gamma requires the single-display ownership profile".to_string(),
            }
        } else if (flags & 0x200) == 0 {
            SdlGammaCapability::Unavailable {
                reason: "Gamma acquisition requires actual native input focus".to_string(),
            }
        } else {
            match host.read_window_gamma_ramp(self.window) {
                None => SdlGammaCapability::Unsupported {
                    reason: "SDL_GetWindowGammaRamp failed".to_string(),
                },
                Some(ramp) => match host.window_gamma_ramp(self.window, &ramp) {
                    Err(error) => SdlGammaCapability::Unsupported { reason: error },
                    Ok(()) => {
                        self.gamma_original = Some(Box::new(ramp));
                        SdlGammaCapability::ApiAccepted {
                            display_index: display,
                            display_name: name.clone(),
                        }
                    }
                },
            }
        };
        self.gamma_capability = Some(capability.clone());
        self.gamma_display_index = display;
        self.gamma_display_name = name;
        self.gamma_owner = true;
        Ok(capability)
    }

    /// `SdlGammaLease.apply`.
    pub fn apply_gamma(&mut self, host: &mut impl SdlVideoHost, gamma: f64) -> Result<(), String> {
        validate_gamma(gamma)?;
        if !self.gamma_owner {
            return Err("SDL gamma lease is closed".to_string());
        }
        self.gamma_synchronize(host)?;
        match self.gamma_capability() {
            Some(SdlGammaCapability::ApiAccepted { .. }) => {}
            Some(capability) => {
                return Err(format!(
                    "SDL gamma is {}: {}",
                    capability.kind(),
                    capability.reason()
                ));
            }
            None => return Err("SDL gamma lease is closed".to_string()),
        }
        let mut ramp = [0u16; 256];
        host.calculate_gamma_ramp(gamma as f32, &mut ramp);
        host.window_gamma_ramp(self.window, &ramp)
    }

    /// Current gamma capability (None when the lease is closed).
    pub fn gamma_capability(&self) -> Option<SdlGammaCapability> {
        if !self.gamma_owner {
            return None;
        }
        self.gamma_capability.clone()
    }

    /// `SdlGammaLease.synchronize`: retires the lease when the single
    /// display it was accepted on is gone. Writes the original ramp
    /// back only when the same display is still present.
    pub fn gamma_synchronize(&mut self, host: &mut impl SdlVideoHost) -> Result<(), String> {
        if !self.gamma_owner {
            return Ok(());
        }
        if !matches!(
            self.gamma_capability,
            Some(SdlGammaCapability::ApiAccepted { .. })
        ) {
            return Ok(());
        }
        let (index, name, count, _, _) = self.display(host)?;
        let same_display = index == self.gamma_display_index && name == self.gamma_display_name;
        if count == 1 && same_display {
            return Ok(());
        }
        self.gamma_capability = Some(SdlGammaCapability::Retired {
            reason: "SDL display topology changed; hardware continuity and cross-display restoration are unsupported".to_string(),
        });
        if same_display {
            if let Some(ramp) = self.gamma_original.as_ref() {
                let original = **ramp;
                host.window_gamma_ramp(self.window, &original)?;
                self.gamma_original = None;
            }
        }
        Ok(())
    }

    fn gamma_close(&mut self, host: &mut impl SdlVideoHost) -> Result<(), String> {
        if !self.gamma_owner {
            return Ok(());
        }
        let mut result = Ok(());
        if let Some(ramp) = self.gamma_original.as_ref() {
            let original = **ramp;
            // Restore writes back only on the same display; a display
            // error still clears the lease (TS `finally`).
            match self.display(host) {
                Ok((index, name, _, _, _)) => {
                    if index == self.gamma_display_index && name == self.gamma_display_name {
                        result = host.window_gamma_ramp(self.window, &original);
                        if result.is_ok() {
                            self.gamma_original = None;
                        }
                    }
                }
                Err(error) => result = Err(error),
            }
        }
        self.gamma_owner = false;
        self.gamma_capability = None;
        result
    }

    /// `setFullscreen`.
    pub fn set_fullscreen(
        &self,
        host: &mut impl SdlVideoHost,
        enabled: bool,
    ) -> Result<(), String> {
        self.opened()?;
        if self.render_context_reserved {
            return Err("SDL render context is reserved for the worker".to_string());
        }
        host.set_window_fullscreen(self.window, if enabled { 0x1001 } else { 0 })
    }

    /// `fullscreen` getter.
    pub fn is_fullscreen(&self, host: &mut impl SdlVideoHost) -> Result<bool, String> {
        Ok((host.window_flags(self.window)? & 1) != 0)
    }

    /// `display` for this window: (index, name, count, refresh rate, bounds).
    #[allow(clippy::type_complexity)]
    pub fn display(
        &self,
        host: &mut impl SdlVideoHost,
    ) -> Result<(i64, String, i64, i64, (i64, i64, i64, i64)), String> {
        self.opened()?;
        let index = host.window_display_index(self.window)?;
        let count = host.num_video_displays()?;
        if count < 0 {
            return Err("SDL_GetNumVideoDisplays failed".to_string());
        }
        let mode_bytes = host.current_display_mode(index)?;
        let mode = decode_sdl_display_mode(&mode_bytes)?;
        let (x, y, width, height) = host.display_bounds(index)?;
        if width <= 0 || height <= 0 {
            return Err("SDL returned invalid display bounds".to_string());
        }
        Ok((
            index,
            host.display_name(index)?,
            count,
            mode.refresh_rate,
            (x, y, width, height),
        ))
    }

    /// `displayModes`: enumerated modes plus the desktop mode.
    pub fn display_modes(
        &self,
        host: &mut impl SdlVideoHost,
    ) -> Result<Vec<SdlDisplayMode>, String> {
        let (index, _, _, _, _) = self.display(host)?;
        let count = host.num_display_modes(index)?;
        if count < 0 {
            return Err("SDL_GetNumDisplayModes failed".to_string());
        }
        let mut modes = Vec::new();
        for ordinal in 0..count {
            modes.push(decode_sdl_display_mode(
                &host.display_mode(index, ordinal)?,
            )?);
        }
        modes.push(decode_sdl_display_mode(&host.current_display_mode(index)?)?);
        Ok(modes)
    }

    /// `capturePresentation`: the full state a later restore re-applies.
    pub fn capture_presentation(
        &self,
        host: &mut impl SdlVideoHost,
    ) -> Result<SdlWindowPresentation, String> {
        self.opened()?;
        let flags = host.window_flags(self.window)?;
        let (mode, visible, maximized, minimized, focused) = presentation_from_flags(flags);
        let (index, _, _, _, bounds) = self.display(host)?;
        let (window_x, window_y) = host.window_position(self.window)?;
        let mode_bytes = host.window_display_mode(self.window)?;
        let decoded = decode_sdl_display_mode(&mode_bytes)?;
        let format = u32::from_le_bytes(mode_bytes[0..4].try_into().unwrap());
        Ok(SdlWindowPresentation {
            size: self.logical_size(host)?,
            position: (window_x - bounds.0, window_y - bounds.1),
            display_index: index,
            display_mode: (format, decoded.width, decoded.height, decoded.refresh_rate),
            fullscreen: mode,
            visible,
            maximized,
            minimized,
            focused,
        })
    }

    /// `restorePresentation`: re-applies a captured state.
    pub fn restore_presentation(
        &self,
        host: &mut impl SdlVideoHost,
        state: &SdlWindowPresentation,
    ) -> Result<(), String> {
        self.opened()?;
        let (left, top, _, _) = host.display_bounds(state.display_index)?;
        host.window_op(self.window, "restore");
        host.set_window_fullscreen(self.window, 0)?;
        host.set_window_position(self.window, left + state.position.0, top + state.position.1)?;
        self.set_size(host, state.size.0, state.size.1)?;
        let mut mode = vec![0u8; 24];
        mode[0..4].copy_from_slice(&state.display_mode.0.to_le_bytes());
        mode[4..8].copy_from_slice(&(state.display_mode.1 as i32).to_le_bytes());
        mode[8..12].copy_from_slice(&(state.display_mode.2 as i32).to_le_bytes());
        mode[12..16].copy_from_slice(&(state.display_mode.3 as i32).to_le_bytes());
        host.set_window_display_mode(self.window, &mode)?;
        let flag = match state.fullscreen {
            SdlFullscreenMode::Exclusive => 1,
            SdlFullscreenMode::Desktop => 0x1001,
            SdlFullscreenMode::Windowed => 0,
        };
        host.set_window_fullscreen(self.window, flag)?;
        if state.maximized {
            host.window_op(self.window, "maximize");
        }
        if state.minimized {
            host.window_op(self.window, "minimize");
        }
        self.set_visible(host, state.visible);
        if state.visible && state.focused && !state.minimized {
            host.window_op(self.window, "raise");
        }
        Ok(())
    }
}

/// The SDL joystick device (`SdlJoystick` in `sdl.ts`).
pub struct SdlJoystickDevice {
    open: Option<usize>,
    pub instance: i32,
    pub name: String,
    pub axes: i64,
    pub buttons: i64,
    pub hats: i64,
    pub pending: Vec<SdlEvent>,
    pub profile: SdlJoystickProfile,
}

impl SdlJoystickDevice {
    /// Opens the first of up to four joysticks (`openFirst`).
    pub fn open_first(
        host: &mut impl SdlVideoHost,
        profile: SdlJoystickProfile,
        mut print: impl FnMut(&str),
    ) -> Result<Option<Self>, String> {
        host.init_subsystem(SDL_JOYSTICK_SUBSYSTEM)?;
        let count = host.num_joysticks()?;
        if count < 0 {
            host.quit_subsystem(SDL_JOYSTICK_SUBSYSTEM);
            return Err("SDL_NumJoysticks failed".to_string());
        }
        let mut pointer = None;
        for index in 0..count.min(4) {
            match host.joystick_open(index) {
                Ok(Some(joystick)) => {
                    pointer = Some(joystick);
                    break;
                }
                Ok(None) => print(&format!("SDL_JoystickOpen {}: no device\n", index)),
                Err(error) => print(&format!("SDL_JoystickOpen {}: {}\n", index, error)),
            }
        }
        let Some(joystick) = pointer else {
            host.quit_subsystem(SDL_JOYSTICK_SUBSYSTEM);
            return Ok(None);
        };
        let (instance, axes, buttons, hats, balls, name) = match host.joystick_description(joystick)
        {
            Ok(description) => description,
            Err(error) => {
                host.joystick_close(joystick);
                host.quit_subsystem(SDL_JOYSTICK_SUBSYSTEM);
                return Err(error);
            }
        };
        if profile == SdlJoystickProfile::Linux && (hats != 0 || balls != 0) {
            print(&format!(
                "SDL joystick has {} hats and {} balls; this Unix axis/button profile does not map them.\n",
                hats, balls
            ));
        }
        if profile == SdlJoystickProfile::Windows && balls != 0 {
            print(&format!(
                "SDL joystick has {} relative balls; Windows source mouse motion uses absolute U/V axes.\n",
                balls
            ));
        }
        Ok(Some(Self {
            open: Some(joystick),
            instance,
            name,
            axes,
            buttons,
            hats,
            pending: Vec::new(),
            profile,
        }))
    }

    /// Queues one joystick event on the matching device.
    ///
    /// Returns whether the event was a joystick event, matching
    /// `SdlJoystick.queueEvent`.
    pub fn queue_event(&mut self, event: &SdlEvent) -> bool {
        let instance = match event {
            SdlEvent::JoystickAxis { instance, .. }
            | SdlEvent::JoystickHat { instance, .. }
            | SdlEvent::JoystickButton { instance, .. }
            | SdlEvent::JoystickRemoved { instance, .. } => *instance,
            _ => return false,
        };
        if instance == self.instance {
            self.pending.push(event.clone());
        }
        true
    }

    /// `pollEvents`: pumps the device range and drains this
    /// joystick's queue, synthesizing state on the windows profile.
    pub fn poll(&mut self, host: &mut impl SdlVideoHost) -> Result<Vec<SdlEvent>, String> {
        let Some(joystick) = self.open else {
            return Err("SDL joystick is closed".to_string());
        };
        host.joystick_update();
        loop {
            let batch = host.peep_events(0x600, 0x606)?;
            if batch.is_empty() {
                break;
            }
            for bytes in batch {
                let event = decode_sdl_event(&bytes)?;
                self.queue_event(&event);
            }
        }
        let events = std::mem::take(&mut self.pending);
        if self.profile == SdlJoystickProfile::Windows {
            if events
                .iter()
                .any(|event| matches!(event, SdlEvent::JoystickRemoved { .. }))
            {
                return Ok(events
                    .into_iter()
                    .filter(|event| matches!(event, SdlEvent::JoystickRemoved { .. }))
                    .collect());
            }
            let timestamp = host.ticks();
            let instance = self.instance;
            let buttons = self.buttons;
            let axes = self.axes;
            let hats = self.hats;
            let mut state = Vec::new();
            for button in 0..buttons.min(32) {
                state.push(SdlEvent::JoystickButton {
                    timestamp,
                    instance,
                    button: button as u8,
                    down: host.joystick_button(joystick, button)? != 0,
                });
            }
            for axis in 0..axes.min(6) {
                state.push(SdlEvent::JoystickAxis {
                    timestamp,
                    instance,
                    axis: axis as u8,
                    value: host.joystick_axis(joystick, axis)? as i16,
                });
            }
            if hats != 0 {
                state.push(SdlEvent::JoystickHat {
                    timestamp,
                    instance,
                    hat: 0,
                    value: host.joystick_hat(joystick, 0)? as u8,
                });
            }
            return Ok(state);
        }
        Ok(events)
    }

    /// `close`.
    pub fn close(&mut self, host: &mut impl SdlVideoHost) {
        let Some(joystick) = self.open.take() else {
            return;
        };
        self.pending.clear();
        host.joystick_close(joystick);
        host.quit_subsystem(SDL_JOYSTICK_SUBSYSTEM);
    }
}

// `SdlWindow`/`SdlJoystick` in `src/platform/sdl.ts`: the canonical
// names for the state-machine devices over [`SdlVideoHost`]. The
// recording `SdlStub` is a legacy compatibility shim; prefer these.
pub type SdlWindow = SdlWindowDevice;
pub type SdlJoystick = SdlJoystickDevice;

/// Presentation snapshot (`SdlWindowPresentation` in `sdl.ts`).
#[derive(Clone, Debug)]
pub struct SdlWindowPresentation {
    pub size: (i64, i64),
    pub position: (i64, i64),
    pub display_index: i64,
    pub display_mode: (u32, i64, i64, i64),
    pub fullscreen: SdlFullscreenMode,
    pub visible: bool,
    pub maximized: bool,
    pub minimized: bool,
    pub focused: bool,
}

/// `openSdlUrl` in `src/platform/sdl.ts`: opens `url` in the browser.
/// A NUL in `url` fails with `SDL string contains NUL` (the TS `cString`
/// gate, via [`sdl_cstring`]); any non-zero `SDL_OpenURL` result maps to
/// the fixed TS message.
pub fn open_sdl_url(host: &mut impl SdlVideoHost, url: &str) -> Result<(), String> {
    sdl_cstring(url)?;
    host.open_url(url)
        .map_err(|_| "Could not open the sign-in browser.".to_string())
}

/// `writeSdlClipboard` in `src/platform/sdl.ts`: replaces the platform
/// clipboard with `text`. A NUL in `text` fails with `SDL string contains
/// NUL`; an `SDL_SetClipboardText` failure surfaces as
/// `SDL_SetClipboardText: <error>` (the TS `checked` wrapper).
pub fn write_sdl_clipboard(host: &mut impl SdlVideoHost, text: &str) -> Result<(), String> {
    sdl_cstring(text)?;
    host.set_clipboard_text(text)
        .map_err(|error| format!("SDL_SetClipboardText: {}", error))
}

/// `readSdlClipboard` in `src/platform/sdl.ts`: returns the clipboard
/// token bytes (`sourceClipboardBytes` over the SDL-owned allocation)
/// or `None` when SDL has no clipboard text. The host copies the
/// allocation before `SDL_free`, so no decoding happens here.
pub fn read_sdl_clipboard(host: &mut impl SdlVideoHost) -> Option<Vec<u8>> {
    host.get_clipboard_text()
        .map(|bytes| source_clipboard_bytes(&bytes))
}
