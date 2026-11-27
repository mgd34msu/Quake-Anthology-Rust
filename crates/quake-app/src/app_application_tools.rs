// NEEDS-LIB-REGISTRATION: pub mod app_application_tools; in crates/quake-app/src/lib.rs
// SPDX-License-Identifier: GPL-2.0-or-later
//! Application tools.
//! Port of `src/app/bootstrap/application-tools.ts`
//! (`ApplicationTools`): one shared timer plus spline-camera,
//! diagnostic, runtime-diagnostic and renderer-diagnostic commands
//! bound on the active authority and input buffers, with
//! drain/apply/frame-time/measure/close following world
//! publication.
//!
//! Live wiring: [`ApplicationTools::bind`] registers, per buffer
//! and in TS order, the camera group (host seam
//! [`ApplicationCameraHost`]; this crate does not depend on
//! `quake-render`), `timers`/`timerstamp` and the runtime group
//! via [`crate::app_hosts_a`], and the six renderer commands
//! formatted by [`crate::renderer_diagnostics`]. Registration is
//! all-or-nothing per buffer: duplicates error with the TS
//! messages and partial groups roll back in reverse order.
//!
//! Seams where Rust differs from TS: command handlers are
//! `'static`, so the timer and services are shared handles
//! (`Arc<Mutex<OmniTimer>>`, `Arc<dyn ApplicationToolServices>`)
//! queried at dispatch like the TS closures; `CommandInvocation`
//! carries no `source`, so renderer output prints without a
//! source and `resources` takes none; TS release closures capture
//! their buffer, while Rust bindings key buffers by address, so a
//! buffer that vanishes from `bind` is forgotten and its stale
//! names are removed if it is ever bound again (callers that keep
//! using a dropped buffer must pass it to
//! [`ApplicationTools::before_world_change`] first); the TS
//! promise queue becomes deferred synchronous operations run by
//! [`ApplicationTools::drain`].

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use quake_content::mount_gate::MountedContent;
use quake_contracts::common::CommandContext;
use quake_contracts::render::SceneCamera;
use quake_core::command_buffer::{CommandBuffer, CommandHandler, CommandInvocation};
use quake_core::cvars::CvarRegistry;
use quake_core::omnitimer::OmniTimer;
use quake_core::settings_store::ConfigStore;

pub use crate::app_hosts_a::FrameDiagnostic;
pub use crate::renderer_diagnostics::{GfxInfo, ImageRow, ModeRow, ModelRow, ShaderRow, SkinRow};

/// TS `OmniTimer` default stamp capacity.
pub const DEFAULT_STAMP_CAPACITY: usize = 4096;

/// `timers` + `timerstamp` (`registerDiagnosticTools` in TS).
pub const DIAGNOSTIC_TOOL_COMMANDS: &[&str] = &["timers", "timerstamp"];

/// Runtime group (`registerRuntimeDiagnostics` in TS).
pub const RUNTIME_DIAGNOSTIC_COMMANDS: &[&str] = &[
    "meminfo",
    "path",
    "dir",
    "touchFile",
    "resourceinfo",
    "frameinfo",
];

/// Renderer group documentation (`registerRendererDiagnostics`
/// summaries/usages, in registration order). Rust
/// `CommandBuffer::register_engine` has no documentation slot, so
/// hosts surface help from this table.
pub const RENDERER_DIAGNOSTIC_DOCS: &[(&str, &str, &str)] = &[
    (
        "imagelist",
        "List actual resident renderer images.",
        "imagelist",
    ),
    (
        "shaderlist",
        "List registered shaders, optionally in source sorted order.",
        "shaderlist [sorted]",
    ),
    (
        "modellist",
        "List model handles registered by the invoking source client.",
        "modellist",
    ),
    (
        "skinlist",
        "List source skin handles and their registered surface shaders.",
        "skinlist",
    ),
    (
        "modelist",
        "List display modes returned by the active video device.",
        "modelist",
    ),
    (
        "gfxinfo",
        "Report the actual backend, drawable size and GL driver when present.",
        "gfxinfo",
    ),
];

/// `RendererDiagnostics` snapshot the renderer commands query at
/// dispatch (`renderer()` in TS; errors when no renderer is
/// active, e.g. `Renderer is not active`).
#[derive(Clone, Debug, PartialEq)]
pub struct ToolRendererDiagnostics {
    pub gfx: GfxInfo,
    pub images: Vec<ImageRow>,
    pub display_modes: Vec<ModeRow>,
}

/// Source-client registries (`resources(source)` in TS minus the
/// source; `None` makes `modellist`/`skinlist` error like TS).
#[derive(Clone, Debug, PartialEq)]
pub struct ToolRendererResources {
    pub models: Vec<ModelRow>,
    pub skins: Vec<SkinRow>,
}

/// Service seam (`ApplicationToolServices` in TS). Handlers clone
/// the `Arc` and call these at dispatch, so implementations must
/// read live owners rather than snapshots taken at bind time.
pub trait ApplicationToolServices: Send + Sync {
    /// Active mount owner (`mounts()` in TS).
    fn mounts(&self) -> Arc<Mutex<MountedContent>>;
    /// Writable output root for camera files (`outputRoot()`).
    fn output_root(&self) -> String;
    /// Application clock (`milliseconds()`).
    fn milliseconds(&self) -> f64;
    /// Source cvars when published (`cvars()`).
    fn cvars(&self) -> Option<Arc<Mutex<CvarRegistry>>>;
    /// Frame snapshot cell read by `frameinfo` (`frame()`; the
    /// host refreshes the cell per frame).
    fn frame_cell(&self) -> Arc<Mutex<FrameDiagnostic>>;
    /// Renderer snapshot (`renderer()`); errors when inactive.
    fn renderer(&self) -> Result<ToolRendererDiagnostics, String>;
    /// Registered shaders (`shaders(sorted)`); errors when inactive.
    fn shaders(&self, sorted: bool) -> Result<Vec<ShaderRow>, String>;
    /// Source-client model/skin registries (`resources(source)`).
    fn resources(&self) -> Option<ToolRendererResources>;
    /// Console output (`print(text, source?)`).
    fn print(&self, text: &str, source: Option<CommandContext>);
}

/// Spline-camera seam: the `ApplicationSplineCamera` surface
/// `ApplicationTools` binds and drives. The host wires
/// `quake-render`'s camera (or a test double) to it, feeding its
/// file services from [`CameraFileAccess`].
pub trait ApplicationCameraHost {
    /// Register camera commands on one buffer; returns names
    /// (`register` in TS). Must error without a partial group
    /// left behind that [`ApplicationCameraHost::unregister_from`]
    /// cannot remove, and be idempotent per buffer.
    fn register_on(&mut self, buffer: &mut CommandBuffer) -> Result<Vec<String>, String>;
    /// Remove whatever this host registered on the buffer
    /// (the TS release closure). Idempotent.
    fn unregister_from(&mut self, buffer: &mut CommandBuffer);
    /// Per-frame override (`apply` in TS); `milliseconds` is the
    /// tools clock, matching the TS default argument.
    fn apply(&mut self, camera: &SceneCamera, _milliseconds: f64) -> Result<SceneCamera, String> {
        Ok(camera.clone())
    }
    /// Drain pending loads (`drain` in TS).
    fn drain(&mut self) -> Result<(), String> {
        Ok(())
    }
    /// Drop the definition and stop playback (`reset` in TS).
    fn reset(&mut self);
    /// Stop playback and drop the definition (`close` in TS;
    /// bindings are already released by then).
    fn close(&mut self);
}

/// Clock for the shared timer (wall-clock milliseconds).
pub fn tools_wall_clock() -> impl Fn() -> f64 {
    let start = Instant::now();
    move || start.elapsed().as_secs_f64() * 1000.0
}

/// Shared timer over the wall clock with the TS stamp capacity,
/// for [`ApplicationTools::new`].
pub fn default_timer() -> OmniTimer<impl Fn() -> f64> {
    OmniTimer::new(tools_wall_clock(), DEFAULT_STAMP_CAPACITY)
}

/// Camera `read` from the TS constructor: saved text under the
/// output root wins, else the mounted file decoded as text
/// (lossy, like `TextDecoder`).
pub fn camera_read_text(
    services: &dyn ApplicationToolServices,
    path: &str,
) -> Result<Option<String>, String> {
    let saved = ConfigStore::new(services.output_root()).load_text(path);
    if let Some(saved) = saved {
        return Ok(Some(saved));
    }
    let mounts = services.mounts();
    let mut mounts = mounts.lock().unwrap();
    match mounts.open(path)? {
        Some(file) => Ok(Some(String::from_utf8_lossy(&file.bytes).into_owned())),
        None => Ok(None),
    }
}

/// Camera `write` from the TS constructor (`ConfigStore.dump`
/// under the output root).
pub fn camera_write_text(
    services: &dyn ApplicationToolServices,
    path: &str,
    text: &str,
) -> Result<(), String> {
    ConfigStore::new(services.output_root())
        .dump_text(path, text)
        .map_err(|error| error.to_string())
}

/// The camera file/clock/print services the TS constructor wires
/// into `ApplicationSplineCamera`, over the shared tool services.
/// Signatures match `quake-render`'s `ApplicationCameraServices`
/// so the host adapter forwards each call in one line.
pub struct CameraFileAccess {
    services: Arc<dyn ApplicationToolServices>,
}

impl CameraFileAccess {
    pub fn new(services: Arc<dyn ApplicationToolServices>) -> Self {
        Self { services }
    }

    pub fn read_text(&mut self, path: &str) -> Result<Option<String>, String> {
        camera_read_text(self.services.as_ref(), path)
    }

    pub fn write_text(&mut self, path: &str, text: &str) -> Result<(), String> {
        camera_write_text(self.services.as_ref(), path, text)
    }

    pub fn milliseconds(&self) -> f64 {
        self.services.milliseconds()
    }

    pub fn print(&mut self, text: &str) {
        self.services.print(text, None);
    }
}

/// One deferred diagnostic operation (TS `queue` promises).
type PendingOperation = Box<dyn FnOnce() -> Result<(), String> + Send>;

/// Names this tools instance registered on one buffer, camera
/// excluded (the camera host releases its own group).
struct Binding {
    key: usize,
    names: Vec<String>,
}

fn buffer_key(buffer: &CommandBuffer) -> usize {
    buffer as *const CommandBuffer as usize
}

fn unregister_reverse(buffer: &mut CommandBuffer, names: &[String]) {
    for name in names.iter().rev() {
        buffer.unregister(name);
    }
}

/// Shared by the active authority and input buffers; callbacks
/// follow world publication (`ApplicationTools` in TS).
pub struct ApplicationTools<C: Fn() -> f64 + 'static, K: ApplicationCameraHost> {
    pub timer: Arc<Mutex<OmniTimer<C>>>,
    camera: K,
    services: Arc<dyn ApplicationToolServices>,
    bindings: Vec<Binding>,
    pending: Vec<PendingOperation>,
    runtime_queue: Arc<Mutex<Vec<String>>>,
    released: HashMap<usize, Vec<String>>,
}

impl<C: Fn() -> f64 + 'static, K: ApplicationCameraHost> ApplicationTools<C, K> {
    /// TS constructs the camera here from `commands` + services;
    /// the Rust host constructs it first (it owns the
    /// `quake-render` dependency) and passes it in with the
    /// shared timer (`new OmniTimer()` in TS; see
    /// [`default_timer`]).
    pub fn new(camera: K, services: Arc<dyn ApplicationToolServices>, timer: OmniTimer<C>) -> Self {
        Self {
            timer: Arc::new(Mutex::new(timer)),
            camera,
            services,
            bindings: Vec::new(),
            pending: Vec::new(),
            runtime_queue: Arc::new(Mutex::new(Vec::new())),
            released: HashMap::new(),
        }
    }

    pub fn camera(&self) -> &K {
        &self.camera
    }

    pub fn camera_mut(&mut self) -> &mut K {
        &mut self.camera
    }

    pub fn services(&self) -> &Arc<dyn ApplicationToolServices> {
        &self.services
    }

    pub fn pending_count(&self) -> usize {
        self.pending.len()
    }

    /// Queue one diagnostic operation (TS `queue`): failures
    /// print `Diagnostic: <message>` when [`Self::drain`] runs it.
    pub fn queue(&mut self, operation: impl FnOnce() -> Result<(), String> + Send + 'static) {
        self.pending.push(Box::new(operation));
    }

    /// Queue an already-computed result through the same
    /// error-printing path as [`Self::queue`].
    pub fn queue_result(&mut self, operation: Result<(), String>) {
        self.queue(move || operation);
    }

    /// Bind camera + diagnostic + runtime + renderer commands on
    /// each buffer (`bind` in TS): absent owners are forgotten
    /// (their stale names are removed if the buffer is bound
    /// again), new owners register in TS group order with
    /// reverse rollback on error. The diagnostic and runtime
    /// groups reuse [`crate::app_hosts_a`], including its known
    /// output deviations from `diagnostic-tools.ts`.
    pub fn bind(&mut self, buffers: &mut [&mut CommandBuffer]) -> Result<(), String> {
        let mut current_keys: Vec<usize> = Vec::new();
        for buffer in buffers.iter() {
            let key = buffer_key(buffer);
            if !current_keys.contains(&key) {
                current_keys.push(key);
            }
        }
        let mut kept: Vec<Binding> = Vec::new();
        for binding in std::mem::take(&mut self.bindings) {
            if current_keys.contains(&binding.key) {
                kept.push(binding);
            } else {
                self.released.insert(binding.key, binding.names);
            }
        }
        self.bindings = kept;
        for buffer in buffers.iter_mut() {
            let buffer: &mut CommandBuffer = buffer;
            let key = buffer_key(buffer);
            if self.bindings.iter().any(|binding| binding.key == key) {
                continue;
            }
            if let Some(stale) = self.released.remove(&key) {
                unregister_reverse(buffer, &stale);
                self.camera.unregister_from(buffer);
            }
            let binding = self.bind_one(buffer, key)?;
            self.bindings.push(binding);
        }
        Ok(())
    }

    fn bind_one(&mut self, buffer: &mut CommandBuffer, key: usize) -> Result<Binding, String> {
        if let Err(error) = self.camera.register_on(buffer) {
            self.camera.unregister_from(buffer);
            return Err(error);
        }
        let mut names: Vec<String> = Vec::new();
        if let Err(error) = self.register_tool_groups(buffer, &mut names) {
            unregister_reverse(buffer, &names);
            self.camera.unregister_from(buffer);
            return Err(error);
        }
        Ok(Binding { key, names })
    }

    fn register_tool_groups(
        &mut self,
        buffer: &mut CommandBuffer,
        names: &mut Vec<String>,
    ) -> Result<(), String> {
        check_free(
            buffer,
            DIAGNOSTIC_TOOL_COMMANDS,
            "Diagnostic command already registered",
        )?;
        let print_services = Arc::clone(&self.services);
        let registration = crate::app_hosts_a::register_diagnostic_tools(
            buffer,
            Arc::clone(&self.timer),
            move |text: String| print_services.print(&text, None),
        );
        names.extend(registration.names);
        check_free(
            buffer,
            RUNTIME_DIAGNOSTIC_COMMANDS,
            "Diagnostic command already registered",
        )?;
        let print_services = Arc::clone(&self.services);
        let registration = crate::app_hosts_a::register_runtime_diagnostics(
            buffer,
            self.services.mounts(),
            self.services.frame_cell(),
            Arc::clone(&self.runtime_queue),
            move |text: String| print_services.print(&text, None),
        );
        names.extend(registration.names);
        let renderer_names = register_renderer_diagnostics(buffer, Arc::clone(&self.services))?;
        names.extend(renderer_names);
        Ok(())
    }

    /// `drain` in TS: camera loads first, then queued diagnostics
    /// (failures print, never propagate). A camera drain error
    /// propagates and leaves the queue untouched, like the first
    /// `await` rejecting.
    pub fn drain(&mut self) -> Result<(), String> {
        self.camera.drain()?;
        for operation in std::mem::take(&mut self.pending) {
            if let Err(error) = operation() {
                self.services.print(&diagnostic_print(&error), None);
            }
        }
        self.runtime_queue.lock().unwrap().clear();
        Ok(())
    }

    /// `beforeWorldChange` in TS: reset the camera and release
    /// every binding (reverse registration order, camera last).
    /// Buffers not passed here keep their names until rebound.
    pub fn before_world_change(&mut self, buffers: &mut [&mut CommandBuffer]) {
        self.camera.reset();
        for binding in std::mem::take(&mut self.bindings) {
            let mut released_buffer = false;
            for buffer in buffers.iter_mut() {
                let buffer: &mut CommandBuffer = buffer;
                if buffer_key(buffer) == binding.key {
                    unregister_reverse(buffer, &binding.names);
                    self.camera.unregister_from(buffer);
                    released_buffer = true;
                    break;
                }
            }
            if !released_buffer {
                self.released.insert(binding.key, binding.names);
            }
        }
    }

    /// `applyCamera` in TS.
    pub fn apply_camera(&mut self, camera: &SceneCamera) -> Result<SceneCamera, String> {
        let milliseconds = self.services.milliseconds();
        self.camera.apply(camera, milliseconds)
    }

    /// `frameTime` in TS: the avidemo capture clock from cvars.
    pub fn frame_time(&self, milliseconds: f64, active: bool) -> Result<(f64, bool), String> {
        let (fps, timescale, force) = match self.services.cvars() {
            Some(registry) => {
                let guard = registry.lock().unwrap();
                (
                    guard.variable_value("cl_avidemo") as f64,
                    guard
                        .find("timescale")
                        .map(|found| found.numeric_value as f64)
                        .unwrap_or(1.0),
                    guard.variable_value("cl_forceavidemo") != 0.0,
                )
            }
            None => (0.0, 1.0, false),
        };
        crate::app_hosts_a::source_capture_frame(milliseconds, fps, timescale, active, force)
    }

    /// `measureAsync` in TS (synchronous port): time the
    /// operation on the shared timer when it is enabled, popping
    /// even when the operation panics (TS `finally`). The lock is
    /// released while the operation runs so it may nest scopes.
    pub fn measure<T>(&self, name: &str, operation: impl FnOnce() -> T) -> T {
        if !self.timer.lock().unwrap().enabled() {
            return operation();
        }
        self.timer.lock().unwrap().push(name);
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(operation));
        self.timer.lock().unwrap().pop();
        match outcome {
            Ok(value) => value,
            Err(payload) => std::panic::resume_unwind(payload),
        }
    }

    /// `close` in TS.
    pub fn close(&mut self, buffers: &mut [&mut CommandBuffer]) -> Result<(), String> {
        self.before_world_change(buffers);
        self.drain()?;
        self.camera.close();
        let mut timer = self.timer.lock().unwrap();
        timer.set_enabled(false);
        timer.reset();
        Ok(())
    }
}

fn check_free(buffer: &CommandBuffer, names: &[&str], prefix: &str) -> Result<(), String> {
    for name in names {
        if buffer.exists(name) {
            return Err(format!("{prefix}: {name}"));
        }
    }
    Ok(())
}

/// `registerRendererDiagnostics` in TS, formatted by
/// [`crate::renderer_diagnostics`]. Atomic: duplicates error
/// before anything registers, a refused engine registration
/// rolls the group back.
fn register_renderer_diagnostics(
    buffer: &mut CommandBuffer,
    services: Arc<dyn ApplicationToolServices>,
) -> Result<Vec<String>, String> {
    for name in crate::renderer_diagnostics::DIAGNOSTIC_COMMANDS {
        if buffer.exists(name) {
            return Err(format!(
                "Renderer diagnostic command already registered: {name}"
            ));
        }
    }
    let mut names: Vec<String> = Vec::new();
    for name in crate::renderer_diagnostics::DIAGNOSTIC_COMMANDS {
        let handler = renderer_handler(name, Arc::clone(&services));
        if !buffer.register_engine(name, handler) {
            unregister_reverse(buffer, &names);
            return Err(format!("Cannot register renderer diagnostic {name}"));
        }
        names.push(name.to_string());
    }
    Ok(names)
}

fn renderer_handler(name: &str, services: Arc<dyn ApplicationToolServices>) -> CommandHandler {
    use crate::renderer_diagnostics as diagnostics;
    let unknown = name.to_string();
    match name {
        "imagelist" => Box::new(move |_invocation: &CommandInvocation| {
            let snapshot = services.renderer()?;
            services.print(&diagnostics::image_list(&snapshot.images), None);
            Ok(())
        }),
        "shaderlist" => Box::new(move |invocation: &CommandInvocation| {
            let shaders = services.shaders(invocation.argv.len() > 1)?;
            services.print(&diagnostics::shader_list(&shaders), None);
            Ok(())
        }),
        "modellist" => Box::new(move |_invocation: &CommandInvocation| {
            let resources = services.resources();
            let text =
                diagnostics::model_list(resources.as_ref().map(|found| found.models.as_slice()))?;
            services.print(&text, None);
            Ok(())
        }),
        "skinlist" => Box::new(move |_invocation: &CommandInvocation| {
            let resources = services.resources();
            let text =
                diagnostics::skin_list(resources.as_ref().map(|found| found.skins.as_slice()))?;
            services.print(&text, None);
            Ok(())
        }),
        "modelist" => Box::new(move |_invocation: &CommandInvocation| {
            let snapshot = services.renderer()?;
            services.print(&diagnostics::mode_list(&snapshot.display_modes), None);
            Ok(())
        }),
        "gfxinfo" => Box::new(move |_invocation: &CommandInvocation| {
            let snapshot = services.renderer()?;
            services.print(&diagnostics::gfx_info(&snapshot.gfx), None);
            Ok(())
        }),
        _ => Box::new(move |_invocation: &CommandInvocation| {
            Err(format!("Unknown renderer diagnostic: {unknown}"))
        }),
    }
}

/// Dispatch helper for diagnostics payloads (`timers` report).
pub fn timers_report_text<C: Fn() -> f64>(timer: &OmniTimer<C>) -> String {
    timer.format()
}

/// Queue failure line (`Diagnostic: <message>` in TS `queue`).
pub fn diagnostic_print(text: &str) -> String {
    format!("Diagnostic: {text}\n")
}
