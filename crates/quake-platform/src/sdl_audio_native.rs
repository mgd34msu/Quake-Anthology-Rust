// SPDX-License-Identifier: GPL-2.0-or-later
//! Concrete `dlopen`-backed SDL2 audio output driver.
//!
//! Uses [`crate::sdl::open_sdl2_audio_library`] to bind every symbol in
//! [`crate::sdl::SDL2_AUDIO_SYMBOLS`] eagerly and drives a real hardware
//! `SDL_OpenAudioDevice` queue (matching `sdl2Backend` in `src/platform/audio.ts`).

use std::ffi::{c_char, c_int, c_void, CStr, CString};

use crate::sdl::{
    open_sdl2_audio_library, signed16_native, NativeLibraryHandle, NativeLibraryOptions,
    SdlAudioError, SdlAudioOptions, SdlAudioState, SDL_AUDIO_MAX_SAFE_FRAMES, SDL_AUDIO_SUBSYSTEM,
};

#[cfg(unix)]
fn sym_addr(handle: &NativeLibraryHandle, name: &str) -> *mut c_void {
    handle
        .address(name)
        .unwrap_or_else(|| panic!("missing resolved SDL2 audio symbol {name}"))
}

#[cfg(unix)]
fn cstr_from_ptr(ptr: *const c_char) -> String {
    if ptr.is_null() {
        return String::new();
    }
    unsafe { CStr::from_ptr(ptr).to_string_lossy().into_owned() }
}

/// Real SDL2 audio output device over `dlopen`.
pub struct NativeSdlAudioDevice {
    #[cfg(unix)]
    handle: NativeLibraryHandle,
    #[cfg(unix)]
    device_id: u32,
    #[cfg(unix)]
    closed: bool,
    pub sample_rate: i64,
    pub channels: u8,
    pub sample_bits: u8,
    pub device_name: Option<String>,
    pub buffer_frames: i64,
    pub max_queued_frames: i64,
    #[cfg(unix)]
    clock_frequency: u64,
    #[cfg(unix)]
    elapsed_ticks: u128,
    #[cfg(unix)]
    playing_since: Option<u64>,
}

impl NativeSdlAudioDevice {
    /// Enumerate SDL2 playback audio device names.
    pub fn output_device_names() -> Vec<String> {
        #[cfg(unix)]
        {
            let exec = std::env::current_exe()
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_else(|_| "/quake-anthology".to_string());
            let home = std::env::var("HOME").unwrap_or_else(|_| "/".to_string());
            let options = NativeLibraryOptions::from_process(&exec, &home);
            let Ok(handle) = open_sdl2_audio_library(&options) else {
                return Vec::new();
            };
            let f_hint: unsafe extern "C" fn(*const c_char, *const c_char) -> c_int =
                unsafe { std::mem::transmute(sym_addr(&handle, "SDL_SetHint")) };
            let f_init: unsafe extern "C" fn(u32) -> c_int =
                unsafe { std::mem::transmute(sym_addr(&handle, "SDL_InitSubSystem")) };
            let f_quit: unsafe extern "C" fn(u32) =
                unsafe { std::mem::transmute(sym_addr(&handle, "SDL_QuitSubSystem")) };
            let f_num: unsafe extern "C" fn(c_int) -> c_int =
                unsafe { std::mem::transmute(sym_addr(&handle, "SDL_GetNumAudioDevices")) };
            let f_name: unsafe extern "C" fn(c_int, c_int) -> *const c_char =
                unsafe { std::mem::transmute(sym_addr(&handle, "SDL_GetAudioDeviceName")) };
            let k = CString::new("SDL_NO_SIGNAL_HANDLERS").unwrap();
            let v = CString::new("1").unwrap();
            unsafe {
                let _ = f_hint(k.as_ptr(), v.as_ptr());
                if f_init(SDL_AUDIO_SUBSYSTEM) < 0 {
                    return Vec::new();
                }
            }
            let count = unsafe { f_num(0) };
            let mut out = Vec::new();
            for i in 0..count.max(0) {
                let name = cstr_from_ptr(unsafe { f_name(i, 0) });
                if !name.is_empty() {
                    out.push(name);
                }
            }
            unsafe { f_quit(SDL_AUDIO_SUBSYSTEM) };
            out
        }
        #[cfg(not(unix))]
        {
            Vec::new()
        }
    }

    /// Open a real SDL2 hardware audio playback device.
    pub fn open(options: SdlAudioOptions) -> Result<Self, SdlAudioError> {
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
        #[cfg(unix)]
        {
            let exec = std::env::current_exe()
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_else(|_| "/quake-anthology".to_string());
            let home = std::env::var("HOME").unwrap_or_else(|_| "/".to_string());
            let lib_options = NativeLibraryOptions::from_process(&exec, &home);
            let handle = open_sdl2_audio_library(&lib_options).map_err(|failures| {
                let msg = failures
                    .iter()
                    .map(|f| format!("{}: {}", f.candidate, f.message))
                    .collect::<Vec<_>>()
                    .join("; ");
                SdlAudioError::unavailable(&format!("SDL2 audio unavailable: {msg}"))
            })?;
            let get_error = || -> String {
                let f: unsafe extern "C" fn() -> *const c_char =
                    unsafe { std::mem::transmute(sym_addr(&handle, "SDL_GetError")) };
                cstr_from_ptr(unsafe { f() })
            };
            let f_hint: unsafe extern "C" fn(*const c_char, *const c_char) -> c_int =
                unsafe { std::mem::transmute(sym_addr(&handle, "SDL_SetHint")) };
            let f_init: unsafe extern "C" fn(u32) -> c_int =
                unsafe { std::mem::transmute(sym_addr(&handle, "SDL_InitSubSystem")) };
            let f_quit: unsafe extern "C" fn(u32) =
                unsafe { std::mem::transmute(sym_addr(&handle, "SDL_QuitSubSystem")) };
            let k = CString::new("SDL_NO_SIGNAL_HANDLERS").unwrap();
            let v = CString::new("1").unwrap();
            unsafe {
                let _ = f_hint(k.as_ptr(), v.as_ptr());
                if f_init(SDL_AUDIO_SUBSYSTEM) < 0 {
                    return Err(SdlAudioError::unavailable(&format!(
                        "SDL_InitSubSystem AUDIO: {}",
                        get_error()
                    )));
                }
            }
            #[repr(C)]
            struct SdlAudioSpecC {
                freq: c_int,
                format: u16,
                channels: u8,
                silence: u8,
                samples: u16,
                padding: u16,
                size: u32,
                callback: *const c_void,
                userdata: *mut c_void,
            }
            let format: u16 = if options.sample_bits == 16 {
                signed16_native(cfg!(target_endian = "little")) as u16
            } else {
                0x0008
            };
            let requested_frames = (options.buffer_frames as u32)
                .next_power_of_two()
                .clamp(64, 32768) as u16;
            let desired = SdlAudioSpecC {
                freq: options.sample_rate as c_int,
                format,
                channels: options.channels,
                silence: 0,
                samples: requested_frames,
                padding: 0,
                size: 0,
                callback: std::ptr::null(),
                userdata: std::ptr::null_mut(),
            };
            let mut obtained = SdlAudioSpecC {
                freq: 0,
                format: 0,
                channels: 0,
                silence: 0,
                samples: 0,
                padding: 0,
                size: 0,
                callback: std::ptr::null(),
                userdata: std::ptr::null_mut(),
            };

            if options.device_name.is_some() {
                let f_num: unsafe extern "C" fn(c_int) -> c_int =
                    unsafe { std::mem::transmute(sym_addr(&handle, "SDL_GetNumAudioDevices")) };
                let _ = unsafe { f_num(0) };
            }
            let c_name = options
                .device_name
                .as_deref()
                .map(|n| CString::new(n).expect("validated"));
            let f_open: unsafe extern "C" fn(
                *const c_char,
                c_int,
                *const SdlAudioSpecC,
                *mut SdlAudioSpecC,
                c_int,
            ) -> u32 = unsafe { std::mem::transmute(sym_addr(&handle, "SDL_OpenAudioDevice")) };
            let dev_id = unsafe {
                f_open(
                    c_name.as_ref().map_or(std::ptr::null(), |s| s.as_ptr()),
                    0,
                    &desired,
                    &mut obtained,
                    0,
                )
            };
            if dev_id == 0 {
                let err = get_error();
                unsafe { f_quit(SDL_AUDIO_SUBSYSTEM) };
                return Err(SdlAudioError::unavailable(&format!(
                    "SDL_OpenAudioDevice: {err}"
                )));
            }
            let actual_frames = obtained.samples as i64;
            let f_freq: unsafe extern "C" fn() -> u64 =
                unsafe { std::mem::transmute(sym_addr(&handle, "SDL_GetPerformanceFrequency")) };
            let clock_frequency = unsafe { f_freq() };
            if actual_frames <= 0 || clock_frequency == 0 {
                let f_close: unsafe extern "C" fn(u32) =
                    unsafe { std::mem::transmute(sym_addr(&handle, "SDL_CloseAudioDevice")) };
                unsafe {
                    f_close(dev_id);
                    f_quit(SDL_AUDIO_SUBSYSTEM);
                }
                return Err(SdlAudioError::unavailable(
                    "SDL returned invalid audio buffer or clock parameters",
                ));
            }
            Ok(Self {
                handle,
                device_id: dev_id,
                closed: false,
                sample_rate: options.sample_rate,
                channels: options.channels,
                sample_bits: options.sample_bits,
                device_name: options.device_name,
                buffer_frames: actual_frames,
                max_queued_frames: options.sample_rate * 2,
                clock_frequency,
                elapsed_ticks: 0,
                playing_since: None,
            })
        }
        #[cfg(not(unix))]
        {
            Err(SdlAudioError::unavailable(
                "NativeSdlAudioDevice requires Unix dlopen",
            ))
        }
    }

    fn frame_bytes(&self) -> usize {
        usize::from(self.channels) * usize::from(self.sample_bits / 8)
    }

    #[cfg(unix)]
    fn counter(&self) -> u64 {
        let f: unsafe extern "C" fn() -> u64 =
            unsafe { std::mem::transmute(sym_addr(&self.handle, "SDL_GetPerformanceCounter")) };
        unsafe { f() }
    }

    #[cfg(unix)]
    fn playing_ticks(&self) -> u128 {
        match self.playing_since {
            None => self.elapsed_ticks,
            Some(since) => self.elapsed_ticks + u128::from(self.counter().wrapping_sub(since)),
        }
    }

    /// Queued input frames currently buffered in SDL2.
    pub fn queued_frames(&self) -> Result<i64, String> {
        #[cfg(unix)]
        {
            if self.closed {
                return Err("SDL audio device is closed".to_string());
            }
            let f: unsafe extern "C" fn(u32) -> u32 =
                unsafe { std::mem::transmute(sym_addr(&self.handle, "SDL_GetQueuedAudioSize")) };
            let bytes = unsafe { f(self.device_id) } as usize;
            let fb = self.frame_bytes();
            if fb == 0 || !bytes.is_multiple_of(fb) {
                return Err("SDL queued audio size is not frame aligned".to_string());
            }
            Ok((bytes / fb) as i64)
        }
        #[cfg(not(unix))]
        {
            Err("SDL audio device is closed".to_string())
        }
    }

    /// Logical playing frame clock.
    pub fn playback_frames(&self) -> Result<i64, String> {
        #[cfg(unix)]
        {
            if self.closed {
                return Err("SDL audio device is closed".to_string());
            }
            let frames = self.playing_ticks() * (self.sample_rate as u128)
                / u128::from(self.clock_frequency);
            if frames > SDL_AUDIO_MAX_SAFE_FRAMES as u128 {
                return Err("SDL playback clock exceeds safe frame positions".to_string());
            }
            Ok(frames as i64)
        }
        #[cfg(not(unix))]
        {
            Err("SDL audio device is closed".to_string())
        }
    }

    /// Queue raw little-endian PCM bytes (`i16` for 16-bit, `u8` for 8-bit).
    pub fn queue_bytes(&mut self, bytes: &[u8]) -> Result<(), String> {
        #[cfg(unix)]
        {
            if self.closed {
                return Err("SDL audio device is closed".to_string());
            }
            let fb = self.frame_bytes();
            if fb == 0 || !bytes.len().is_multiple_of(fb) {
                return Err("Audio sample count is not channel aligned".to_string());
            }
            let frames = (bytes.len() / fb) as i64;
            if self.queued_frames()? + frames > self.max_queued_frames {
                return Err("SDL audio queue exceeds the two-second limit".to_string());
            }
            if !bytes.is_empty() {
                let f: unsafe extern "C" fn(u32, *const c_void, u32) -> c_int =
                    unsafe { std::mem::transmute(sym_addr(&self.handle, "SDL_QueueAudio")) };
                let rc = unsafe {
                    f(
                        self.device_id,
                        bytes.as_ptr() as *const c_void,
                        bytes.len() as u32,
                    )
                };
                if rc < 0 {
                    let f_err: unsafe extern "C" fn() -> *const c_char =
                        unsafe { std::mem::transmute(sym_addr(&self.handle, "SDL_GetError")) };
                    return Err(format!(
                        "SDL_QueueAudio: {}",
                        cstr_from_ptr(unsafe { f_err() })
                    ));
                }
            }
            Ok(())
        }
        #[cfg(not(unix))]
        {
            let _ = bytes;
            Err("SDL audio device is closed".to_string())
        }
    }

    /// Queue interleaved signed 16-bit samples.
    pub fn queue_i16(&mut self, samples: &[i16]) -> Result<(), String> {
        if self.sample_bits != 16 {
            return Err("Audio samples do not match the device format".to_string());
        }
        let mut bytes = Vec::with_capacity(samples.len() * 2);
        for s in samples {
            bytes.extend_from_slice(&s.to_le_bytes());
        }
        self.queue_bytes(&bytes)
    }

    /// Queue interleaved unsigned 8-bit samples.
    pub fn queue_u8(&mut self, samples: &[u8]) -> Result<(), String> {
        if self.sample_bits != 8 {
            return Err("Audio samples do not match the device format".to_string());
        }
        self.queue_bytes(samples)
    }

    /// Clear queued samples.
    pub fn clear(&mut self) -> Result<(), String> {
        #[cfg(unix)]
        {
            if self.closed {
                return Err("SDL audio device is closed".to_string());
            }
            let f: unsafe extern "C" fn(u32) =
                unsafe { std::mem::transmute(sym_addr(&self.handle, "SDL_ClearQueuedAudio")) };
            unsafe { f(self.device_id) };
            Ok(())
        }
        #[cfg(not(unix))]
        {
            Err("SDL audio device is closed".to_string())
        }
    }

    /// Pause playback.
    pub fn pause(&mut self) -> Result<(), String> {
        #[cfg(unix)]
        {
            if self.closed {
                return Err("SDL audio device is closed".to_string());
            }
            if let Some(since) = self.playing_since.take() {
                self.elapsed_ticks += u128::from(self.counter().wrapping_sub(since));
            }
            let f: unsafe extern "C" fn(u32, c_int) =
                unsafe { std::mem::transmute(sym_addr(&self.handle, "SDL_PauseAudioDevice")) };
            unsafe { f(self.device_id, 1) };
            Ok(())
        }
        #[cfg(not(unix))]
        {
            Err("SDL audio device is closed".to_string())
        }
    }

    /// Resume playback.
    pub fn resume(&mut self) -> Result<(), String> {
        #[cfg(unix)]
        {
            if self.closed {
                return Err("SDL audio device is closed".to_string());
            }
            if self.playing_since.is_none() {
                self.playing_since = Some(self.counter());
            }
            let f: unsafe extern "C" fn(u32, c_int) =
                unsafe { std::mem::transmute(sym_addr(&self.handle, "SDL_PauseAudioDevice")) };
            unsafe { f(self.device_id, 0) };
            Ok(())
        }
        #[cfg(not(unix))]
        {
            Err("SDL audio device is closed".to_string())
        }
    }

    /// Current playback state.
    pub fn state(&self) -> SdlAudioState {
        #[cfg(unix)]
        {
            if self.closed {
                SdlAudioState::Closed
            } else if self.playing_since.is_none() {
                SdlAudioState::Paused
            } else {
                SdlAudioState::Playing
            }
        }
        #[cfg(not(unix))]
        {
            SdlAudioState::Closed
        }
    }

    /// Close the SDL2 audio device and quit the audio subsystem (idempotent).
    pub fn close(&mut self) -> Result<(), String> {
        #[cfg(unix)]
        {
            if self.closed {
                return Ok(());
            }
            self.closed = true;
            self.playing_since = None;
            let f_close: unsafe extern "C" fn(u32) =
                unsafe { std::mem::transmute(sym_addr(&self.handle, "SDL_CloseAudioDevice")) };
            let f_quit: unsafe extern "C" fn(u32) =
                unsafe { std::mem::transmute(sym_addr(&self.handle, "SDL_QuitSubSystem")) };
            unsafe {
                f_close(self.device_id);
                f_quit(SDL_AUDIO_SUBSYSTEM);
            }
            Ok(())
        }
        #[cfg(not(unix))]
        {
            Ok(())
        }
    }
}

impl Drop for NativeSdlAudioDevice {
    fn drop(&mut self) {
        let _ = self.close();
    }
}
