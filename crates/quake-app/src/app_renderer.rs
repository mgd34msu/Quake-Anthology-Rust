// NEEDS-LIB-REGISTRATION: pub mod app_renderer; in crates/quake-app/src/lib.rs
// SPDX-License-Identifier: GPL-2.0-or-later
//! Native renderer ownership.
//! Port of `src/app/bootstrap/renderer.ts` (`NativeRenderer`,
//! `PreparedRendererRestart`, `RendererDiagnostics`): owns the native
//! surface, image identity, and ordered serial or worker execution —
//! open with aggregated cleanup failure, the `swapInterval`/`gamma` /
//! `synchronize` / `mutateWindow` legs, the full restart state machine
//! (`prepareRestart`/`publish`/`discard`/retirements with parked
//! contexts), diagnostics, `resize`, ordered `swap` capture completion,
//! per-frame `execute` with owner-lifetime validation, CPU
//! `readPixels`, and owned teardown.
//!
//! Substrate notes (TS async/identity shapes the Rust live layer does
//! not carry, following the sibling pattern):
//! - `quake-render` / `quake-platform` are not dependencies of this
//!   crate, so the native `SdlWindow`, `SoftwareRenderer` /
//!   `GlRenderer` / `WorkerRenderer`, `SceneImageRegistry`,
//!   `RenderImageJournal` and `RenderExecutor` sit behind the seam
//!   traits below ([`RendererWindow`], [`NativeBackend`],
//!   [`ImageRegistry`], [`ImageJournal`], [`RendererExecutor`]).
//!   Window and backend dispatch is by [`NativeBackendKind`] (the TS
//!   `instanceof` checks); windows/backends are boxed trait objects.
//! - `WorkerRenderer.withParkedContexts` becomes
//!   [`RendererFactory::with_parked_contexts`]; the host additionally
//!   parks worker contexts inside its own `open_window`
//!   (TS `withParkedContexts(() => SdlWindow.open(...))`).
//! - `FrameCaptures` promises and `AbortSignal` become polled capture
//!   ids ([`FrameCaptures::request`] / [`FrameCaptures::take_result`] /
//!   [`FrameCaptures::cancel`]); the TS `failed` backend callback
//!   becomes [`NativeRenderer::backend_failed`] against the backend's
//!   [`NativeBackend::backend_id`] (the TS guard compares object
//!   identity with the installed backend).
//! - `AggregateError`s become [`RendererFailure::Aggregate`]; TS
//!   renderer-owner identity (`images.owner !== owner`) becomes value
//!   equality on [`RendererResourceOwner`].
//! - `publish()` runs the serial-dispatch redirect
//!   (`replaceBackend` + `set-color` execute) before the field swap
//!   instead of after, so a failure cannot leave a half-installed
//!   candidate; the happy-path order is otherwise identical.

use quake_contracts::math::Vec4;
use quake_contracts::render::{
    ImageLevel, ImageResourceOperation, RenderCommand, RenderFrame, RendererResourceOwner,
};

use crate::app_host_slice::WindowBackend;
use crate::app_options::{ApplicationOptions, ApplicationRenderer};
use crate::renderer_diagnostics::ImageRow;

/// `Native renderer is closed` (TS `writable` / `diagnostics`).
pub const NATIVE_RENDERER_CLOSED: &str = "Native renderer is closed";
/// `Native renderer restart is prepared` (TS `writable`).
pub const RESTART_PREPARED: &str = "Native renderer restart is prepared";
/// `SDL returned an unsupported swap interval` (TS `swapInterval`).
pub const SWAP_INTERVAL_UNSUPPORTED: &str = "SDL returned an unsupported swap interval";
/// `Frame belongs to another renderer lifetime` (TS `execute`).
pub const FRAME_OWNER_MISMATCH: &str = "Frame belongs to another renderer lifetime";
/// `Renderer capture has no pixels` (TS `FrameCaptures.complete`).
pub const CAPTURE_NO_PIXELS: &str = "Renderer capture has no pixels";
/// `Renderer closed before the requested frame was presented` (TS
/// `FrameCaptures.close`).
pub const CAPTURE_CLOSED: &str = "Renderer closed before the requested frame was presented";
/// `Frame capture aborted` (TS `FrameCaptures.request` abort reason
/// fallback).
pub const CAPTURE_ABORTED: &str = "Frame capture aborted";
/// `Prepared renderer drawable dimensions changed` (TS
/// `prepareRestart` candidate check).
pub const DIMENSION_CHANGED: &str = "Prepared renderer drawable dimensions changed";
/// `Renderer closed during restart preparation` (TS `prepareRestart`
/// candidate check).
pub const CLOSED_DURING_RESTART: &str = "Renderer closed during restart preparation";
/// `GL captures must be requested before presentation with
/// captureNextFrame()` (TS `readPixels`).
pub const GL_CAPTURE_ORDER: &str =
    "GL captures must be requested before presentation with captureNextFrame()";
/// `CPU renderer backend is unavailable` (TS `readPixels`).
pub const CPU_BACKEND_UNAVAILABLE: &str = "CPU renderer backend is unavailable";
/// `Worker swaps execute on their owning thread` (TS `swap`).
pub const WORKER_SWAP: &str = "Worker swaps execute on their owning thread";
/// `Renderer image registry belongs to another owner` (TS `open`).
pub const REGISTRY_OWNER: &str = "Renderer image registry belongs to another owner";
/// `Renderer restart is no longer prepared` (TS `publish`).
pub const RESTART_NO_LONGER_PREPARED: &str = "Renderer restart is no longer prepared";
/// `Renderer opening and cleanup failed` (TS `open` aggregate).
pub const OPEN_CLEANUP_FAILED: &str = "Renderer opening and cleanup failed";
/// `Renderer restart preparation and cleanup failed` (TS
/// `prepareRestart` aggregate).
pub const RESTART_CLEANUP_FAILED: &str = "Renderer restart preparation and cleanup failed";
/// `Renderer resource retirement failed` (TS `dispose` aggregate).
pub const RETIREMENT_FAILED: &str = "Renderer resource retirement failed";
/// `Renderer restart publication and restoration failed` (TS
/// `publish` aggregate).
pub const PUBLICATION_FAILED: &str = "Renderer restart publication and restoration failed";
/// `Native renderer cleanup failed` (TS `close` aggregate).
pub const NATIVE_CLEANUP_FAILED: &str = "Native renderer cleanup failed";

/// One failure, or an aggregate of failures (TS `AggregateError`).
/// `message()` exposes the single truthiness the Rust callers match.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RendererFailure {
    /// One failure message (TS `Error`).
    Message(String),
    /// Several failures with the named aggregate message.
    Aggregate {
        /// The aggregate message.
        message: String,
        /// The collected failures, in order.
        failures: Vec<RendererFailure>,
    },
}

impl RendererFailure {
    /// The failure message (the aggregate's when aggregated).
    pub fn message(&self) -> &str {
        match self {
            RendererFailure::Message(message) => message,
            RendererFailure::Aggregate { message, .. } => message,
        }
    }

    /// Whether this is an aggregate of several failures.
    pub fn is_aggregate(&self) -> bool {
        matches!(self, RendererFailure::Aggregate { .. })
    }
}

impl From<String> for RendererFailure {
    fn from(message: String) -> Self {
        RendererFailure::Message(message)
    }
}

impl From<&str> for RendererFailure {
    fn from(message: &str) -> Self {
        RendererFailure::Message(message.to_string())
    }
}

/// Collapse already-collected failures per TS: one failure stays a
/// plain failure, several aggregate under `message`.
fn collect_failures(failures: Vec<RendererFailure>, message: &str) -> Result<(), RendererFailure> {
    match failures.len() {
        0 => Ok(()),
        1 => Err(failures.into_iter().next().expect("checked above")),
        _ => Err(aggregate(failures, message)),
    }
}

/// The non-empty variant of [`collect_failures`]: one failure
/// stays a plain failure, several aggregate under `message`.
fn aggregate(failures: Vec<RendererFailure>, message: &str) -> RendererFailure {
    debug_assert!(!failures.is_empty());
    if failures.len() == 1 {
        failures.into_iter().next().expect("checked above")
    } else {
        RendererFailure::Aggregate {
            message: message.to_string(),
            failures,
        }
    }
}

/// `GlRenderer.driver` in TS (`vendor`/`renderer`/`version`/
/// `shadingLanguage`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GlDriverInfo {
    /// GL vendor string.
    pub vendor: String,
    /// GL renderer string.
    pub renderer: String,
    /// GL version string.
    pub version: String,
    /// GLSL shading-language string.
    pub shading_language: String,
}

/// `Pick<GlRenderer, ...>` capabilities in TS (`maxTextureSize` /
/// `textureUnits` / `colorBits` / `depthBits` / `stereoEnabled`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GlConfig {
    /// `maxTextureSize`.
    pub max_texture_size: i64,
    /// `textureUnits`.
    pub texture_units: i64,
    /// `colorBits`.
    pub color_bits: i64,
    /// `depthBits`.
    pub depth_bits: i64,
    /// `stereoEnabled`.
    pub stereo_enabled: bool,
}

/// `SdlDisplayMode` in TS (window display modes; distinct from the
/// `u32` formatting row `ModeRow` in `renderer_diagnostics`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DisplayMode {
    /// `width`.
    pub width: i64,
    /// `height`.
    pub height: i64,
    /// `colorBits`.
    pub color_bits: i64,
    /// `refreshRate`.
    pub refresh_rate: i64,
}

/// Window size (`{ width, height }` in TS).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WindowSize {
    /// `width`.
    pub width: i64,
    /// `height`.
    pub height: i64,
}

/// Window position (`{ x, y }` in TS).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WindowPosition {
    /// `x`.
    pub x: i64,
    /// `y`.
    pub y: i64,
}

/// Window fullscreen tier (TS `"windowed" | "desktop" | "exclusive"`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WindowFullscreen {
    /// `windowed`.
    Windowed,
    /// `desktop`.
    Desktop,
    /// `exclusive`.
    Exclusive,
}

impl WindowFullscreen {
    /// The TS spelling.
    pub fn as_str(self) -> &'static str {
        match self {
            WindowFullscreen::Windowed => "windowed",
            WindowFullscreen::Desktop => "desktop",
            WindowFullscreen::Exclusive => "exclusive",
        }
    }
}

/// Display mode detail (`SdlWindowPresentation.displayMode` in TS).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DisplayModeDetail {
    /// `format`.
    pub format: i64,
    /// `width`.
    pub width: i64,
    /// `height`.
    pub height: i64,
    /// `refreshRate`.
    pub refresh_rate: i64,
}

/// `SdlWindowPresentation` in TS (the captured window presentation
/// `prepareRestart` re-presents through `publish`).
#[derive(Clone, Debug, PartialEq)]
pub struct WindowPresentation {
    /// `size`.
    pub size: WindowSize,
    /// `position`.
    pub position: WindowPosition,
    /// `displayIndex`.
    pub display_index: i64,
    /// `displayMode`.
    pub display_mode: DisplayModeDetail,
    /// `fullscreen`.
    pub fullscreen: WindowFullscreen,
    /// `visible`.
    pub visible: bool,
    /// `maximized`.
    pub maximized: bool,
    /// `minimized`.
    pub minimized: bool,
    /// `focused`.
    pub focused: bool,
}

/// Window open request (`SdlWindow.open` options subset). Initial open
/// carries no display/position; restart opens carry both from the
/// captured presentation, as in TS.
#[derive(Clone, Debug, PartialEq)]
pub struct WindowOpenRequest {
    /// Window title.
    pub title: String,
    /// Requested native backend.
    pub backend: WindowBackend,
    /// Requested width.
    pub width: i64,
    /// Requested height.
    pub height: i64,
    /// Whether the window starts hidden.
    pub hidden: bool,
    /// Whether the window is resizable.
    pub resizable: bool,
    /// Display, when the presentation carries one.
    pub display_index: Option<i64>,
    /// Position, when the presentation carries one.
    pub position: Option<WindowPosition>,
}

/// Native backend family (TS `instanceof` dispatch across
/// `SoftwareRenderer` / `GlRenderer` / `WorkerRenderer`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeBackendKind {
    /// Software (`cpu`) backend.
    Cpu,
    /// OpenGL (`gl`) backend.
    Gl,
    /// Worker-thread backend.
    Worker,
}

impl NativeBackendKind {
    /// Whether this is the worker-thread backend.
    pub fn is_worker(self) -> bool {
        matches!(self, NativeBackendKind::Worker)
    }
}

/// One renderer image row (`RendererDiagnostics.images` entry;
/// [`ImageRow`] in `renderer_diagnostics`, shared with the journal
/// `describe` and the `imagelist` table).
pub type RendererImageDescription = ImageRow;

/// `RendererDiagnostics` in TS.
#[derive(Clone, Debug, PartialEq)]
pub struct RendererDiagnostics {
    /// `window.backend`.
    pub backend: WindowBackend,
    /// `current.width`.
    pub width: i64,
    /// `current.height`.
    pub height: i64,
    /// `driver` (GL, else `None`).
    pub driver: Option<GlDriverInfo>,
    /// `window.displayModes`, cloned.
    pub display_modes: Vec<DisplayMode>,
    /// `journal.describe()`.
    pub images: Vec<RendererImageDescription>,
}

// ---------------------------------------------------------------------------
// Host seams (native devices `quake-render` / `quake-platform` own)
// ---------------------------------------------------------------------------

/// Native window seam (`SdlWindow` in TS).
pub trait RendererWindow {
    /// `window.backend`.
    fn backend_kind(&self) -> WindowBackend;
    /// `window.width`.
    fn width(&self) -> i64;
    /// `window.height`.
    fn height(&self) -> i64;
    /// `window.drawableSize`.
    fn drawable_size(&self) -> WindowSize;
    /// `window.flags`.
    fn flags(&self) -> i64;
    /// `window.displayModes`.
    fn display_modes(&self) -> Vec<DisplayMode>;
    /// `window.present(pixels)` (CPU texture upload, TS serial leg).
    fn present(&mut self, pixels: &[u8]) -> Result<(), String>;
    /// `window.makeCurrent()`.
    fn make_current(&mut self) -> Result<(), String>;
    /// `window.setVisible(visible)`.
    fn set_visible(&mut self, visible: bool) -> Result<(), String>;
    /// `window.capturePresentation()`.
    fn capture_presentation(&self) -> WindowPresentation;
    /// `window.restorePresentation(presentation)`.
    fn restore_presentation(&mut self, presentation: &WindowPresentation) -> Result<(), String>;
    /// `window.swapInterval`.
    fn swap_interval(&self) -> i64;
    /// `window.setSwapInterval(interval)`.
    fn set_swap_interval(&mut self, interval: i64) -> Result<(), String>;
    /// `window.close()`.
    fn close(&mut self) -> Result<(), String>;
}

/// Native backend seam (`SoftwareRenderer` / `GlRenderer` /
/// `WorkerRenderer` in TS; [`NativeBackendKind`] is the `instanceof`
/// dispatch).
pub trait NativeBackend {
    /// Backend family.
    fn kind(&self) -> NativeBackendKind;
    /// Host-meaningful identity for
    /// [`NativeRenderer::backend_failed`] (TS object identity).
    fn backend_id(&self) -> u64;
    /// `current.width`.
    fn width(&self) -> i64;
    /// `current.height`.
    fn height(&self) -> i64;
    /// `current.setOutputGamma(gamma)`.
    fn set_output_gamma(&mut self, gamma: f64) -> Result<(), String>;
    /// `current.close()`.
    fn close(&mut self) -> Result<(), String>;
    /// `current.applyImageResource(operation)` (worker leg; the
    /// serial leg routes through the executor).
    fn apply_image_resource(&mut self, operation: &ImageResourceOperation) -> Result<(), String>;
    /// `current.synchronize()` (worker only; no-op otherwise).
    fn synchronize(&mut self);
    /// `current.resize(width, height)` (worker leg; `resize()` is a
    /// no-op for GL).
    fn resize(&mut self, width: i64, height: i64) -> Result<(), String>;
    /// `current.finish()` (software leg before capture/present).
    fn finish(&mut self);
    /// `current.present()` (serial GL leg; worker backends present on
    /// their own thread and never receive this call).
    fn present(&mut self) -> Result<(), String>;
    /// Current pixel bytes (`SoftwareRenderer.pixels`,
    /// `GlRenderer.readPixels()`, worker `readPixels().pixels`).
    fn read_pixels(&self) -> Vec<u8>;
    /// `current.driver` (`None` for non-GL).
    fn driver(&self) -> Option<GlDriverInfo>;
    /// `current.glConfig` (`None` for non-GL).
    fn gl_config(&self) -> Option<GlConfig>;
    /// `current.description.swapInterval` (worker leg).
    fn swap_interval(&self) -> i64;
    /// `current.setSwapInterval(interval)` (worker leg).
    fn set_swap_interval(&mut self, interval: i64) -> Result<(), String>;
    /// `current.execute(commands, captures, operations)` (worker
    /// whole-frame batch; serial backends are driven through the
    /// executor instead and must reject this call if it ever
    /// reaches them).
    fn execute(
        &mut self,
        commands: &[RenderCommand],
        captures: &[u64],
        operations: &[ImageResourceOperation],
    ) -> Result<(), String>;
}

/// Image-registry seam (`SceneImageRegistry` in TS).
pub trait ImageRegistry {
    /// `images.owner`.
    fn owner(&self) -> &RendererResourceOwner;
    /// `images.drainPendingOperations()`.
    fn drain_pending_operations(&mut self) -> Vec<ImageResourceOperation>;
    /// `images.invalidateBackend()`.
    fn invalidate_backend(&mut self);
    /// `images.close()`.
    fn close(&mut self) -> Result<(), String>;
}

/// Image-journal seam (`RenderImageJournal` in TS).
pub trait ImageJournal {
    /// `journal.record(operation)`.
    fn record(&mut self, operation: &ImageResourceOperation);
    /// `journal.replay(backend)`.
    fn replay(&mut self, backend: &mut dyn NativeBackend) -> Result<(), String>;
    /// `journal.replay(recording shim)` (serial restart leg: replay
    /// resident images into the new journal).
    fn replay_into(&mut self, journal: &mut dyn ImageJournal) -> Result<(), String>;
    /// `journal.describe()`.
    fn describe(&self) -> Vec<RendererImageDescription>;
    /// `journal.clear()`.
    fn clear(&mut self);
}

/// Serial-dispatch seam (`RenderExecutor` in TS): routes image
/// operations to the journal and commands to the backend.
pub trait RendererExecutor {
    /// `executor.image(operation)`.
    fn image(&mut self, operation: &ImageResourceOperation) -> Result<(), String>;
    /// `executor.execute(command)` (non-`swap-buffers` commands;
    /// `swap-buffers` runs through [`NativeRenderer::execute`]
    /// directly, as TS routes it to `swap(ids)`).
    fn execute(&mut self, command: &RenderCommand) -> Result<(), String>;
    /// `executor.replaceBackend(backend)`.
    fn replace_backend(&mut self, backend: &mut dyn NativeBackend) -> Result<(), String>;
}

/// Native construction seam (window + backend creation and the
/// parked-context wrapper; host-owned).
pub trait RendererFactory {
    /// Open one native window (`SdlWindow.open` in TS). The host
    /// parks worker contexts inside its own open, matching the TS
    /// `withParkedContexts(() => SdlWindow.open(...))` call.
    fn open_window(
        &mut self,
        request: &WindowOpenRequest,
    ) -> Result<Box<dyn RendererWindow>, String>;

    /// Open one native backend (`openBackend` in TS: the worker leg
    /// or the serial CPU/GL leg, including the `setOutputGamma`
    /// close-on-failure leg). The worker leg owns the presentation
    /// callback (`FrameCaptures.complete` plus the CPU
    /// `window.present`); backend failure reaches the renderer
    /// through [`NativeRenderer::backend_failed`].
    fn open_backend(
        &mut self,
        window: &mut dyn RendererWindow,
        owner: &RendererResourceOwner,
        gamma: f64,
        worker: bool,
        images: &mut dyn ImageRegistry,
        journal: &mut dyn ImageJournal,
        captures: &mut FrameCaptures,
    ) -> Result<Box<dyn NativeBackend>, String>;

    /// Open a replacement software backend (`new SoftwareRenderer`
    /// in TS `resize()`).
    fn open_software_backend(
        &mut self,
        width: i64,
        height: i64,
        owner: &RendererResourceOwner,
        gamma: f64,
    ) -> Result<Box<dyn NativeBackend>, String>;

    /// Create a fresh image journal (`new RenderImageJournal` in
    /// TS).
    fn create_journal(&mut self) -> Box<dyn ImageJournal>;

    /// Create the serial executor (`new RenderExecutor` in TS,
    /// constructed once the backend exists).
    fn create_executor(&mut self) -> Box<dyn RendererExecutor>;

    /// `WorkerRenderer.withParkedContexts` in TS (default: run the
    /// operation inline; hosts park worker contexts around it).
    fn with_parked_contexts(
        &mut self,
        operation: &mut dyn FnMut() -> Result<(), RendererFailure>,
    ) -> Result<(), RendererFailure> {
        operation()
    }
}

// ---------------------------------------------------------------------------
// FrameCaptures (TS module-private; the polled promise equivalent)
// ---------------------------------------------------------------------------

/// One settled-or-pending capture (a TS promise).
struct PendingCapture {
    id: u64,
    image: Option<ImageLevel>,
    error: Option<String>,
}

/// The frame-capture queue (`FrameCaptures` in TS, module-private):
/// monotonically numbered capture ids armed for the next swap, with
/// pollable outcomes. `request` arms a capture (the TS `Promise`),
/// `complete` settles armed ids with a copied image, `cancel` settles
/// one id with the abort reason (the TS `abort` listener), and
/// `close`/`fail` settle every outstanding id with the stored
/// failure. Errors thrown synchronously by TS (`complete` without
/// pixels) stay errors here; settled outcomes surface through
/// [`FrameCaptures::take_result`].
pub struct FrameCaptures {
    next_id: u64,
    armed: Vec<u64>,
    failure: Option<String>,
    pending: Vec<PendingCapture>,
}

impl FrameCaptures {
    /// A fresh queue (TS `nextId = 1`, no failures).
    pub fn new() -> Self {
        Self {
            next_id: 1,
            armed: Vec::new(),
            failure: None,
            pending: Vec::new(),
        }
    }

    /// Arm ids for the next swap (`take` in TS: drains and returns
    /// the armed list).
    pub fn take(&mut self) -> Vec<u64> {
        std::mem::take(&mut self.armed)
    }

    /// Settle `ids` with a copy of `image` (`complete` in TS; each
    /// id gets a fresh pixel copy). Ids without a pending entry are
    /// ignored, as TS's optional chain does.
    pub fn complete(&mut self, image: Option<ImageLevel>, ids: &[u64]) -> Result<(), String> {
        if !ids.is_empty() && image.is_none() {
            return Err(CAPTURE_NO_PIXELS.to_string());
        }
        let Some(image) = image else {
            return Ok(());
        };
        for id in ids {
            if let Some(entry) = self.pending.iter_mut().find(|entry| entry.id == *id) {
                if entry.image.is_none() && entry.error.is_none() {
                    entry.image = Some(ImageLevel {
                        width: image.width,
                        height: image.height,
                        pixels: image.pixels.clone(),
                    });
                }
            }
        }
        Ok(())
    }

    /// Arm one capture (`request` in TS): fails immediately when a
    /// previous failure is latched, else arms the id and returns it.
    pub fn request(&mut self) -> Result<u64, String> {
        if let Some(failure) = &self.failure {
            return Err(failure.clone());
        }
        let id = self.next_id;
        self.next_id += 1;
        self.pending.push(PendingCapture {
            id,
            image: None,
            error: None,
        });
        self.armed.push(id);
        Ok(id)
    }

    /// Cancel one armed capture with `reason` (the TS `abort`
    /// listener): disarms it and settles the id with the error.
    pub fn cancel(&mut self, id: u64, reason: &str) {
        if let Some(entry) = self.pending.iter_mut().find(|entry| entry.id == id) {
            if entry.image.is_none() && entry.error.is_none() {
                entry.error = Some(reason.to_string());
            }
        }
        self.armed.retain(|armed| *armed != id);
    }

    /// The settled outcome of `id`, if settled (the TS settled
    /// promise): `Some(Ok(image))` or `Some(Err(reason))`. Unknown
    /// or still-pending ids yield `None`.
    pub fn take_result(&mut self, id: u64) -> Option<Result<ImageLevel, String>> {
        let position = self.pending.iter().position(|entry| entry.id == id)?;
        let entry = &self.pending[position];
        let settled = if let Some(image) = &entry.image {
            Some(Ok(image.clone()))
        } else {
            entry.error.as_ref().map(|error| Err(error.clone()))
        };
        if settled.is_some() {
            self.pending.remove(position);
        }
        settled
    }

    /// Fail every outstanding capture (`close` in TS).
    pub fn close(&mut self) {
        self.fail(CAPTURE_CLOSED.to_string());
    }

    /// Latch `error` (first failure wins, as TS's `??=` does) and
    /// settle every outstanding capture with it (`fail` in TS).
    pub fn fail(&mut self, error: String) {
        let failure = self.failure.get_or_insert(error).clone();
        for entry in &mut self.pending {
            if entry.image.is_none() && entry.error.is_none() {
                entry.error = Some(failure.clone());
            }
        }
        self.armed.clear();
    }
}

impl Default for FrameCaptures {
    fn default() -> Self {
        Self::new()
    }
}

// ---------------------------------------------------------------------------
// NativeRenderer
// ---------------------------------------------------------------------------

/// A prepared but unpublished restart candidate (`pendingRestart` +
/// the `candidate*` locals in TS `prepareRestart`).
struct PendingRestart {
    generation: u64,
    kind: WindowBackend,
    window: Option<Box<dyn RendererWindow>>,
    backend: Option<Box<dyn NativeBackend>>,
    journal: Option<Box<dyn ImageJournal>>,
    presentation: WindowPresentation,
}

/// One retirement entry (`retirements` set in TS).
struct Retirement {
    generation: u64,
    window: Option<Box<dyn RendererWindow>>,
    backend: Option<Box<dyn NativeBackend>>,
    retired: bool,
}

impl Retirement {
    fn empty(generation: u64) -> Self {
        Self {
            generation,
            window: None,
            backend: None,
            retired: true,
        }
    }
}

/// Owns the native surface, image identity, and ordered serial or
/// worker execution (`NativeRenderer` in TS). Native devices sit
/// behind the [`RendererFactory`] seam; this type owns the swap
/// interval, output gamma, clear color, capture queue, and the
/// restart state machine (`preparing` / pending restart /
/// retirements).
pub struct NativeRenderer {
    current_window: Box<dyn RendererWindow>,
    owner: RendererResourceOwner,
    current_backend: Box<dyn NativeBackend>,
    gamma: f64,
    color: Vec4,
    closed: bool,
    preparing: bool,
    pending: Option<PendingRestart>,
    retirements: Vec<Retirement>,
    interval: i32,
    images: Box<dyn ImageRegistry>,
    journal: Box<dyn ImageJournal>,
    executor: Box<dyn RendererExecutor>,
    captures: FrameCaptures,
    next_generation: u64,
}

impl NativeRenderer {
    /// Open the native renderer (`NativeRenderer.open` in TS).
    /// Opens the window, selects the requested swap interval for
    /// GL, opens the backend, and constructs the serial executor.
    /// Open failures aggregate with the backend/window cleanup
    /// attempts (`Renderer opening and cleanup failed`).
    pub fn open(
        factory: &mut dyn RendererFactory,
        options: &ApplicationOptions,
        owner: RendererResourceOwner,
        mut images: Box<dyn ImageRegistry>,
    ) -> Result<Self, RendererFailure> {
        if *images.owner() != owner {
            return Err(RendererFailure::from(REGISTRY_OWNER));
        }
        let backend_request = match options.renderer {
            ApplicationRenderer::Cpu => WindowBackend::Cpu,
            ApplicationRenderer::Gl => WindowBackend::Gl,
        };
        let mut window = factory.open_window(&WindowOpenRequest {
            title: "Quake".to_string(),
            backend: backend_request,
            width: options.width,
            height: options.height,
            hidden: options.hidden,
            resizable: true,
            display_index: None,
            position: None,
        })?;
        let mut journal = factory.create_journal();
        let mut captures = FrameCaptures::new();
        let worker = options.render_worker.unwrap_or(false);
        let mut backend: Option<Box<dyn NativeBackend>> = None;
        let attempt: Result<(), RendererFailure> = (|| {
            if backend_request == WindowBackend::Gl {
                window.set_swap_interval(1)?;
            }
            let opened = factory.open_backend(
                window.as_mut(),
                &owner,
                options.gamma,
                worker,
                &mut *images,
                &mut *journal,
                &mut captures,
            )?;
            backend = Some(opened);
            Ok(())
        })();
        if let Err(error) = attempt {
            let mut failures: Vec<RendererFailure> = vec![error];
            if let Some(mut opened) = backend {
                if let Err(failure) = opened.close() {
                    failures.push(failure.into());
                }
            }
            if let Err(failure) =
                factory.with_parked_contexts(&mut || window.close().map_err(RendererFailure::from))
            {
                failures.push(failure);
            }
            return Err(aggregate(failures, OPEN_CLEANUP_FAILED));
        }
        let backend = backend.expect("opened above");
        let executor = factory.create_executor();
        Ok(NativeRenderer {
            current_window: window,
            owner,
            current_backend: backend,
            gamma: options.gamma,
            color: Vec4 {
                x: 1.0,
                y: 1.0,
                z: 1.0,
                w: 1.0,
            },
            closed: false,
            preparing: false,
            pending: None,
            retirements: Vec::new(),
            interval: 1,
            images,
            journal,
            executor,
            captures,
            next_generation: 1,
        })
    }

    /// The current native window (`window` in TS).
    pub fn window(&self) -> &dyn RendererWindow {
        &*self.current_window
    }

    /// The current native backend (`backend` in TS).
    pub fn backend(&self) -> &dyn NativeBackend {
        &*self.current_backend
    }

    /// Whether the current backend is the worker backend
    /// (`renderWorker` in TS).
    pub fn render_worker(&self) -> bool {
        self.current_backend.kind().is_worker()
    }

    /// `current.driver` (`None` for non-GL, TS `driver`).
    pub fn driver(&self) -> Option<GlDriverInfo> {
        self.current_backend.driver()
    }

    /// `current.glConfig` (`None` for non-GL, TS `glConfig`).
    pub fn gl_config(&self) -> Option<GlConfig> {
        self.current_backend.gl_config()
    }

    /// The effective swap interval (`swapInterval` in TS): the
    /// worker description for worker backends, `0` off GL, else the
    /// window value validated to `-1 | 0 | 1`.
    pub fn swap_interval(&self) -> Result<i32, String> {
        if self.current_backend.kind().is_worker() {
            return validate_swap_interval(self.current_backend.swap_interval());
        }
        if self.current_window.backend_kind() != WindowBackend::Gl {
            return Ok(0);
        }
        validate_swap_interval(self.current_window.swap_interval())
    }

    /// `setSwapInterval` in TS: rejects while closed or preparing,
    /// then delegates to the worker backend or the GL window. The
    /// interval is validated up front here because TS relies on the
    /// `-1 | 0 | 1` static type.
    pub fn set_swap_interval(&mut self, interval: i32) -> Result<(), String> {
        self.writable()?;
        if !matches!(interval, -1..=1) {
            return Err(SWAP_INTERVAL_UNSUPPORTED.to_string());
        }
        if self.current_backend.kind().is_worker() {
            self.current_backend.set_swap_interval(interval as i64)?;
        } else if self.current_window.backend_kind() == WindowBackend::Gl {
            self.current_window.set_swap_interval(interval as i64)?;
        }
        self.interval = interval;
        Ok(())
    }

    /// `mutateWindow` in TS: runs `operation` with parked worker
    /// contexts; rejects while closed or preparing.
    pub fn mutate_window(
        &mut self,
        factory: &mut dyn RendererFactory,
        operation: &mut dyn FnMut() -> Result<(), String>,
    ) -> Result<(), String> {
        self.writable()?;
        factory
            .with_parked_contexts(&mut || operation().map_err(RendererFailure::from))
            .map_err(|failure| failure.message().to_string())
    }

    /// `outputGamma` in TS.
    pub fn output_gamma(&self) -> f64 {
        self.gamma
    }

    /// `synchronize` in TS: only worker backends have a barrier.
    pub fn synchronize(&mut self) {
        if self.current_backend.kind().is_worker() {
            self.current_backend.synchronize();
        }
    }

    /// The resource owner (`owner` in TS).
    pub fn owner(&self) -> &RendererResourceOwner {
        &self.owner
    }

    /// The installed backend's host identity
    /// ([`NativeBackend::backend_id`]).
    pub fn backend_id(&self) -> u64 {
        self.current_backend.backend_id()
    }

    /// Route an asynchronous backend failure (`failed` in TS
    /// `open`/`openBackend`): only the installed backend's failure
    /// latches the capture queue.
    pub fn backend_failed(&mut self, backend_id: u64, error: String) {
        if backend_id == self.current_backend.backend_id() {
            self.captures.fail(error);
        }
    }

    /// The `writable` gate (TS private): mutating operations fail
    /// while closed or while a restart is prepared.
    fn writable(&self) -> Result<(), String> {
        if self.closed {
            return Err(NATIVE_RENDERER_CLOSED.to_string());
        }
        if self.preparing || self.pending.is_some() {
            return Err(RESTART_PREPARED.to_string());
        }
        Ok(())
    }

    /// `image` in TS (private): worker backends apply directly,
    /// serial backends route through the executor.
    fn image(&mut self, operation: &ImageResourceOperation) -> Result<(), String> {
        if self.current_backend.kind().is_worker() {
            self.current_backend.apply_image_resource(operation)
        } else {
            self.executor.image(operation)
        }
    }

    /// The `restoreContext` closure in TS: re-current the current
    /// GL window when it is serial.
    fn restore_context(&mut self) -> Result<(), String> {
        if !self.closed
            && !self.render_worker()
            && self.current_window.backend_kind() == WindowBackend::Gl
        {
            self.current_window.make_current()
        } else {
            Ok(())
        }
    }
}

/// Validate a native swap-interval value to TS `-1 | 0 | 1`.
fn validate_swap_interval(value: i64) -> Result<i32, String> {
    match value {
        -1..=1 => Ok(value as i32),
        _ => Err(SWAP_INTERVAL_UNSUPPORTED.to_string()),
    }
}

impl NativeRenderer {
    /// Prepare a restart (`prepareRestart` in TS): drains pending
    /// image operations, captures the presentation, opens a hidden
    /// candidate window, opens its backend with a fresh journal,
    /// replays the resident images, and checks the drawable size.
    /// `worker` defaults to the current worker selection when
    /// `None`. Failures aggregate with the candidate cleanup
    /// attempts (`Renderer restart preparation and cleanup
    /// failed`).
    pub fn prepare_restart(
        &mut self,
        factory: &mut dyn RendererFactory,
        kind: WindowBackend,
        worker: Option<bool>,
    ) -> Result<PreparedRendererRestart, RendererFailure> {
        self.writable()?;
        self.synchronize();
        let worker = worker.unwrap_or_else(|| self.render_worker());
        for operation in self.images.drain_pending_operations() {
            self.image(&operation)?;
        }
        let presentation = self.current_window.capture_presentation();
        let dimensions = self.current_window.drawable_size();
        if self.current_window.backend_kind() == WindowBackend::Gl {
            self.interval = self.swap_interval()?;
        }
        self.preparing = true;
        let mut new_journal = factory.create_journal();
        let mut candidate_window: Option<Box<dyn RendererWindow>> = None;
        let mut candidate_backend: Option<Box<dyn NativeBackend>> = None;
        let attempt: Result<(), RendererFailure> = (|| {
            let window = factory.open_window(&WindowOpenRequest {
                title: "Quake".to_string(),
                backend: kind,
                width: presentation.size.width,
                height: presentation.size.height,
                hidden: true,
                resizable: (self.current_window.flags() & 0x20) != 0,
                display_index: Some(presentation.display_index),
                position: Some(presentation.position),
            })?;
            candidate_window = Some(window);
            if kind == WindowBackend::Gl {
                candidate_window
                    .as_mut()
                    .expect("opened above")
                    .set_swap_interval(self.interval as i64)?;
            }
            let opened = factory.open_backend(
                candidate_window.as_deref_mut().expect("opened above"),
                &self.owner,
                self.gamma,
                worker,
                self.images.as_mut(),
                &mut *new_journal,
                &mut self.captures,
            )?;
            candidate_backend = Some(opened);
            let backend = candidate_backend.as_mut().expect("opened above");
            self.journal.replay(&mut **backend)?;
            self.images.invalidate_backend();
            if backend.kind() != NativeBackendKind::Worker {
                self.journal.replay_into(&mut *new_journal)?;
            } else {
                backend.execute(&[RenderCommand::SetColor { color: self.color }], &[], &[])?;
                backend.synchronize();
            }
            let window = candidate_window.as_ref().expect("opened above");
            if window.width() != dimensions.width || window.height() != dimensions.height {
                return Err(RendererFailure::from(DIMENSION_CHANGED));
            }
            if self.closed {
                return Err(RendererFailure::from(CLOSED_DURING_RESTART));
            }
            self.restore_context()?;
            Ok(())
        })();
        if let Err(error) = attempt {
            self.preparing = false;
            let mut errors: Vec<RendererFailure> = vec![error];
            if let Some(mut backend) = candidate_backend {
                if let Err(failure) = backend.close() {
                    errors.push(failure.into());
                }
            }
            if let Some(mut window) = candidate_window {
                if let Err(failure) = factory
                    .with_parked_contexts(&mut || window.close().map_err(RendererFailure::from))
                {
                    errors.push(failure);
                }
            }
            if let Err(failure) = self.restore_context() {
                errors.push(failure.into());
            }
            return Err(aggregate(errors, RESTART_CLEANUP_FAILED));
        }
        self.preparing = false;
        let generation = self.next_generation;
        self.next_generation += 1;
        self.pending = Some(PendingRestart {
            generation,
            kind,
            window: candidate_window,
            backend: candidate_backend,
            journal: Some(new_journal),
            presentation: presentation.clone(),
        });
        Ok(PreparedRendererRestart {
            generation,
            kind,
            worker,
            width: presentation.size.width,
            height: presentation.size.height,
            phase: RestartPhase::Prepared,
        })
    }

    /// Dispose one retired window/backend pair (`dispose` in TS):
    /// makes the retired GL window current when serial, closes the
    /// backend and window, and re-currents the current window, all
    /// with parked contexts. Failures aggregate under
    /// `Renderer resource retirement failed`.
    fn dispose_candidate(
        &mut self,
        factory: &mut dyn RendererFactory,
        window: &mut dyn RendererWindow,
        backend: &mut dyn NativeBackend,
    ) -> Result<(), RendererFailure> {
        factory.with_parked_contexts(&mut || {
            let mut errors: Vec<RendererFailure> = Vec::new();
            if window.backend_kind() == WindowBackend::Gl
                && backend.kind() != NativeBackendKind::Worker
            {
                if let Err(failure) = window.make_current() {
                    errors.push(failure.into());
                }
            }
            if let Err(failure) = backend.close() {
                errors.push(failure.into());
            }
            if let Err(failure) = window.close() {
                errors.push(failure.into());
            }
            if let Err(failure) = self.restore_context() {
                errors.push(failure.into());
            }
            collect_failures(errors, RETIREMENT_FAILED)
        })
    }

    /// Discard the pending restart candidate (`pendingRestart`
    /// `discard` in TS, used by the handle and by `close`):
    /// disposes the candidate pair; a dispose failure reinstalls
    /// the pending slot, as TS keeps `pendingRestart` on throw.
    fn dispose_pending(
        &mut self,
        factory: &mut dyn RendererFactory,
    ) -> Result<(), RendererFailure> {
        let mut pending = self.pending.take().expect("checked above");
        let window = pending.window.as_mut().expect("checked above");
        let backend = pending.backend.as_mut().expect("checked above");
        let result = self.dispose_candidate(factory, &mut **window, &mut **backend);
        if result.is_err() {
            self.pending = Some(pending);
        }
        result
    }

    /// Retire one entry by generation (TS `retire` closure):
    /// disposes the retired pair at most once; generation misses
    /// and retired entries are no-ops.
    fn retire_generation(
        &mut self,
        factory: &mut dyn RendererFactory,
        generation: u64,
    ) -> Result<(), RendererFailure> {
        let Some(index) = self
            .retirements
            .iter()
            .position(|entry| entry.generation == generation)
        else {
            return Ok(());
        };
        if self.retirements[index].retired {
            return Ok(());
        }
        let mut entry =
            std::mem::replace(&mut self.retirements[index], Retirement::empty(generation));
        let window = entry.window.as_mut().expect("checked above");
        let backend = entry.backend.as_mut().expect("checked above");
        let result = self.dispose_candidate(factory, &mut **window, &mut **backend);
        match result {
            Ok(()) => {
                self.retirements[index].retired = true;
                Ok(())
            }
            Err(error) => {
                self.retirements[index] = entry;
                Err(error)
            }
        }
    }
}

// ---------------------------------------------------------------------------
// PreparedRendererRestart / RendererRetire
// ---------------------------------------------------------------------------

/// Restart phase (TS `phase` in the `PreparedRendererRestart`
/// literal).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RestartPhase {
    Prepared,
    Published,
    Discarded,
}

/// The prepared restart handle (`PreparedRendererRestart` in TS).
/// The candidate window/backend/journal live in the renderer while
/// prepared; the handle identifies them by generation. TS exposes
/// the candidate `window`/`backend` objects directly; here the
/// handle exposes the candidate backend kind, worker selection, and
/// requested drawable size, and `publish`/`discard` operate on the
/// renderer (which owns the candidate devices).
pub struct PreparedRendererRestart {
    generation: u64,
    kind: WindowBackend,
    worker: bool,
    width: i64,
    height: i64,
    phase: RestartPhase,
}

impl PreparedRendererRestart {
    /// The restart generation identifying this pending restart.
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// The candidate backend (`backend` in TS, kind leg).
    pub fn backend_kind(&self) -> WindowBackend {
        self.kind
    }

    /// Whether the candidate is a worker backend.
    pub fn is_worker(&self) -> bool {
        self.worker
    }

    /// The candidate width (`window.width` in TS).
    pub fn width(&self) -> i64 {
        self.width
    }

    /// The candidate height (`window.height` in TS).
    pub fn height(&self) -> i64 {
        self.height
    }

    /// `published` in TS.
    pub fn is_published(&self) -> bool {
        self.phase == RestartPhase::Published
    }

    /// `publish` in TS: re-present the captured presentation on
    /// the candidate window, hide the previous window, install the
    /// candidate (window/backend/journal), redirect serial dispatch,
    /// restore the clear color, and register the retirement handle.
    /// Publication failures aggregate (`Renderer restart publication
    /// and restoration failed`); a failed publish leaves the
    /// restart prepared, as TS does.
    pub fn publish(
        &mut self,
        renderer: &mut NativeRenderer,
        factory: &mut dyn RendererFactory,
    ) -> Result<RendererRetire, RendererFailure> {
        if self.phase != RestartPhase::Prepared
            || renderer.pending.as_ref().map(|pending| pending.generation) != Some(self.generation)
            || renderer.closed
        {
            return Err(RendererFailure::from(RESTART_NO_LONGER_PREPARED));
        }
        let presentation = renderer
            .pending
            .as_ref()
            .expect("checked above")
            .presentation
            .clone();
        let candidate_kind = renderer.pending.as_ref().expect("checked above").kind;
        let candidate_worker = renderer
            .pending
            .as_ref()
            .expect("checked above")
            .backend
            .as_ref()
            .expect("checked above")
            .kind()
            .is_worker();
        let attempt: Result<(), RendererFailure> = factory.with_parked_contexts(&mut || {
            let pending = renderer.pending.as_mut().expect("checked above");
            let window = pending.window.as_mut().expect("checked above");
            window.restore_presentation(&presentation)?;
            if candidate_kind == WindowBackend::Gl && !candidate_worker {
                window.make_current()?;
            }
            renderer.current_window.set_visible(false)?;
            Ok(())
        });
        if let Err(error) = attempt {
            let mut errors: Vec<RendererFailure> = vec![error];
            let set_visible = {
                let pending = renderer.pending.as_mut().expect("checked above");
                let window = pending.window.as_mut().expect("checked above");
                window.set_visible(false)
            };
            if let Err(failure) = set_visible {
                errors.push(failure.into());
            }
            if let Err(failure) = factory.with_parked_contexts(&mut || {
                renderer
                    .current_window
                    .restore_presentation(&presentation)
                    .map_err(RendererFailure::from)
            }) {
                errors.push(failure);
            }
            if let Err(failure) = renderer.restore_context() {
                errors.push(failure.into());
            }
            return Err(aggregate(errors, PUBLICATION_FAILED));
        }
        // Redirect serial dispatch and restore the clear color on
        // the candidate before installing it, so a failure cannot
        // leave a half-installed candidate (see module docs).
        {
            let pending = renderer.pending.as_mut().expect("checked above");
            let backend = pending.backend.as_mut().expect("checked above");
            renderer.executor.replace_backend(&mut **backend)?;
            renderer.executor.execute(&RenderCommand::SetColor {
                color: renderer.color,
            })?;
        }
        let mut pending = renderer.pending.take().expect("checked above");
        let candidate_window = pending.window.take().expect("checked above");
        let candidate_backend = pending.backend.take().expect("checked above");
        let candidate_journal = pending.journal.take().expect("checked above");
        let previous_window = std::mem::replace(&mut renderer.current_window, candidate_window);
        let previous_backend = std::mem::replace(&mut renderer.current_backend, candidate_backend);
        renderer.journal = candidate_journal;
        self.phase = RestartPhase::Published;
        let generation = self.generation;
        renderer.retirements.push(Retirement {
            generation,
            window: Some(previous_window),
            backend: Some(previous_backend),
            retired: false,
        });
        Ok(RendererRetire { generation })
    }

    /// `discard` in TS: disposes the candidate pair and clears the
    /// pending slot. A no-op once published or discarded; a dispose
    /// failure keeps the restart prepared, as TS does.
    pub fn discard(
        &mut self,
        renderer: &mut NativeRenderer,
        factory: &mut dyn RendererFactory,
    ) -> Result<(), RendererFailure> {
        if self.phase != RestartPhase::Prepared {
            return Ok(());
        }
        renderer.dispose_pending(factory)?;
        renderer.pending.take();
        self.phase = RestartPhase::Discarded;
        Ok(())
    }
}

/// Retirement handle from `PreparedRendererRestart::publish` (the TS
/// `retire` closure): idempotent, and `NativeRenderer::close`
/// retires every still-pending entry.
pub struct RendererRetire {
    generation: u64,
}

impl RendererRetire {
    /// `retire` in TS: dispose the retired window/backend pair at
    /// most once.
    pub fn retire(
        &mut self,
        renderer: &mut NativeRenderer,
        factory: &mut dyn RendererFactory,
    ) -> Result<(), RendererFailure> {
        renderer.retire_generation(factory, self.generation)
    }
}

// ---------------------------------------------------------------------------
// Frame execution / diagnostics / teardown
// ---------------------------------------------------------------------------

impl NativeRenderer {
    /// `diagnostics` in TS: synchronizes, then snapshots the
    /// backend, dimensions, driver, display modes, and journal.
    pub fn diagnostics(&mut self) -> Result<RendererDiagnostics, String> {
        if self.closed {
            return Err(NATIVE_RENDERER_CLOSED.to_string());
        }
        self.synchronize();
        Ok(RendererDiagnostics {
            backend: self.current_window.backend_kind(),
            width: self.current_backend.width(),
            height: self.current_backend.height(),
            driver: self.current_backend.driver(),
            display_modes: self.current_window.display_modes(),
            images: self.journal.describe(),
        })
    }

    /// `setOutputGamma` in TS: applied to the current backend;
    /// the retained value updates only on success.
    pub fn set_output_gamma(&mut self, gamma: f64) -> Result<(), String> {
        self.writable()?;
        self.current_backend.set_output_gamma(gamma)?;
        self.gamma = gamma;
        Ok(())
    }

    /// `resize` in TS (private): GL never resizes; worker backends
    /// resize in place; serial CPU backends are replaced at the
    /// current drawable size with the journal replayed and the
    /// registry invalidated.
    fn resize(&mut self, factory: &mut dyn RendererFactory) -> Result<(), String> {
        if self.current_backend.kind() == NativeBackendKind::Gl {
            return Ok(());
        }
        let drawable = self.current_window.drawable_size();
        if self.current_backend.kind().is_worker() {
            self.current_backend
                .resize(drawable.width, drawable.height)?;
            return Ok(());
        }
        if drawable.width == self.current_backend.width()
            && drawable.height == self.current_backend.height()
        {
            return Ok(());
        }
        let mut replacement = factory.open_software_backend(
            drawable.width,
            drawable.height,
            &self.owner,
            self.gamma,
        )?;
        replacement.set_output_gamma(self.gamma)?;
        if let Err(error) = self.journal.replay(&mut *replacement) {
            let _ = replacement.close();
            return Err(error);
        }
        self.images.invalidate_backend();
        self.current_backend.close()?;
        let previous = std::mem::replace(&mut self.current_backend, replacement);
        drop(previous);
        self.executor.replace_backend(&mut *self.current_backend)?;
        Ok(())
    }

    /// `swap` in TS (private): finishes the software frame, settles
    /// armed captures with the current pixels, then presents
    /// (CPU texture or GL blit).
    fn swap(&mut self, ids: &[u64]) -> Result<(), String> {
        if self.current_backend.kind().is_worker() {
            return Err(WORKER_SWAP.to_string());
        }
        if self.current_backend.kind() == NativeBackendKind::Cpu {
            self.current_backend.finish();
        }
        if !ids.is_empty() {
            let image = ImageLevel {
                width: self.current_backend.width() as i32,
                height: self.current_backend.height() as i32,
                pixels: self.current_backend.read_pixels(),
            };
            self.captures.complete(Some(image), ids)?;
        }
        if self.current_backend.kind() == NativeBackendKind::Cpu {
            let pixels = self.current_backend.read_pixels();
            self.current_window.present(&pixels)?;
        } else {
            self.current_backend.present()?;
        }
        Ok(())
    }

    /// `execute` in TS: validates the owner lifetime, resizes, then
    /// either batches through the worker backend (arming captures
    /// only when the frame swaps) or dispatches serially through
    /// the executor and applies pending image operations.
    pub fn execute(
        &mut self,
        factory: &mut dyn RendererFactory,
        frame: &RenderFrame,
    ) -> Result<(), String> {
        self.writable()?;
        if frame.owner.identity != self.owner.identity
            || frame.owner.session != self.owner.session
            || frame.owner.generation != self.owner.generation
        {
            return Err(FRAME_OWNER_MISMATCH.to_string());
        }
        self.resize(factory)?;
        if self.current_backend.kind().is_worker() {
            let captures = if frame
                .commands
                .iter()
                .any(|command| matches!(command, RenderCommand::SwapBuffers))
            {
                self.captures.take()
            } else {
                Vec::new()
            };
            let operations = self.images.drain_pending_operations();
            self.current_backend
                .execute(&frame.commands, &captures, &operations)?;
            for command in &frame.commands {
                if let RenderCommand::SetColor { color } = command {
                    self.color = *color;
                }
            }
        } else {
            for command in &frame.commands {
                match command {
                    RenderCommand::SetColor { color } => {
                        self.color = *color;
                        self.executor.execute(command)?;
                    }
                    RenderCommand::SwapBuffers => {
                        let ids = self.captures.take();
                        self.swap(&ids)?;
                    }
                    command => {
                        self.executor.execute(command)?;
                    }
                }
            }
            for operation in self.images.drain_pending_operations() {
                self.image(&operation)?;
            }
        }
        Ok(())
    }

    /// `readPixels` in TS: CPU-only synchronous capture (GL rows
    /// require [`NativeRenderer::capture_next_frame`]).
    pub fn read_pixels(&mut self) -> Result<Vec<u8>, String> {
        if self.current_window.backend_kind() != WindowBackend::Cpu {
            return Err(GL_CAPTURE_ORDER.to_string());
        }
        if self.current_backend.kind().is_worker() {
            return Ok(self.current_backend.read_pixels());
        }
        if self.current_backend.kind() != NativeBackendKind::Cpu {
            return Err(CPU_BACKEND_UNAVAILABLE.to_string());
        }
        self.current_backend.finish();
        Ok(self.current_backend.read_pixels())
    }

    /// `captureNextFrame` in TS: arms one capture; poll
    /// [`NativeRenderer::take_capture_result`] for the settled
    /// image. Fails while closed and once the queue latched a
    /// failure.
    pub fn capture_next_frame(&mut self) -> Result<u64, String> {
        if self.closed {
            return Err(NATIVE_RENDERER_CLOSED.to_string());
        }
        self.captures.request()
    }

    /// The settled outcome of one [`NativeRenderer::capture_next_frame`]
    /// arm (the TS settled promise), or `None` while pending.
    pub fn take_capture_result(&mut self, id: u64) -> Option<Result<ImageLevel, String>> {
        self.captures.take_result(id)
    }

    /// Cancel one armed capture with `reason` (the TS `AbortSignal`
    /// leg of `captureNextFrame`).
    pub fn abort_capture(&mut self, id: u64, reason: &str) {
        self.captures.cancel(id, reason);
    }

    /// `close` in TS: discards any pending restart, fails
    /// outstanding captures, re-currents and closes the backend,
    /// closes the registry, clears the journal, closes the window
    /// with parked contexts, and retires every retired pair.
    /// Failures aggregate under `Native renderer cleanup failed`.
    /// Idempotent.
    pub fn close(&mut self, factory: &mut dyn RendererFactory) -> Result<(), RendererFailure> {
        if self.closed {
            return Ok(());
        }
        self.closed = true;
        let mut errors: Vec<RendererFailure> = Vec::new();
        if self.pending.is_some() {
            if let Err(error) = self.dispose_pending(factory) {
                errors.push(error);
            }
        }
        self.captures.close();
        if self.current_window.backend_kind() == WindowBackend::Gl
            && self.current_backend.kind() != NativeBackendKind::Worker
        {
            if let Err(error) = self.current_window.make_current() {
                errors.push(error.into());
            }
        }
        if let Err(error) = self.current_backend.close() {
            errors.push(error.into());
        }
        let images_closed = (|| -> Result<(), String> {
            self.images.close()?;
            let _ = self.images.drain_pending_operations();
            Ok(())
        })();
        if let Err(error) = images_closed {
            errors.push(error.into());
        }
        self.journal.clear();
        if let Err(error) = factory.with_parked_contexts(&mut || {
            self.current_window.close().map_err(RendererFailure::from)
        }) {
            errors.push(error);
        }
        let generations: Vec<u64> = self
            .retirements
            .iter()
            .map(|entry| entry.generation)
            .collect();
        for generation in generations {
            if let Err(error) = self.retire_generation(factory, generation) {
                errors.push(error);
            }
        }
        collect_failures(errors, NATIVE_CLEANUP_FAILED)
    }
}
