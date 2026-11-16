// SPDX-License-Identifier: GPL-2.0-or-later
//! NEEDS-LIB-REGISTRATION: pub mod app_host_slice; in crates/quake-app/src/lib.rs
//! Application host slice: SDL window, audio, art, and capture state machines
//! over the existing `quake-platform` / `quake-render` / `quake-audio` seams,
//! plus the live `NativeUiController` registration of the `app_ui_settings`
//! page plans and the legacy-menu draw + script-execution leg
//! (`ui_legacy` / `ui_runtime`).
//!
//! Ports of the host slice of `src/app/bootstrap/application.ts`
//! (`SdlWindow` window/input leases from `src/platform/sdl.ts`,
//! `ApplicationAudio` from `src/app/bootstrap/audio.ts`,
//! `loadMenuArtImage` from `src/app/bootstrap/menu-art.ts`,
//! `ApplicationCapture` from `src/app/bootstrap/capture.ts` +
//! `FrameCapture` from `src/capture/index.ts`, `registerSettingsMenus` from
//! `src/ui/settings/index.ts`, and the `UiRuntime` script/draw dispatch
//! from `src/ui/common/legacy/runtime.ts`).
//!
//! `quake-platform`, `quake-render`, and `quake-audio` are not dependencies
//! of this crate (the orchestrator owns that integration), so the native
//! devices sit behind the seam traits below (`[WindowHost]`, `[AudioHost]`,
//! `[FrameSource]`, `[ArtLoader]`). The state machines here own validation,
//! ordering, and fallback policy and are fully tested with in-memory hosts.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use quake_foundation::{EventCursor, EventRing};

use quake_contracts::identity::SeatId;
use quake_contracts::ui::UiDrawCommand;
use quake_contracts::ui::UiDrawContext;
use quake_core::command_buffer::CommandBuffer;
use quake_core::cvars::CvarRegistry;
use quake_formats::capture::{
    encode_screenshot, make_levelshot, screenshot_name, CaptureResult, FrameCapture,
    ScreenshotFormat, ScreenshotNaming,
};

use crate::app_audio_host::{
    open_output_device, ApplicationAudioKernel, AudioHost, DEFAULT_EFFECTS_VOLUME,
};
use crate::app_capture::application_capture_root;
use crate::app_ui_settings::{SettingBinding, SettingsPage, SETTINGS_ROOT_MENU};
use crate::menu_art::{is_menu_art, MenuArtRegistry, MENU_ART_MANIFEST};
use crate::ui_controller::NativeUiController;
use crate::ui_skin::UiSkin;
use crate::ui_legacy::UiMenuDefinition;
use crate::ui_runtime::{UiRuntime, UiRuntimeEvent};

// ---------------------------------------------------------------------------
// SDL window host slice (SdlWindow in platform/sdl.ts)
// ---------------------------------------------------------------------------

/// Window backend (`SdlWindowOptions.backend`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WindowBackend {
    Gl,
    Cpu,
}

impl WindowBackend {
    pub fn id(self) -> &'static str {
        match self {
            WindowBackend::Gl => "gl",
            WindowBackend::Cpu => "cpu",
        }
    }
}

/// Window open request (`SdlWindowOptions` subset).
#[derive(Clone, Debug, PartialEq)]
pub struct WindowRequest {
    pub title: String,
    pub width: i64,
    pub height: i64,
    pub backend: WindowBackend,
    pub hidden: bool,
    pub fullscreen: bool,
    pub display_index: i64,
    pub gamma: f64,
}

impl Default for WindowRequest {
    fn default() -> Self {
        Self {
            title: "Quake Anthology".to_string(),
            width: 960,
            height: 600,
            backend: WindowBackend::Gl,
            hidden: false,
            fullscreen: false,
            display_index: -1,
            gamma: 1.0,
        }
    }
}

impl WindowRequest {
    /// `SdlWindow.open` dimension gate: integers in 1..=16384.
    pub fn validate_dimensions(&self) -> Result<(), String> {
        for (label, value) in [("width", self.width), ("height", self.height)] {
            if value < 1 || value > 16384 {
                return Err("SDL window dimensions must be integers in 1..16384".to_string());
            }
            let _ = label;
        }
        if !(0.5..=3.0).contains(&self.gamma) {
            return Err("Display gamma must be between 0.5 and 3".to_string());
        }
        Ok(())
    }
}

/// One polled SDL event (`SdlEvent` subset the app consumes).
#[derive(Clone, Debug, PartialEq)]
pub struct WindowEvent {
    pub kind: String,
    pub code: i64,
    pub window_id: u32,
}

/// Host seam for the native SDL window (quicksilver `SdlWindow`).
pub trait WindowHost {
    /// Open the native window; the slice validates first.
    fn open(&mut self, request: &WindowRequest) -> Result<(), String>;
    /// Poll queued events in order.
    fn poll_events(&mut self) -> Vec<WindowEvent>;
    /// Present one frame; returns the frame index.
    fn present(&mut self) -> Result<u64, String>;
    /// Resize the window.
    fn resize(&mut self, width: i64, height: i64) -> Result<(), String>;
    /// Close the window.
    fn close(&mut self);
    /// Whether the native window is open.
    fn is_open(&self) -> bool;
}

/// Window state machine over a [`WindowHost`].
///
/// Quitting is idempotent, events for foreign windows are ignored, and a
/// `quit` event requests exit without closing (the lifecycle in
/// `bootstrap` closes after `run`, mirroring `main.ts`).
#[derive(Clone, Debug, PartialEq)]
pub struct WindowSlice {
    request: WindowRequest,
    opened: bool,
    frames: u64,
    resize_count: u64,
    quit_requested: bool,
}

impl WindowSlice {
    /// Validate and open; fails before touching the host on bad dimensions.
    pub fn open<H: WindowHost>(request: WindowRequest, host: &mut H) -> Result<Self, String> {
        request.validate_dimensions()?;
        host.open(&request)?;
        Ok(Self {
            request,
            opened: true,
            frames: 0,
            resize_count: 0,
            quit_requested: false,
        })
    }

    pub fn request(&self) -> &WindowRequest {
        &self.request
    }

    pub fn is_open(&self) -> bool {
        self.opened
    }

    pub fn frames_presented(&self) -> u64 {
        self.frames
    }

    pub fn resizes(&self) -> u64 {
        self.resize_count
    }

    pub fn quit_requested(&self) -> bool {
        self.quit_requested
    }

    /// Drains the host queue, dropping events for foreign window ids.
    pub fn poll<H: WindowHost>(&mut self, host: &mut H, window_id: u32) -> Vec<WindowEvent> {
        let events = host.poll_events();
        let mut kept = Vec::new();
        for event in events {
            if event.window_id != window_id {
                continue;
            }
            if event.kind == "quit" {
                self.quit_requested = true;
            }
            kept.push(event);
        }
        kept
    }

    pub fn present<H: WindowHost>(&mut self, host: &mut H) -> Result<u64, String> {
        if !self.opened {
            return Err("SDL window is closed".to_string());
        }
        let frame = host.present()?;
        self.frames = frame;
        Ok(frame)
    }

    pub fn resize<H: WindowHost>(&mut self, host: &mut H, width: i64, height: i64) -> Result<(), String> {
        if !self.opened {
            return Err("SDL window is closed".to_string());
        }
        let mut next = self.request.clone();
        next.width = width;
        next.height = height;
        next.validate_dimensions()?;
        host.resize(width, height)?;
        self.request = next;
        self.resize_count += 1;
        Ok(())
    }

    /// Requests exit (does not close; see `main.ts` signal handling).
    pub fn request_quit(&mut self) {
        self.quit_requested = true;
    }

    /// One frame-loop step: poll events then present, returning both
    /// (`renderer.window.pollEvents` + `renderer.present` in
    /// `application.ts` headless leg). The poll filters foreign window
    /// ids; a `quit` event arms `quit_requested` but does not close.
    /// A closed window fails before touching the host.
    pub fn drain_frame<H: WindowHost>(
        &mut self,
        host: &mut H,
        window_id: u32,
    ) -> Result<(Vec<WindowEvent>, u64), String> {
        if !self.opened {
            return Err("SDL window is closed".to_string());
        }
        let events = self.poll(host, window_id);
        if self.quit_requested {
            return Ok((events, self.frames));
        }
        let frame = self.present(host)?;
        Ok((events, frame))
    }

    /// Poll-only step for the startup menu loop: drains events without
    /// presenting, so the menu can draw before presenting.
    pub fn poll_events<H: WindowHost>(&mut self, host: &mut H, window_id: u32) -> Vec<WindowEvent> {
        self.poll(host, window_id)
    }

    /// Whether the window is still open (frame-loop `alive` check).
    pub fn alive(&self) -> bool {
        self.opened && !self.quit_requested
    }

    /// Closes the host window; idempotent.
    pub fn close<H: WindowHost>(&mut self, host: &mut H) {
        if self.opened {
            host.close();
            self.opened = false;
        }
    }
}

/// One frame-loop tick outcome (`WindowSlice` headless frame).
#[derive(Clone, Debug, PartialEq)]
pub struct WindowFrameOutcome {
    /// Polled events filtered by window id.
    pub events: Vec<WindowEvent>,
    /// Presented frame index (or the last frame when quit was requested).
    pub presented: u64,
    /// Whether quit was requested this frame.
    pub quit_requested: bool,
}

// ---------------------------------------------------------------------------
// Audio host slice (ApplicationAudio in app/bootstrap/audio.ts)
// ---------------------------------------------------------------------------

/// Audio output transfer prepared by [`AudioSlice::prepare_output_transfer`].
pub struct AudioOutputTransfer {
    device: Option<String>,
    effects_volume: f64,
    music_volume: f64,
}

impl AudioOutputTransfer {
    /// Rebinds the next slice to the retained device and volumes
    /// (`prepareOutputTransfer` in TS).
    pub fn apply<H: AudioHost>(
        self,
        host: H,
        seed: u32,
    ) -> Result<AudioSlice<H>, String> {
        let kernel = ApplicationAudioKernel::new(host, seed, self.device.as_deref())?;
        let mut slice = AudioSlice { kernel };
        slice.set_effects_volume(self.effects_volume);
        slice.set_music_volume(self.music_volume);
        Ok(slice)
    }
}

/// Audio state machine over an [`AudioHost`] (native `UnifiedAudio`).
pub struct AudioSlice<H: AudioHost> {
    kernel: ApplicationAudioKernel<H>,
}

impl<H: AudioHost> AudioSlice<H> {
    pub fn new(host: H, seed: u32, device_name: Option<&str>) -> Result<Self, String> {
        Ok(Self {
            kernel: ApplicationAudioKernel::new(host, seed, device_name)?,
        })
    }

    /// Output-device fallback (`openOutputDevice` in `audio/output.ts`).
    pub fn open_device_fallback(
        device_name: Option<&str>,
        try_open: impl FnMut(Option<&str>) -> Result<(), String>,
    ) -> Result<crate::app_audio_host::DeviceOpenOutcome, String> {
        open_output_device(device_name, try_open)
    }

    pub fn bind_volume_cvars(&mut self, volume: Option<f64>, bgmvolume: Option<f64>) {
        self.kernel.bind_volume_cvars(volume, bgmvolume);
    }

    pub fn effects_volume(&self) -> f64 {
        self.kernel.effects_volume()
    }

    pub fn music_volume(&self) -> f64 {
        self.kernel.music_volume()
    }

    pub fn set_effects_volume(&mut self, value: f64) {
        self.kernel.set_effects_volume(value);
    }

    pub fn set_music_volume(&mut self, value: f64) {
        self.kernel.set_music_volume(value);
    }

    /// `syncGeometry` (`s_geometryAcoustics` in `audio.ts`).
    pub fn sync_geometry(&mut self, cvar: Option<f64>) -> bool {
        self.kernel.sync_geometry(cvar)
    }

    /// Captures device + volumes without closing the engine
    /// (`prepareOutputTransfer` in `audio.ts`).
    pub fn prepare_output_transfer(&self, device: Option<&str>) -> AudioOutputTransfer {
        AudioOutputTransfer {
            device: device.map(|name| name.to_string()),
            effects_volume: self.effects_volume(),
            music_volume: self.music_volume(),
        }
    }

    pub fn reset_round(&mut self) {
        self.kernel.reset_round();
    }

    pub fn close(&mut self) {
        self.kernel.close();
    }

    pub fn is_closed(&self) -> bool {
        self.kernel.is_closed()
    }

    pub fn kernel(&self) -> &ApplicationAudioKernel<H> {
        &self.kernel
    }

    pub fn kernel_mut(&mut self) -> &mut ApplicationAudioKernel<H> {
        &mut self.kernel
    }

    /// Default effects volume shared with [`DEFAULT_EFFECTS_VOLUME`].
    pub fn default_effects_volume() -> f64 {
        DEFAULT_EFFECTS_VOLUME
    }
}

// ---------------------------------------------------------------------------
// Art host slice (loadMenuArtImage in app/bootstrap/menu-art.ts)
// ---------------------------------------------------------------------------

/// Loader seam for embedded menu artwork bytes.
pub trait ArtLoader {
    fn load(&self, path: &str) -> Result<Vec<u8>, String>;
}

/// Art state machine over [`MenuArtRegistry`] + an [`ArtLoader`].
pub struct ArtSlice<L: ArtLoader> {
    registry: MenuArtRegistry,
    loader: L,
    decoded_bytes: usize,
}

impl<L: ArtLoader> ArtSlice<L> {
    pub fn new(loader: L) -> Self {
        Self {
            registry: MenuArtRegistry::new(),
            loader,
            decoded_bytes: 0,
        }
    }

    pub fn is_menu_art(path: &str) -> bool {
        is_menu_art(path)
    }

    /// Loads and marks one embedded asset decoded; unknown paths and loader
    /// failures surface as errors (no canned bytes).
    pub fn ensure_decoded(&mut self, path: &str) -> Result<usize, String> {
        let slot = self.registry.slot(path)?;
        if self.registry.is_decoded(slot) {
            return Ok(slot);
        }
        let bytes = self.loader.load(path)?;
        if bytes.is_empty() {
            return Err(format!("Menu artwork is empty: {path}"));
        }
        self.decoded_bytes += bytes.len();
        self.registry.mark_decoded(slot);
        Ok(slot)
    }

    /// Decodes every registered asset in manifest order.
    pub fn ensure_all_decoded(&mut self) -> Result<usize, String> {
        for entry in MENU_ART_MANIFEST {
            self.ensure_decoded(entry.file)?;
        }
        Ok(self.decoded_count())
    }

    pub fn decoded_count(&self) -> usize {
        (0..self.registry.len())
            .filter(|slot| self.registry.is_decoded(*slot))
            .count()
    }

    pub fn decoded_bytes(&self) -> usize {
        self.decoded_bytes
    }

    pub fn pending_paths(&self) -> Vec<String> {
        (0..self.registry.len())
            .filter(|slot| !self.registry.is_decoded(*slot))
            .map(|slot| {
                MENU_ART_MANIFEST
                    .get(slot)
                    .map(|entry| entry.file.to_string())
                    .unwrap_or_default()
            })
            .collect()
    }

    pub fn registry(&self) -> &MenuArtRegistry {
        &self.registry
    }
}

// ---------------------------------------------------------------------------
// Capture host slice (ApplicationCapture / FrameCapture)
// ---------------------------------------------------------------------------

/// Renderer frame seam: the host supplies the next presented RGBA frame.
pub trait FrameSource {
    fn next_frame(&self) -> Result<(usize, usize, Vec<u8>), String>;
    fn map_name(&self) -> String;
}

/// Default screenshot quality (`encodeScreenshot` default in
/// `capture/index.ts`).
pub const DEFAULT_SCREENSHOT_QUALITY: i32 = 90;

/// Default screenshot naming (`defaultNaming` in `capture.ts`).
pub fn default_screenshot_naming() -> ScreenshotNaming {
    ScreenshotNaming {
        directory: "screenshots".to_string(),
        prefix: "shot".to_string(),
        digits: 4,
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PendingCaptureWrite {
    pub path: String,
    pub bytes: Vec<u8>,
}

/// File-backed capture state machine: queues writes and drains them
/// atomically (temp file + rename), mirroring `FrameCapture` + the
/// `capture.ts` drain ordering. The `screenshot` / `levelshot` methods
/// are the live readback leg over [`FrameCapture`] (the formats kernel
/// leaves readbacks caller-provided): frames come from the
/// [`FrameSource`] seam, file policy from the kernel.
pub struct CaptureSlice<S: FrameSource> {
    root: String,
    naming: ScreenshotNaming,
    map_name: String,
    source: Option<S>,
    writes: VecDeque<PendingCaptureWrite>,
    counter: usize,
    closed: bool,
    rejected: Vec<String>,
    levelshots: usize,
    /// Lazily built kernel (`frameCapture` in `capture.ts`).
    frame_capture: Option<FrameCapture>,
    /// Root/naming identity generation: TS rebuilds on `root` change
    /// or naming object identity (`!==`), so every `set_root` /
    /// `set_naming` call bumps this even for an equal value.
    capture_generation: u64,
    /// Generation the built `frame_capture` was created for.
    frame_capture_generation: u64,
    frame_capture_builds: usize,
}

impl<S: FrameSource> CaptureSlice<S> {
    pub fn new(root: String, naming: ScreenshotNaming, map_name: String, source: Option<S>) -> Self {
        Self {
            root,
            naming,
            map_name,
            source,
            writes: VecDeque::new(),
            counter: 0,
            closed: false,
            rejected: Vec::new(),
            levelshots: 0,
            frame_capture: None,
            capture_generation: 0,
            frame_capture_generation: 0,
            frame_capture_builds: 0,
        }
    }

    pub fn root(&self) -> &str {
        &self.root
    }

    pub fn map_name(&self) -> &str {
        &self.map_name
    }

    pub fn set_map_name(&mut self, map_name: String) {
        self.map_name = map_name;
    }

    /// Retargets the capture root (`services.root()` in `capture.ts`
    /// is read per capture); the next `screenshot` / `levelshot`
    /// rebuilds the kernel for the new root.
    pub fn set_root(&mut self, root: String) {
        self.root = root;
        self.capture_generation += 1;
    }

    pub fn set_naming(&mut self, naming: ScreenshotNaming) {
        self.naming = naming;
        self.capture_generation += 1;
    }

    pub fn pending_writes(&self) -> usize {
        self.writes.len()
    }

    pub fn rejected(&self) -> &[String] {
        &self.rejected
    }

    pub fn levelshots(&self) -> usize {
        self.levelshots
    }

    pub fn next_shot_name(&self) -> String {
        screenshot_name(&self.naming, self.counter)
    }

    /// Screenshots the next presented frame into the pending queue (`captureFrame`).
    pub fn capture_frame(&mut self, format: ScreenshotFormat, quality: i32) -> Result<String, String> {
        let source = self
            .source
            .as_ref()
            .ok_or_else(|| "Capture requires a frame source".to_string())?;
        let (width, height, pixels) = source.next_frame()?;
        let index = self.counter;
        self.counter += 1;
        let filename = screenshot_name(&self.naming, index);
        let path = quake_formats::capture::join_folder(&self.root, &filename);
        let encoded = encode_screenshot(width, height, &pixels, format, quality)?;
        self.enqueue(PendingCaptureWrite { path: path.clone(), bytes: encoded });
        Ok(path)
    }

    /// Derives a 128x128 levelshot from the next frame (`makeLevelshot`).
    pub fn capture_levelshot(&mut self, gamma: Option<&[u8]>) -> Result<LevelshotData, String> {
        let source = self
            .source
            .as_ref()
            .ok_or_else(|| "Capture requires a frame source".to_string())?;
        let (width, height, pixels) = source.next_frame()?;
        let shot = make_levelshot(width, height, &pixels, gamma)?;
        self.levelshots += 1;
        Ok(LevelshotData {
            width: shot.width,
            height: shot.height,
            pixels: shot.pixels,
        })
    }

    /// `currentFrameCapture` in `capture.ts`: builds the kernel on
    /// first use and rebuilds it when the root or naming identity
    /// changed since the last build (a rebuild resets the per-format
    /// scan cursors, as a fresh TS `FrameCapture` does).
    fn current_frame_capture(&mut self) -> &mut FrameCapture {
        if self.frame_capture.is_none()
            || self.frame_capture_generation != self.capture_generation
        {
            self.frame_capture = Some(FrameCapture::new(
                self.root.clone(),
                self.naming.clone(),
            ));
            self.frame_capture_generation = self.capture_generation;
            self.frame_capture_builds += 1;
        }
        self.frame_capture
            .as_mut()
            .expect("frame capture built above")
    }

    /// Kernel builds so far (`currentFrameCapture` constructions).
    pub fn frame_capture_builds(&self) -> usize {
        self.frame_capture_builds
    }

    /// Unnamed-shot limit for the current naming (`get limit` in
    /// `capture/index.ts`: `10^digits`, or 1_000_000 below 4 digits).
    pub fn screenshot_limit(&self) -> usize {
        quake_formats::capture::screenshot_limit(self.naming.digits)
    }

    /// First unnamed index the kernel will try for `format`
    /// (`nextShot.get(format) ?? 0`); 0 before the first build.
    pub fn next_shot_index(&self, format: ScreenshotFormat) -> usize {
        self.frame_capture
            .as_ref()
            .map(|capture| capture.next_index(format))
            .unwrap_or(0)
    }

    fn readback_frame(&self) -> Result<(usize, usize, Vec<u8>), String> {
        self.source
            .as_ref()
            .ok_or_else(|| "Capture requires a frame source".to_string())?
            .next_frame()
    }

    fn reject_closed(&mut self) -> Result<(), String> {
        if self.closed {
            self.rejected
                .push("Console output owner is closed\n".to_string());
            return Err("Console output owner is closed".to_string());
        }
        Ok(())
    }

    /// `FrameCapture.screenshot` over the readback seam: reads the
    /// next frame, encodes it, then writes the named path atomically
    /// or scans for the first free unnamed slot (exclusive create,
    /// per-format cursor, `screenshot_limit` cap with the TS
    /// `No free screenshot filename after ...` error). Writes are
    /// immediate like the TS write chain; the queued `capture_frame`
    /// leg above keeps the drain-after-present ordering. A closed
    /// owner fails before reading a frame (`queue` in `capture.ts`).
    pub fn screenshot(
        &mut self,
        format: ScreenshotFormat,
        name: Option<&str>,
        quality: i32,
    ) -> Result<CaptureResult, String> {
        self.reject_closed()?;
        let (width, height, pixels) = self.readback_frame()?;
        self.current_frame_capture()
            .screenshot(width, height, &pixels, format, name, quality)
    }

    /// `screenshot` with the TS defaults (`format ?? "png"`, encode
    /// quality 90 in `capture/index.ts`).
    pub fn screenshot_default(
        &mut self,
        name: Option<&str>,
    ) -> Result<CaptureResult, String> {
        self.screenshot(ScreenshotFormat::Png, name, DEFAULT_SCREENSHOT_QUALITY)
    }

    /// `FrameCapture.levelshot` over the readback seam: downsamples
    /// the next frame to 128x128 and writes `levelshots/{map}.tga`
    /// atomically (`maps/` and `.bsp` stripped from the map name).
    /// Unlike `capture_levelshot` (in-memory only) this leg writes.
    pub fn levelshot(
        &mut self,
        gamma: Option<&[u8]>,
    ) -> Result<CaptureResult, String> {
        self.reject_closed()?;
        let (width, height, pixels) = self.readback_frame()?;
        let map_name = self.map_name.clone();
        let result = self.current_frame_capture().levelshot(
            width,
            height,
            &pixels,
            &map_name,
            gamma,
        )?;
        self.levelshots += 1;
        Ok(result)
    }

    fn next_shot_path(&self) -> String {
        let path = quake_formats::capture::join_folder(&self.root, &self.next_shot_name());
        let _ = ScreenshotFormat::Tga;
        path
    }

    fn enqueue(&mut self, write: PendingCaptureWrite) {
        if self.closed {
            self.rejected.push("Console output owner is closed\n".to_string());
            return;
        }
        self.writes.push_back(write);
    }

    /// Enqueues a pre-encoded write (orders after frame captures).
    pub fn queue(&mut self, write: PendingCaptureWrite) {
        self.enqueue(write);
    }

    /// Drains pending writes to disk in order; returns files written.
    pub fn drain(&mut self) -> Result<usize, String> {
        let mut written = 0;
        while let Some(write) = self.writes.pop_front() {
            write_atomically(&write.path, &write.bytes)?;
            written += 1;
        }
        Ok(written)
    }

    /// Drains like `drain` without propagating the first failure; callers
    /// that already reported a fatal error use this (`APP-006` in `main.ts`).
    pub fn drain_best_effort(&mut self) -> usize {
        let mut written = 0;
        while let Some(write) = self.writes.pop_front() {
            if write_atomically(&write.path, &write.bytes).is_ok() {
                written += 1;
            }
        }
        written
    }

    pub fn close(&mut self) -> usize {
        self.closed = true;
        self.drain_best_effort()
    }

    pub fn is_closed(&self) -> bool {
        self.closed
    }
}

/// In-memory levelshot payload.
#[derive(Clone, Debug, PartialEq)]
pub struct LevelshotData {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<u8>,
}

/// Atomic file write: temp sibling + rename (mirrors `writeBehaviorDocument`).
pub fn write_atomically(path: &str, bytes: &[u8]) -> Result<(), String> {
    let target = Path::new(path);
    if let Some(parent) = target.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)
                .map_err(|error| format!("Capture write failed: {error}"))?;
        }
    }
    let mut temp: PathBuf = target.to_path_buf();
    let name = target
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "screenshot.tmp".to_string());
    temp.set_file_name(format!(".{name}.tmp"));
    std::fs::write(&temp, bytes).map_err(|error| format!("Capture write failed: {error}"))?;
    std::fs::rename(&temp, target).map_err(|error| {
        let _ = std::fs::remove_file(&temp);
        format!("Capture write failed: {error}")
    })?;
    Ok(())
}

/// Capture root for a user content root (`applicationCaptureRoot`).
pub fn capture_root(user_content_root: Option<&str>) -> String {
    application_capture_root(user_content_root)
}

// ---------------------------------------------------------------------------
// Settings live registration (registerSettingsMenus over NativeUiController)
// ---------------------------------------------------------------------------

/// Builds the `UiMenuDefinition` for one planned settings page.
/// Delegates to the settings-planner implementation so the controller
/// wiring and the plan share one definition builder.
pub fn settings_page_definition(page: &SettingsPage) -> UiMenuDefinition {
    crate::app_ui_settings::settings_page_menu_definition(page)
}

/// Registers every planned settings page plus the `Options` root menu on a
/// live [`NativeUiController`] (`registerSettingsMenus` in TS).
/// Returns the registered menu ids (pages first, root last). The live
/// implementation lives in [`crate::app_ui_settings::register_settings_pages_on_controller`]
/// (the page planner owns the plan; this slice delegates so window/audio/
/// art/capture hosts and the controller wiring share one registration).
pub fn register_settings_pages(
    controller: &mut NativeUiController,
    bindings: &[SettingBinding],
) -> Result<Vec<String>, String> {
    crate::app_ui_settings::register_settings_pages_on_controller(controller, bindings)
}

// ---------------------------------------------------------------------------
// Graphical seat wiring (`createSeatUi` + `createSeatPresentation` in
// `seat-factory.ts` / `presentation.ts`: one controller + one world
// presentation per local seat, built from the window/audio/art/capture
// slices above; the renderer/audio/art hosts stay shared across seats
// as in `GraphicalApplication`).
// ---------------------------------------------------------------------------

/// One seat's graphical wiring: the live menu controller plus the world
/// presentation host (`createSeatUi` + `createSeatPresentation` in TS,
/// headless): the controller owns the `NativeUiController` menus, the
/// presentation owns the viewport/layout for this seat index.
pub struct GraphicalSeat {
    /// Seat index in the local layout.
    pub seat_index: usize,
    /// Live menu controller for the seat.
    pub controller: NativeUiController,
    /// World presentation host for the seat.
    pub presentation: crate::app_presentation_host::WorldSeatPresentationHost,
}

impl GraphicalSeat {
    /// Build one seat (`createSeatUi` + `createSeatPresentation`
    /// headless): the controller is created for `seat` with `skin` and
    /// `bindings`, the presentation for `seat_index` of `seat_count`.
    pub fn create(
        seat_index: usize,
        seat_count: i64,
        seat: SeatId,
        skin: UiSkin,
        bindings: Vec<quake_contracts::ui::InputBinding>,
    ) -> Result<Self, String> {
        let controller = NativeUiController::new(seat, skin, bindings);
        let presentation =
            crate::app_presentation_host::WorldSeatPresentationHost::open(seat_index, seat_count)?;
        Ok(Self { seat_index, controller, presentation })
    }

    /// Seat viewport for the renderer size (`seatViewport`).
    pub fn viewport(&self, width: f64, height: f64) -> Result<crate::app_presentation_host::SeatViewport, String> {
        self.presentation.viewport(width, height)
    }

    /// Publish a new layout for this seat (`publishLayout`).
    pub fn publish_layout(&mut self, index: i64, count: i64) -> Result<(), String> {
        self.presentation.publish_layout(index, count)
    }
}

/// Create one graphical seat per local seat (`stageGraphical` seat
/// loop in `application.ts`): seats `0..seat_count` in order. Fails
/// closed on an invalid layout before building any seat.
pub fn create_graphical_seats(
    seat_count: i64,
    seats: &[SeatId],
    skin: &UiSkin,
    bindings: Vec<quake_contracts::ui::InputBinding>,
) -> Result<Vec<GraphicalSeat>, String> {
    crate::app_presentation_host::validate_seat_layout(0, seat_count)?;
    if seats.len() != seat_count as usize {
        return Err(format!(
            "Seat count mismatch: expected {seat_count}, got {}",
            seats.len()
        ));
    }
    let mut created = Vec::new();
    for (index, seat) in seats.iter().enumerate() {
        created.push(GraphicalSeat::create(index, seat_count, seat.clone(), skin.clone(), bindings.clone())?);
    }
    Ok(created)
}

// ---------------------------------------------------------------------------
// Legacy menu script execution + draw leg (ui_legacy / ui_runtime)
// ---------------------------------------------------------------------------

/// Host that executes drained `UiRuntime` scripts against the live command
/// and cvar stores (the `runtime.ts` dispatch leg).
pub struct LegacyScriptHost {
    commands: CommandBuffer,
    cvars: CvarRegistry,
    executed: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LegacyScriptReport {
    pub executed: Vec<String>,
    pub failed: Vec<String>,
    pub cvar_writes: Vec<String>,
}

impl LegacyScriptHost {
    pub fn new(commands: CommandBuffer, cvars: CvarRegistry) -> Self {
        Self {
            commands,
            cvars,
            executed: Vec::new(),
        }
    }

    pub fn commands(&self) -> &CommandBuffer {
        &self.commands
    }

    pub fn commands_mut(&mut self) -> &mut CommandBuffer {
        &mut self.commands
    }

    pub fn cvars(&self) -> &CvarRegistry {
        &self.cvars
    }

    pub fn cvars_mut(&mut self) -> &mut CvarRegistry {
        &mut self.cvars
    }

    /// Drains the runtime queue and executes each script in order.
    /// `set name value` writes the cvar; `+command` and bare commands
    /// dispatch through [`CommandBuffer`]; unknown commands are recorded
    /// as failures (never silently dropped).
    pub fn execute_drained(&mut self, runtime: &mut UiRuntime) -> LegacyScriptReport {
        let scripts = runtime.drain_scripts();
        self.execute_scripts(scripts)
    }

    /// Executes one brace-balanced script text (splits on `;` / newline).
    pub fn execute_scripts(&mut self, scripts: Vec<String>) -> LegacyScriptReport {
        let mut report = LegacyScriptReport {
            executed: Vec::new(),
            failed: Vec::new(),
            cvar_writes: Vec::new(),
        };
        for script in scripts {
            for statement in script.split([';', '\n']) {
                let statement = statement.trim();
                if statement.is_empty() {
                    continue;
                }
                match self.execute_statement(statement) {
                    Ok(cvar) => {
                        report.executed.push(statement.to_string());
                        if let Some(name) = cvar {
                            report.cvar_writes.push(name);
                        }
                    }
                    Err(error) => report.failed.push(format!("{statement}: {error}")),
                }
            }
        }
        self.executed.extend(report.executed.clone());
        report
    }

    fn execute_statement(&mut self, statement: &str) -> Result<Option<String>, String> {
        if let Some(rest) = statement.strip_prefix("set ") {
            let mut parts = rest.split_whitespace();
            let name = parts
                .next()
                .ok_or_else(|| "cvar assignment requires a name".to_string())?;
            let value = parts.next().unwrap_or("");
            if self.cvars.set(name, value).is_none() {
                return Err(format!("Unknown cvar: {name}"));
            }
            return Ok(Some(name.to_string()));
        }
        let argv: Vec<String> = statement.split_whitespace().map(|s| s.to_string()).collect();
        if argv.is_empty() {
            return Ok(None);
        }
        self.commands.dispatch(&argv)?;
        Ok(None)
    }

    pub fn executed_tests(&self) -> &[String] {
        &self.executed
    }
}

/// Draws the focused legacy menu as contracts commands (the draw leg of
/// `runtime.ts`, via `UiRuntime::draw`).
pub fn legacy_draw(
    runtime: &UiRuntime,
    context: &UiDrawContext,
    font: &str,
    font_scale: f64,
    colors: (
        quake_contracts::math::Vec4,
        quake_contracts::math::Vec4,
        quake_contracts::math::Vec4,
    ),
) -> Result<Vec<UiDrawCommand>, String> {
    runtime.draw(context, font, font_scale, colors)
}

/// Handles one runtime event, executing its script payload immediately.
pub fn handle_runtime_event(
    host: &mut LegacyScriptHost,
    event: &UiRuntimeEvent,
) -> Option<LegacyScriptReport> {
    match event {
        UiRuntimeEvent::Activated { script, .. } => script
            .clone()
            .map(|script| host.execute_scripts(vec![script])),
        UiRuntimeEvent::FocusScript { script, .. } => {
            Some(host.execute_scripts(vec![script.clone()]))
        }
        _ => None,
    }
}

/// Seat id helper for constructing a live [`NativeUiController`].
pub fn settings_controller(
    seat: SeatId,
    skin: UiSkin,
    bindings: Vec<quake_contracts::ui::InputBinding>,
) -> NativeUiController {
    NativeUiController::new(seat, skin, bindings)
}

// ---------------------------------------------------------------------------
// remote-seat-pump.ts: RemoteSeatPump (remote application frame pump)
// ---------------------------------------------------------------------------
//
// A seat awaits world publication without holding another seat's packet
// poll: `poll` drives the wire lane, `enqueue` queues a publication
// guarded by a `ready` predicate, `drain_ready` executes ready
// publications in admission order, and `close` retires pending
// publications then closes the source. The Rust port is synchronous:
// TS `Promise` rendezvous become admission ids plus recorded outcomes
// (`Completed` / `Failed` / `Retired`), and the async pending-poll /
// pending-drain guards collapse into the synchronous call order — the
// ordering and failure policy are unchanged.

/// Retirement error (`retirementError` in TS).
pub const REMOTE_PUMP_RETIREMENT_ERROR: &str = "Remote seat publication was retired";
/// Publication ring capacity (`new EventRing(4096)` in TS).
pub const REMOTE_PUMP_PUBLICATION_CAPACITY: usize = 4096;

/// Wire-lane seam (`RemoteSeatSource["network"]["poll"]` + `close`).
pub trait RemotePumpSource {
    fn poll(&mut self, now_milliseconds: u64) -> Result<(), String>;
    fn close(&mut self) -> Result<(), String>;
}

/// One queued publication operation (`Publication` in TS).
pub struct RemoteSeatPublication {
    ready: Box<dyn Fn() -> bool>,
    operation: Option<Box<dyn FnOnce() -> Result<(), String>>>,
}

/// Clonable ring handle: the ring clones handles, the operation runs
/// once through the shared slot.
type PublicationHandle = Arc<Mutex<RemoteSeatPublication>>;

/// Recorded publication outcome (the sync stand-in for the TS
/// `enqueue` promise result).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RemotePublicationOutcome {
    Completed(u64),
    Failed(u64, String),
    Retired(u64),
}

/// `RemoteSeatPump` in TS, synchronous port.
pub struct RemoteSeatPump<S: RemotePumpSource> {
    source: S,
    publications: EventRing<PublicationHandle>,
    cursor: EventCursor,
    closed: bool,
    closing: bool,
    poll_in_flight: bool,
    failure: Option<String>,
    drain_error: Option<String>,
    outcomes: Vec<RemotePublicationOutcome>,
}

impl<S: RemotePumpSource> RemoteSeatPump<S> {
    pub fn new(source: S) -> Self {
        let mut publications = EventRing::new(REMOTE_PUMP_PUBLICATION_CAPACITY);
        let cursor = publications.open_cursor(false);
        Self {
            source,
            publications,
            cursor,
            closed: false,
            closing: false,
            poll_in_flight: false,
            failure: None,
            drain_error: None,
            outcomes: Vec::new(),
        }
    }

    pub fn source(&self) -> &S {
        &self.source
    }

    pub fn source_mut(&mut self) -> &mut S {
        &mut self.source
    }

    pub fn is_closed(&self) -> bool {
        self.closed
    }

    pub fn is_closing(&self) -> bool {
        self.closing
    }

    /// Latched fault (`failure` in TS).
    pub fn failure(&self) -> Option<&str> {
        self.failure.as_deref()
    }

    /// `throwFailure` in TS.
    pub fn throw_failure(&self) -> Result<(), String> {
        match &self.failure {
            Some(error) => Err(error.clone()),
            None => Ok(()),
        }
    }

    /// Publications awaiting admission-order drain.
    pub fn pending_publications(&self) -> u64 {
        self.publications.pending(&self.cursor)
    }

    /// Recorded publication outcomes in completion order.
    pub fn outcomes(&self) -> &[RemotePublicationOutcome] {
        &self.outcomes
    }

    /// `poll` in TS: no-op while closed, a poll is in flight, or a
    /// failure is latched; a non-retirement poll error latches.
    pub fn poll(&mut self, now_milliseconds: u64) {
        if self.closed || self.poll_in_flight || self.failure.is_some() {
            return;
        }
        self.poll_in_flight = true;
        let result = self.source.poll(now_milliseconds);
        self.poll_in_flight = false;
        if let Err(error) = result {
            if error != REMOTE_PUMP_RETIREMENT_ERROR {
                self.failure = Some(error);
            }
        }
    }

    /// `enqueue` in TS: queues `operation` behind the `ready` gate and
    /// returns its admission id; a closed pump rejects with the
    /// retirement error (the sync stand-in for the rejected promise).
    pub fn enqueue(
        &mut self,
        operation: impl FnOnce() -> Result<(), String> + 'static,
        ready: impl Fn() -> bool + 'static,
    ) -> Result<u64, String> {
        if self.closed {
            return Err(REMOTE_PUMP_RETIREMENT_ERROR.to_string());
        }
        let handle = Arc::new(Mutex::new(RemoteSeatPublication {
            ready: Box::new(ready),
            operation: Some(Box::new(operation)),
        }));
        let id = self.publications.append(handle);
        if id == 0 {
            return Err("Remote seat publication queue is full".to_string());
        }
        Ok(id)
    }

    /// `enqueue` with an always-true `ready` gate.
    pub fn enqueue_ready(
        &mut self,
        operation: impl FnOnce() -> Result<(), String> + 'static,
    ) -> Result<u64, String> {
        self.enqueue(operation, || true)
    }

    /// `drainReady` in TS: executes ready publications in admission
    /// order until the head is not ready or the pump closes. The
    /// first operation error is recorded and returned (TS propagates
    /// it out of `drainReady`); later publications wait.
    pub fn drain_ready(&mut self) -> Result<(), String> {
        if self.closed {
            return Ok(());
        }
        loop {
            if self.closed {
                return Ok(());
            }
            let Some(handle) = self.publications.peek(&self.cursor).cloned() else {
                return Ok(());
            };
            if !(handle.lock().unwrap().ready)() {
                return Ok(());
            }
            let id = self.cursor.next;
            self.publications.read(&mut self.cursor);
            self.publications.retire();
            let operation = handle
                .lock()
                .unwrap()
                .operation
                .take()
                .ok_or_else(|| "Remote seat publication was already executed".to_string())?;
            match operation() {
                Ok(()) => self.outcomes.push(RemotePublicationOutcome::Completed(id)),
                Err(error) => {
                    self.outcomes.push(RemotePublicationOutcome::Failed(id, error.clone()));
                    self.drain_error = Some(error.clone());
                    return Err(error);
                }
            }
        }
    }

    /// `close` in TS: retires every pending publication (recorded as
    /// `Retired`), captures a pending drain error as the latched
    /// failure, closes the source, then surfaces the failure.
    /// Idempotent.
    pub fn close(&mut self) -> Result<(), String> {
        if self.closing {
            return self.throw_failure();
        }
        self.closing = true;
        self.closed = true;
        let pending = self.publications.snapshot();
        let first = self.publications.first();
        self.publications.retire_before(self.publications.next());
        for (index, handle) in pending.iter().enumerate() {
            let _ = index;
            handle.lock().unwrap().operation = None;
            self.outcomes.push(RemotePublicationOutcome::Retired(
                first + index as u64,
            ));
        }
        if self.failure.is_none() {
            self.failure = self.drain_error.take();
        }
        if let Err(error) = self.source.close() {
            if self.failure.is_none() && error != REMOTE_PUMP_RETIREMENT_ERROR {
                self.failure = Some(error);
            }
        }
        self.throw_failure()
    }
}

// ---------------------------------------------------------------------------
// Graphical input leg (ApplicationControls.pump seam for the frame loop)
// ---------------------------------------------------------------------------

/// Seat input leg for the graphical frame loop: window events are
/// routed into seat input exactly once per frame, before the
/// presentation leg (TS `controls.pump` in `remote-application.ts`
/// `step` / `prepareRemoteSeatFrames`). SDL/GL stays on the host side;
/// hosts implement this over their input devices.
pub trait GraphicalInputLeg {
    fn pump(&mut self, events: &[WindowEvent], elapsed_milliseconds: f64) -> Result<(), String>;
}

impl<F> GraphicalInputLeg for F
where
    F: FnMut(&[WindowEvent], f64) -> Result<(), String>,
{
    fn pump(&mut self, events: &[WindowEvent], elapsed_milliseconds: f64) -> Result<(), String> {
        (*self)(events, elapsed_milliseconds)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui_legacy::parse_menu_source;
    use quake_contracts::common::{CommandContext, CommandDialect, CommandOrigin};
    use quake_contracts::identity::create_identity_owner;
    use quake_contracts::math::Vec4;
    use quake_contracts::ui::{Rect, SeatPresentationBinding};
    use quake_core::cvars::CvarFlag;

    struct TestWindowHost {
        opened: Vec<WindowRequest>,
        events: Vec<WindowEvent>,
        frames: u64,
        closed: bool,
    }

    impl WindowHost for TestWindowHost {
        fn open(&mut self, request: &WindowRequest) -> Result<(), String> {
            self.opened.push(request.clone());
            Ok(())
        }
        fn poll_events(&mut self) -> Vec<WindowEvent> {
            std::mem::take(&mut self.events)
        }
        fn present(&mut self) -> Result<u64, String> {
            self.frames += 1;
            Ok(self.frames)
        }
        fn resize(&mut self, _width: i64, _height: i64) -> Result<(), String> {
            Ok(())
        }
        fn close(&mut self) {
            self.closed = true;
        }
        fn is_open(&self) -> bool {
            !self.closed
        }
    }

    struct TestFrameSource {
        width: usize,
        height: usize,
        pixels: Vec<u8>,
    }

    impl FrameSource for TestFrameSource {
        fn next_frame(&self) -> Result<(usize, usize, Vec<u8>), String> {
            Ok((self.width, self.height, self.pixels.clone()))
        }
        fn map_name(&self) -> String {
            "e1m1".to_string()
        }
    }

    struct MemLoader {
        bytes: Vec<u8>,
    }

    impl ArtLoader for MemLoader {
        fn load(&self, path: &str) -> Result<Vec<u8>, String> {
            if is_menu_art(path) {
                Ok(self.bytes.clone())
            } else {
                Err(format!("missing artwork {path}"))
            }
        }
    }

    fn blank_frame(width: usize, height: usize, value: u8) -> Vec<u8> {
        vec![value; width * height * 4]
    }

    fn runtime() -> UiRuntime {
        let source = r#"menudef { name "m" fullscreen 1
            itemDef { name "a" text "A" type 1 rect 10 10 100 28 visible 1 action { act a; } }
            itemDef { name "b" text "B" type 1 rect 10 50 100 28 visible 1 action { act b; } }
        }"#;
        UiRuntime::new(parse_menu_source(source).unwrap().menus)
    }

    #[test]
    fn window_slice_validates_and_tracks_quit() {
        let mut host = TestWindowHost {
            opened: Vec::new(),
            events: Vec::new(),
            frames: 0,
            closed: false,
        };
        let mut slice = WindowSlice::open(WindowRequest::default(), &mut host).unwrap();
        assert!(slice.is_open());
        assert_eq!(slice.present(&mut host).unwrap(), 1);
        host.events = vec![
            WindowEvent { kind: "motion".to_string(), code: 0, window_id: 7 },
            WindowEvent { kind: "quit".to_string(), code: 0, window_id: 7 },
            WindowEvent { kind: "quit".to_string(), code: 0, window_id: 99 },
        ];
        let kept = slice.poll(&mut host, 7);
        assert_eq!(kept.len(), 2);
        assert!(slice.quit_requested());
        assert!(WindowRequest { width: 0, ..Default::default() }
            .validate_dimensions()
            .is_err());
        assert!(WindowRequest { width: 16385, ..Default::default() }
            .validate_dimensions()
            .is_err());
        slice.close(&mut host);
        assert!(host.closed);
        assert!(slice.present(&mut host).is_err());
    }

    #[test]
    fn capture_slice_encodes_and_drains_atomically() {
        let dir = std::env::temp_dir().join("quake-app-host-slice-capture-test");
        let _ = std::fs::remove_dir_all(&dir);
        let root = dir.to_string_lossy().into_owned();
        let mut slice = CaptureSlice::new(
            root.clone(),
            default_screenshot_naming(),
            "e1m1".to_string(),
            Some(TestFrameSource {
                width: 4,
                height: 4,
                pixels: blank_frame(4, 4, 12),
            }),
        );
        assert_eq!(slice.next_shot_name(), "shot0000");
        let path = slice.capture_frame(ScreenshotFormat::Tga, 90).unwrap();
        assert!(path.ends_with("shot0000"));
        assert_eq!(slice.pending_writes(), 1);
        let shot = slice.capture_levelshot(None).unwrap();
        assert_eq!((shot.width, shot.height), (128, 128));
        assert_eq!(slice.levelshots(), 1);
        assert_eq!(slice.drain().unwrap(), 1);
        assert!(Path::new(&path).exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn art_slice_decodes_manifest_in_order() {
        let mut slice = ArtSlice::new(MemLoader { bytes: vec![1, 2, 3] });
        assert!(slice.ensure_decoded("assets/ui/title.png").is_ok());
        assert_eq!(slice.decoded_count(), 1);
        assert!(slice.ensure_all_decoded().is_ok());
        assert_eq!(slice.decoded_count(), MENU_ART_MANIFEST.len());
        assert!(slice.ensure_decoded("unknown.png").is_err());
    }

    #[test]
    fn settings_registration_covers_pages_and_root() {
        let seat = create_identity_owner("app-host-slice").seat(0);
        let skin = crate::ui_skin::default_ui_skin("font.ttf".to_string());
        let mut controller = settings_controller(seat, skin, Vec::new());
        let bindings = vec![
            SettingBinding::slider(
                "ui:input:sensitivity",
                "Sensitivity",
                crate::app_ui_settings::SettingCategory::Input,
                Some("Mouse".to_string()),
                0.1,
                20.0,
                0.1,
            ),
            SettingBinding::toggle(
                "ui:video:vsync",
                "VSync",
                crate::app_ui_settings::SettingCategory::Display,
                None,
            ),
        ];
        let ids = register_settings_pages(&mut controller, &bindings).unwrap();
        assert!(ids.contains(&"menu:settings:input:mouse".to_string()));
        assert!(ids.contains(&"menu:settings:display:0".to_string()));
        assert_eq!(ids.last().unwrap(), SETTINGS_ROOT_MENU);
        assert_eq!(controller.active_menu(), None);
        controller.open_menu(SETTINGS_ROOT_MENU).unwrap();
        assert_eq!(controller.active_menu(), Some(SETTINGS_ROOT_MENU));
    }

    #[test]
    fn legacy_host_executes_cvars_and_commands() {
        let mut commands = CommandBuffer::new(1024);
        commands.register("act", Box::new(|_| Ok(())));
        let owner = create_identity_owner("app-host-slice-legacy");
        let context = CommandContext {
            session: owner.session().clone(),
            origin: CommandOrigin::LocalConsole,
            producer: None,
        };
        let mut registry = CvarRegistry::new(CommandDialect::Q3, context);
        registry.register("r_gamma", "1", CvarFlag::Archive.as_u32());
        let mut host = LegacyScriptHost::new(commands, registry);
        let mut rt = runtime();
        rt.open_menu(0);
        rt.activate_focused();
        let report = host.execute_drained(&mut rt);
        assert_eq!(report.executed.len(), 1);
        assert!(report.executed[0].contains("act"));
        // Unknown cvar fails closed, never silently dropped.
        let failed = host.execute_scripts(vec!["set nosuchcvar 1".to_string()]);
        assert_eq!(failed.failed.len(), 1);
        assert_eq!(host.executed_tests().len(), 1);
    }

    #[test]
    fn legacy_draw_emits_filled_menu() {
        let mut rt = runtime();
        rt.open_menu(0);
        let owner = create_identity_owner("app-host-slice-draw");
        let seat = owner.seat(0);
        let client = owner.client(0, 0);
        let rect = Rect { x: 0.0, y: 0.0, width: 640.0, height: 480.0 };
        let context = UiDrawContext {
            binding: SeatPresentationBinding {
                seat,
                client,
                viewport: rect.clone(),
                safe_area: rect,
                hud_scale: 1.0,
                presentation: quake_contracts::content::PresentationSelection {
                    doppler: quake_contracts::content::DopplerSelection::Disabled,
                    environment: quake_contracts::content::EnvironmentSelection::Disabled,
                    assets: String::new(),
                    hud: quake_contracts::content::ProviderReference {
                        provider: "p".to_string(),
                        content: "c".to_string(),
                    },
                    effects: quake_contracts::content::ProviderReference {
                        provider: "p".to_string(),
                        content: "c".to_string(),
                    },
                    audio: quake_contracts::content::ProviderReference {
                        provider: "p".to_string(),
                        content: "c".to_string(),
                    },
                },
            },
            time_milliseconds: 0.0,
        };
        let commands = legacy_draw(
            &rt,
            &context,
            "font.ttf",
            1.0,
            (
                Vec4 { x: 0.0, y: 0.0, z: 0.0, w: 1.0 },
                Vec4 { x: 1.0, y: 1.0, z: 1.0, w: 1.0 },
                Vec4 { x: 0.1, y: 0.1, z: 0.1, w: 1.0 },
            ),
        )
        .unwrap();
        assert!(!commands.is_empty());
        assert!(matches!(commands[0], UiDrawCommand::Fill { .. }));
    }
}
