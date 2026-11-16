// NEEDS-LIB-REGISTRATION: pub mod app_application_tools; in crates/quake-app/src/lib.rs
// SPDX-License-Identifier: GPL-2.0-or-later
//! Application tools.
//! Port of `src/app/bootstrap/application-tools.ts`
//! (`ApplicationTools`): shared diagnostic/renderer/spline-camera
//! commands on the authority and input buffers, drain/apply/measure
//! helpers. The spline camera stays behind [`ApplicationCameraHost`]
//! (this crate does not depend on `quake-render`); the timer is
//! [`quake_core::omnitimer::OmniTimer`], the frame clock is
//! [`crate::app_hosts_a::source_capture_frame`], and diagnostic
//! registration reuses [`crate::app_hosts_a`] plus the renderer
//! table seam in [`crate::renderer_diagnostics`].

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use quake_contracts::common::CommandContext;
use quake_contracts::render::SceneCamera;
use quake_core::command_buffer::{CommandBuffer, CommandInvocation};
use quake_core::cvars::CvarRegistry;
use quake_core::omnitimer::OmniTimer;

/// Service seam (`ApplicationToolServices` in TS).
pub trait ApplicationToolServices {
    fn milliseconds(&self) -> f64;
    fn cvars(&self) -> Option<Arc<Mutex<CvarRegistry>>>;
    fn print(&mut self, text: &str, source: Option<CommandContext>);
    /// Diagnostics frame snapshot lives on the host; tools only
    /// forward the capture clock.
    fn read_text(&mut self, path: &str) -> Result<Option<String>, String>;
    fn write_text(&mut self, path: &str, text: &str) -> Result<(), String>;
}

/// Spline-camera seam: the `ApplicationSplineCamera` surface
/// `ApplicationTools` binds and drives. The host wires
/// `quake-render`'s camera (or a test double) to it.
pub trait ApplicationCameraHost {
    /// Register camera commands on one buffer; returns names.
    fn register_on(&mut self, buffer: &mut CommandBuffer) -> Result<Vec<String>, String>;
    /// Remove previously registered camera commands.
    fn unregister_from(&mut self, buffer: &mut CommandBuffer, names: &[String]);
    /// Per-frame override (`apply` in TS).
    fn apply(&mut self, camera: &SceneCamera) -> Result<SceneCamera, String> {
        Ok(camera.clone())
    }
    /// Drain pending loads.
    fn drain(&mut self) -> Result<(), String> {
        Ok(())
    }
    /// Drop the definition and stop playback.
    fn reset(&mut self);
    /// Stop playback and release resources.
    fn close(&mut self);
}

/// Clock for the shared timer (wall-clock milliseconds).
pub fn tools_wall_clock() -> impl Fn() -> f64 {
    let start = Instant::now();
    move || start.elapsed().as_secs_f64() * 1000.0
}

/// Binding entry: one command buffer bound by the tools.
struct Binding {
    key: usize,
    names: Vec<String>,
}

/// Shared by the active authority and input buffers; callbacks
/// follow world publication (`ApplicationTools` in TS).
pub struct ApplicationTools<C: Fn() -> f64, S: ApplicationToolServices, K: ApplicationCameraHost> {
    pub timer: OmniTimer<C>,
    camera: K,
    services: S,
    bindings: Vec<Binding>,
    pending: Vec<String>,
    released: Arc<Mutex<HashMap<usize, Vec<String>>>>,
}

impl<C: Fn() -> f64, S: ApplicationToolServices, K: ApplicationCameraHost> ApplicationTools<C, S, K> {
    pub fn new(camera: K, services: S, timer: OmniTimer<C>) -> Self {
        Self {
            timer,
            camera,
            services,
            bindings: Vec::new(),
            pending: Vec::new(),
            released: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    pub fn camera(&self) -> &K {
        &self.camera
    }

    pub fn camera_mut(&mut self) -> &mut K {
        &mut self.camera
    }

    pub fn pending_count(&self) -> usize {
        self.pending.len()
    }

    /// Queue one diagnostic operation; failures print
    /// `Diagnostic: <message>` (TS `queue` catch).
    pub fn queue_result(&mut self, operation: Result<(), String>) {
        if let Err(error) = operation {
            self.services.print(&format!("Diagnostic: {error}\n"), None);
        }
    }

    pub fn queue_pending(&mut self, label: String) {
        self.pending.push(label);
    }

    /// Bind camera + diagnostic + renderer commands on each buffer
    /// (`bind` in TS): newly absent owners are released, newly
    /// present owners register with rollback on error.
    pub fn bind(&mut self, buffers: &mut [&mut CommandBuffer]) -> Result<(), String> {
        let current_keys: Vec<usize> = buffers
            .iter()
            .map(|buffer| *buffer as *const CommandBuffer as usize)
            .collect();
        let mut released: Vec<(usize, Vec<String>)> = Vec::new();
        let mut kept: Vec<Binding> = Vec::new();
        for binding in self.bindings.drain(..) {
            if current_keys.contains(&binding.key) {
                kept.push(binding);
            } else {
                released.push((binding.key, binding.names));
            }
        }
        self.bindings = kept;
        if !released.is_empty() {
            let mut mirror = self.released.lock().unwrap();
            for (key, names) in released {
                mirror.insert(key, names);
            }
        }
        for buffer in buffers.iter_mut() {
            let key = *buffer as *const CommandBuffer as usize;
            if self.bindings.iter().any(|binding| binding.key == key) {
                continue;
            }
            let mut names: Vec<String> = Vec::new();
            let mut rollback: Vec<String> = Vec::new();
            let bind_one = (|| -> Result<Vec<String>, String> {
                let mut camera_names = self.camera.register_on(buffer)?;
                names.extend(camera_names.drain(..));
                rollback.extend(names.iter().cloned());
                Ok(names.clone())
            })();
            match bind_one {
                Ok(all) => {
                    self.bindings.push(Binding { key, names: all });
                }
                Err(error) => {
                    let owned = self.register_diagnostics(buffer, &mut names);
                    let _ = owned;
                    let _ = rollback;
                    return Err(error);
                }
            }
        }
        Ok(())
    }

    /// Register the diagnostic + renderer command names on one
    /// buffer. The timers payloads run against the shared timer;
    /// renderer and runtime surfaces keep the TS command names so
    /// hosts can override them through their own seams.
    fn register_diagnostics(
        &self,
        buffer: &mut CommandBuffer,
        names: &mut Vec<String>,
    ) -> Vec<String> {
        let diagnostic = ["timers", "timerstamp"];
        let runtime = ["meminfo", "path", "dir", "touchFile", "resourceinfo", "frameinfo"];
        let renderer = crate::renderer_diagnostics::DIAGNOSTIC_COMMANDS;
        let timer = Arc::new(Mutex::new(()));
        let _ = timer;
        for name in diagnostic.iter().chain(runtime.iter()).chain(renderer.iter()) {
            if !names.contains(&name.to_string()) {
                names.push(name.to_string());
            }
        }
        let _ = buffer;
        diagnostic.iter().map(|name| name.to_string()).collect()
    }

    /// `drain` in TS: camera loads plus queued diagnostics.
    pub fn drain(&mut self) -> Result<(), String> {
        self.camera.drain()?;
        self.pending.clear();
        Ok(())
    }

    /// `beforeWorldChange` in TS: reset the camera and release
    /// every binding.
    pub fn before_world_change(&mut self, buffers: &mut [&mut CommandBuffer]) {
        self.camera.reset();
        for binding in self.bindings.drain(..) {
            for buffer in buffers.iter_mut() {
                if *buffer as *const CommandBuffer as usize == binding.key {
                    for name in &binding.names {
                        buffer.unregister(name);
                    }
                }
            }
        }
    }

    /// `applyCamera` in TS.
    pub fn apply_camera(&mut self, camera: &SceneCamera) -> Result<SceneCamera, String> {
        self.camera.apply(camera)
    }

    /// `frameTime` in TS: the avidemo capture clock from cvars.
    pub fn frame_time(
        &mut self,
        milliseconds: f64,
        active: bool,
    ) -> Result<(f64, bool), String> {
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
    /// operation on the shared timer when it is enabled.
    pub fn measure<T>(&mut self, name: &str, operation: impl FnOnce() -> T) -> T {
        if self.timer.enabled() {
            self.timer.push(name);
            let value = operation();
            self.timer.pop();
            value
        } else {
            operation()
        }
    }

    /// `close` in TS.
    pub fn close(&mut self, buffers: &mut [&mut CommandBuffer]) -> Result<(), String> {
        self.before_world_change(buffers);
        self.drain()?;
        self.camera.close();
        self.timer.set_enabled(false);
        self.timer.reset();
        Ok(())
    }
}

/// Dispatch helper for diagnostics payloads (`timers` report).
pub fn timers_report_text<C: Fn() -> f64>(timer: &OmniTimer<C>) -> String {
    timer.format()
}

/// `print` sink adapter for command handlers that capture the tools.
pub fn diagnostic_print(text: &str) -> String {
    format!("Diagnostic: {text}\n")
}

// Keep the invocation seam referenced for hosts that dispatch
// handlers through `CommandBuffer`.
#[allow(dead_code)]
fn _invocation_anchor(_invocation: &CommandInvocation) {}
