// SPDX-License-Identifier: GPL-2.0-or-later
//! Unified native display + renderer host (OpenGL 2.1 hardware, CPU software
//! over SDL2 window, and headless CPU fallback).

use std::cell::RefCell;
use std::rc::Rc;

use quake_platform::sdl::{
    SdlEvent, SdlVideoHost, SdlWindowBackend, SdlWindowDevice, SdlWindowOptions,
};
use quake_platform::sdl_native::NativeSdlVideoHost;
use quake_render::cpu_rasterizer::SoftwareRenderer;
use quake_render::execution::{RenderViewState, RendererBackend};
use quake_render::gl_native::NativeGlDevice;
use quake_render::gl_renderer::GlRenderer;
use quake_render::resources::{ImageResourceOperation, RendererResourceOwner};
use quake_render::submissions::{DrawBatch, RenderOperation, SceneOperation};

/// Which renderer backend is active.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActiveRendererKind {
    Gl,
    CpuWindow,
    CpuHeadless,
}

impl ActiveRendererKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Gl => "GL",
            Self::CpuWindow => "CPU",
            Self::CpuHeadless => "CPU-HEADLESS",
        }
    }
}

/// Active rendering backend (either hardware OpenGL 2.1 or CPU software).
pub enum ActiveRenderer {
    Gl(GlRenderer<NativeGlDevice>),
    Cpu(Box<SoftwareRenderer>),
}

/// Owns the SDL2 window/host (when available) and the active renderer.
pub struct DisplaySession {
    sdl_host: Option<Rc<RefCell<NativeSdlVideoHost>>>,
    window: Option<Rc<RefCell<SdlWindowDevice>>>,
    pub renderer: ActiveRenderer,
    pub kind: ActiveRendererKind,
    pub width: usize,
    pub height: usize,
    pub vsync_active: bool,
    relative_mouse: bool,
    text_input_active: bool,
    poll_error_logged: bool,
}

impl DisplaySession {
    /// Open the requested renderer (`want_gl`) with Classic default `msaa = false`.
    ///
    /// Fallback chain:
    /// 1. If `want_gl` and not forced headless: open SDL2 GL window -> `NativeGlDevice` -> `GlRenderer`.
    /// 2. Otherwise (or if GL fails): open SDL2 CPU window -> `SoftwareRenderer`.
    /// 3. If SDL2 cannot open a display (e.g. headless CI without X11/Wayland): headless `SoftwareRenderer`.
    pub fn open(
        title: &str,
        width: usize,
        height: usize,
        want_gl: bool,
        hidden: bool,
        gamma: f64,
        owner: Rc<RendererResourceOwner>,
    ) -> Result<Self, String> {
        Self::open_with_options(title, width, height, want_gl, hidden, gamma, false, owner)
    }

    /// Open the requested renderer (`want_gl`) with explicit opt-in `msaa` on `FBO 0`.
    /// When `msaa == false` (Classic default), `FBO 0` requests `multisample_buffers = 0` and
    /// `multisample_samples = 0` so single-sample FBO passes (`GlObjectOpacity`, `Q2FogPass`,
    /// `GlOutputGamma`) work without multisample errors.
    #[allow(clippy::too_many_arguments)]
    pub fn open_with_options(
        title: &str,
        width: usize,
        height: usize,
        want_gl: bool,
        hidden: bool,
        gamma: f64,
        msaa: bool,
        owner: Rc<RendererResourceOwner>,
    ) -> Result<Self, String> {
        let force_headless = std::env::var("QUAKE_HEADLESS")
            .ok()
            .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"));

        if !force_headless {
            if let Ok(host) = NativeSdlVideoHost::open_default() {
                let host_rc = Rc::new(RefCell::new(host));
                if want_gl {
                    match Self::try_open_gl(
                        host_rc.clone(),
                        title,
                        width,
                        height,
                        hidden,
                        gamma,
                        msaa,
                        owner.clone(),
                    ) {
                        Ok(session) => return Ok(session),
                        Err(err) => {
                            eprintln!("OpenGL initialization failed ({err}); falling back to CPU renderer");
                        }
                    }
                }
                match Self::try_open_cpu_window(
                    host_rc,
                    title,
                    width,
                    height,
                    hidden,
                    gamma,
                    owner.clone(),
                ) {
                    Ok(session) => return Ok(session),
                    Err(err) => {
                        eprintln!("SDL window unavailable ({err}); running headless CPU renderer");
                    }
                }
            }
        }

        let mut cpu =
            SoftwareRenderer::new(width, height, owner, 8, 8, 0).map_err(|e| e.to_string())?;
        if (gamma - 1.0).abs() > 1e-6 {
            let _ = cpu.set_output_gamma(gamma);
        }
        Ok(Self {
            sdl_host: None,
            window: None,
            renderer: ActiveRenderer::Cpu(Box::new(cpu)),
            kind: ActiveRendererKind::CpuHeadless,
            width,
            height,
            vsync_active: false,
            relative_mouse: false,
            text_input_active: false,
            poll_error_logged: false,
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn try_open_gl(
        host_rc: Rc<RefCell<NativeSdlVideoHost>>,
        title: &str,
        width: usize,
        height: usize,
        hidden: bool,
        gamma: f64,
        msaa: bool,
        owner: Rc<RendererResourceOwner>,
    ) -> Result<Self, String> {
        let mut opts = SdlWindowOptions::cpu(title, width as i64, height as i64);
        opts.backend = SdlWindowBackend::Gl;
        opts.hidden = hidden;
        opts.resizable = !hidden;
        opts.color_bits = 32;
        opts.depth_bits = 24;
        opts.stencil_bits = 8;
        if msaa {
            opts.multisample_buffers = 1;
            opts.multisample_samples = 4;
        } else {
            opts.multisample_buffers = 0;
            opts.multisample_samples = 0;
        }
        opts.allow_software_gl = true;

        let window = {
            let mut host = host_rc.borrow_mut();
            SdlWindowDevice::open(&mut *host, &opts, None)?
        };
        let (vsync_active, draw_w, draw_h) = {
            let mut host = host_rc.borrow_mut();
            let vsync = !hidden && window.set_swap_interval(&mut *host, 1).is_ok();
            if hidden {
                let _ = window.set_swap_interval(&mut *host, 0);
            }
            let (w, h) = window.drawable_size(&mut *host)?;
            (vsync, w, h)
        };
        let window_rc = Rc::new(RefCell::new(window));

        let loader_host = host_rc.clone();
        let loader_win = window_rc.clone();
        let swap_host = host_rc.clone();
        let swap_win = window_rc.clone();
        let device = NativeGlDevice::load(
            move |name| {
                let mut host = loader_host.borrow_mut();
                loader_win.borrow().get_gl_proc_address(&mut *host, name)
            },
            Box::new(move || {
                let mut host = swap_host.borrow_mut();
                let _ = swap_win.borrow().swap(&mut *host);
            }),
        );
        let mut device = match device {
            Ok(d) => d,
            Err(err) => {
                let mut host = host_rc.borrow_mut();
                let _ = window_rc.borrow_mut().close(&mut *host);
                return Err(err);
            }
        };
        device.set_msaa(msaa);
        let caps = device.query_capabilities();
        let mut gl_renderer =
            match GlRenderer::with_device(device, owner, draw_w as u32, draw_h as u32, caps) {
                Ok(r) => r,
                Err(err) => {
                    let mut host = host_rc.borrow_mut();
                    let _ = window_rc.borrow_mut().close(&mut *host);
                    return Err(err);
                }
            };
        if (gamma - 1.0).abs() > 1e-6 {
            gl_renderer.set_output_gamma(gamma);
        }
        Ok(Self {
            sdl_host: Some(host_rc),
            window: Some(window_rc),
            renderer: ActiveRenderer::Gl(gl_renderer),
            kind: ActiveRendererKind::Gl,
            width: draw_w as usize,
            height: draw_h as usize,
            vsync_active,
            relative_mouse: false,
            text_input_active: false,
            poll_error_logged: false,
        })
    }

    fn try_open_cpu_window(
        host_rc: Rc<RefCell<NativeSdlVideoHost>>,
        title: &str,
        width: usize,
        height: usize,
        hidden: bool,
        gamma: f64,
        owner: Rc<RendererResourceOwner>,
    ) -> Result<Self, String> {
        let mut opts = SdlWindowOptions::cpu(title, width as i64, height as i64);
        opts.backend = SdlWindowBackend::Cpu;
        opts.hidden = hidden;
        opts.resizable = !hidden;
        let window = {
            let mut host = host_rc.borrow_mut();
            SdlWindowDevice::open(&mut *host, &opts, None)?
        };
        let (draw_w, draw_h) = {
            let mut host = host_rc.borrow_mut();
            window.drawable_size(&mut *host)?
        };
        let mut cpu = SoftwareRenderer::new(draw_w as usize, draw_h as usize, owner, 8, 8, 0)
            .map_err(|e| e.to_string())?;
        if (gamma - 1.0).abs() > 1e-6 {
            let _ = cpu.set_output_gamma(gamma);
        }
        Ok(Self {
            sdl_host: Some(host_rc),
            window: Some(Rc::new(RefCell::new(window))),
            renderer: ActiveRenderer::Cpu(Box::new(cpu)),
            kind: ActiveRendererKind::CpuWindow,
            width: draw_w as usize,
            height: draw_h as usize,
            vsync_active: false,
            relative_mouse: false,
            text_input_active: false,
            poll_error_logged: false,
        })
    }

    /// True if a live interactive SDL window is attached.
    pub fn has_window(&self) -> bool {
        self.window.is_some()
    }

    /// True if the window is currently in borderless fullscreen mode.
    pub fn fullscreen(&self) -> bool {
        if let (Some(host_rc), Some(win_rc)) = (&self.sdl_host, &self.window) {
            let mut host = host_rc.borrow_mut();
            win_rc.borrow().is_fullscreen(&mut *host).unwrap_or(false)
        } else {
            false
        }
    }

    /// Toggle borderless fullscreen on the live SDL window.
    pub fn set_fullscreen(&mut self, fullscreen: bool) -> Result<(), String> {
        let (Some(host_rc), Some(win_rc)) = (&self.sdl_host, &self.window) else {
            return Err("No native window attached".to_string());
        };
        {
            let mut host = host_rc.borrow_mut();
            win_rc.borrow().set_fullscreen(&mut *host, fullscreen)?;
        }
        let _ = self.handle_resize();
        Ok(())
    }

    /// Logical window size in pixels.
    pub fn logical_size(&self) -> (usize, usize) {
        if let (Some(host_rc), Some(win_rc)) = (&self.sdl_host, &self.window) {
            let mut host = host_rc.borrow_mut();
            if let Ok((w, h)) = win_rc.borrow().logical_size(&mut *host) {
                return (w.max(1) as usize, h.max(1) as usize);
            }
        }
        (self.width, self.height)
    }

    /// Resize the live SDL window to `(width, height)` logical pixels.
    pub fn set_window_size(&mut self, width: usize, height: usize) -> Result<(), String> {
        if !(320..=8192).contains(&width) || !(200..=8192).contains(&height) {
            return Err("Use a width of 320-8192 and a height of 200-8192 pixels.".to_string());
        }
        let (Some(host_rc), Some(win_rc)) = (&self.sdl_host, &self.window) else {
            return Err("No native window attached".to_string());
        };
        {
            let mut host = host_rc.borrow_mut();
            win_rc
                .borrow_mut()
                .set_size(&mut *host, width as i64, height as i64)?;
        }
        let _ = self.handle_resize();
        Ok(())
    }

    /// Query display modes supported by the attached monitor.
    pub fn display_modes(&self) -> Vec<(usize, usize)> {
        if let (Some(host_rc), Some(win_rc)) = (&self.sdl_host, &self.window) {
            let mut host = host_rc.borrow_mut();
            if let Ok(modes) = win_rc.borrow().display_modes(&mut *host) {
                return modes
                    .into_iter()
                    .filter(|m| m.width >= 320 && m.height >= 200)
                    .map(|m| (m.width as usize, m.height as usize))
                    .collect();
            }
        }
        Vec::new()
    }

    /// Toggle vertical sync (`r_swapInterval`) on an OpenGL window.
    pub fn set_vsync(&mut self, enabled: bool) -> Result<(), String> {
        if self.kind != ActiveRendererKind::Gl {
            self.vsync_active = false;
            return Ok(());
        }
        let (Some(host_rc), Some(win_rc)) = (&self.sdl_host, &self.window) else {
            return Err("No native window attached".to_string());
        };
        let mut host = host_rc.borrow_mut();
        win_rc
            .borrow()
            .set_swap_interval(&mut *host, if enabled { 1 } else { 0 })?;
        self.vsync_active = enabled;
        Ok(())
    }

    /// Configure hardware anisotropic filtering (`1.0` Classic .. `16.0` Modern, Item 10/23).
    #[allow(dead_code)]
    pub fn set_anisotropy(&mut self, level: f32) {
        if let ActiveRenderer::Gl(gl) = &self.renderer {
            gl.with_device_mut(|dev| dev.set_anisotropy(level));
        }
    }

    /// Toggle hardware MSAA on OpenGL contexts (Item 10/23).
    #[allow(dead_code)]
    pub fn set_msaa(&mut self, enabled: bool) {
        if let ActiveRenderer::Gl(gl) = &self.renderer {
            gl.with_device_mut(|dev| dev.set_msaa(enabled));
        }
    }

    /// HiDPI pixel density scale factor (drawable / logical, Item 17).
    #[allow(dead_code)]
    pub fn dpi_scale(&self) -> f32 {
        let (lw, _) = self.logical_size();
        if lw == 0 {
            1.0
        } else {
            (self.width as f32 / lw as f32).clamp(1.0, 4.0)
        }
    }

    /// `Hor+` ultrawide horizontal FOV expansion preserving vertical FOV relative to 4:3 (Item 17).
    #[allow(dead_code)]
    pub fn hor_plus_fov(base_fov_4_3: f32, width: usize, height: usize) -> f32 {
        let aspect = (width.max(1) as f32) / (height.max(1) as f32);
        let half_4_3 = (base_fov_4_3.clamp(40.0, 150.0).to_radians() * 0.5).tan();
        let half_v = half_4_3 / (4.0 / 3.0);
        let half_h = half_v * aspect;
        (2.0 * half_h.atan().to_degrees()).clamp(base_fov_4_3, 155.0)
    }

    /// Poll all window events routed to our window.
    pub fn poll_events(&mut self) -> Vec<SdlEvent> {
        let (Some(host_rc), Some(win_rc)) = (&self.sdl_host, &self.window) else {
            return Vec::new();
        };
        let mut host = host_rc.borrow_mut();
        let mut win = win_rc.borrow_mut();
        let win_id = win.id;
        match win.poll(&mut *host) {
            Ok(frames) => {
                // Keep events for our window AND `target == 0` (SDL2 Wayland / relative-mouse-mode
                // emits `windowID == 0` on mouse clicks/motion — never drop player fire clicks!).
                let mut routed = Vec::with_capacity(frames.len());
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
                    if quake_platform::sdl::is_targeted_event_type(raw_type)
                        && target != 0
                        && target != win_id
                    {
                        continue;
                    }
                    routed.push(event);
                }
                routed
            }
            Err(err) => {
                if !self.poll_error_logged {
                    eprintln!("SDL event poll error: {err}");
                    self.poll_error_logged = true;
                }
                Vec::new()
            }
        }
    }

    /// Toggle relative mouse mode (pointer lock for first-person look).
    pub fn set_relative_mouse(&mut self, enabled: bool) {
        if self.relative_mouse == enabled {
            return;
        }
        let Some(host_rc) = &self.sdl_host else {
            return;
        };
        let mut host = host_rc.borrow_mut();
        if host.set_relative_mouse_mode(enabled).is_ok() {
            self.relative_mouse = enabled;
        }
    }

    /// Toggle SDL text input events (enabled when typing in the console).
    pub fn set_text_input(&mut self, enabled: bool) {
        if self.text_input_active == enabled {
            return;
        }
        let Some(host_rc) = &self.sdl_host else {
            return;
        };
        let mut host = host_rc.borrow_mut();
        if enabled {
            host.start_text_input();
        } else {
            host.stop_text_input();
        }
        self.text_input_active = enabled;
    }

    /// Update drawable dimensions on window resize, preserving all uploaded
    /// textures on both OpenGL and CPU backends.
    pub fn handle_resize(&mut self) -> Result<bool, String> {
        let (Some(host_rc), Some(win_rc)) = (&self.sdl_host, &self.window) else {
            return Ok(false);
        };
        let (new_w, new_h) = {
            let mut host = host_rc.borrow_mut();
            win_rc.borrow().drawable_size(&mut *host)?
        };
        let (new_w, new_h) = (new_w.max(1) as usize, new_h.max(1) as usize);
        if new_w == self.width && new_h == self.height {
            return Ok(false);
        }
        self.width = new_w;
        self.height = new_h;
        match &mut self.renderer {
            ActiveRenderer::Gl(gl) => gl.resize(new_w as u32, new_h as u32),
            ActiveRenderer::Cpu(cpu) => {
                cpu.resize(new_w, new_h)?;
            }
        }
        Ok(true)
    }

    /// Apply opt-in underwater sinusoidal warp (`0.0` = no-op / pixel-identical Classic dry frame).
    pub fn set_underwater_warp(&mut self, strength: f32, time_seconds: f64) {
        match &mut self.renderer {
            ActiveRenderer::Gl(gl) => {
                let _ = gl.set_underwater_warp(strength, time_seconds);
            }
            ActiveRenderer::Cpu(cpu) => {
                let _ = cpu.set_underwater_warp(strength, time_seconds);
            }
        }
    }

    /// Apply one image resource operation (create/update/release/filter).
    pub fn apply_image_resource(&mut self, op: &ImageResourceOperation) -> Result<(), String> {
        match &mut self.renderer {
            ActiveRenderer::Gl(gl) => {
                gl.apply_image_resource(op);
                Ok(())
            }
            ActiveRenderer::Cpu(cpu) => cpu.apply_image_resource(op),
        }
    }

    /// Begin a render view.
    pub fn begin_view(&mut self, view: &RenderViewState) -> Result<(), String> {
        match &mut self.renderer {
            ActiveRenderer::Gl(gl) => {
                gl.begin_view(view);
                Ok(())
            }
            ActiveRenderer::Cpu(cpu) => cpu.begin_view(view),
        }
    }

    /// Execute one draw batch.
    pub fn draw_batch(&mut self, batch: &DrawBatch) -> Result<(), String> {
        match &mut self.renderer {
            ActiveRenderer::Gl(gl) => gl.draw_batch(batch),
            ActiveRenderer::Cpu(cpu) => cpu.draw(batch),
        }
    }

    /// Execute one finished, sorted `RenderOperation`.
    pub fn execute_render_operation(&mut self, operation: &RenderOperation) -> Result<(), String> {
        match operation {
            RenderOperation::Draw { batches } => {
                for batch in batches {
                    self.draw_batch(batch)?;
                }
                Ok(())
            }
            other => self.draw_immediate(other),
        }
    }

    /// Execute one scene operation (group or immediate).
    #[allow(dead_code)]
    pub fn execute_scene_operation(&mut self, operation: &SceneOperation) -> Result<(), String> {
        match operation {
            SceneOperation::Group(group) => {
                for op in &group.operations {
                    match op {
                        RenderOperation::Draw { batches } => {
                            for batch in batches {
                                self.draw_batch(batch)?;
                            }
                        }
                        other => self.draw_immediate(other)?,
                    }
                }
            }
            SceneOperation::Operation(op) => {
                self.draw_immediate(op)?;
            }
        }
        Ok(())
    }

    fn draw_immediate(&mut self, operation: &RenderOperation) -> Result<(), String> {
        match &mut self.renderer {
            ActiveRenderer::Gl(gl) => {
                gl.draw_immediate(operation);
                Ok(())
            }
            ActiveRenderer::Cpu(cpu) => cpu.draw_immediate(operation),
        }
    }

    /// Set output gamma (0.5..=3.0).
    pub fn set_gamma(&mut self, gamma: f64) -> Result<(), String> {
        let clamped = gamma.clamp(0.5, 3.0);
        match &mut self.renderer {
            ActiveRenderer::Gl(gl) => {
                gl.set_output_gamma(clamped);
                Ok(())
            }
            ActiveRenderer::Cpu(cpu) => cpu.set_output_gamma(clamped),
        }
    }

    /// Finish drawing (flush GPU / resolve gamma / finish CPU) without swapping buffers yet.
    pub fn finish(&mut self) -> Result<(), String> {
        match &mut self.renderer {
            ActiveRenderer::Gl(gl) => {
                gl.finish();
            }
            ActiveRenderer::Cpu(cpu) => {
                cpu.finish()?;
            }
        }
        Ok(())
    }

    /// Present the finished frame to the SDL window (if attached).
    pub fn present(&mut self) -> Result<(), String> {
        match &mut self.renderer {
            ActiveRenderer::Gl(gl) => {
                gl.present();
            }
            ActiveRenderer::Cpu(cpu) => {
                if let (Some(host_rc), Some(win_rc)) = (&self.sdl_host, &self.window) {
                    let mut host = host_rc.borrow_mut();
                    let mut win = win_rc.borrow_mut();
                    let _ = win.present(&mut *host, cpu.pixels());
                }
            }
        }
        Ok(())
    }

    /// Finish drawing and present to the SDL window (if attached).
    #[allow(dead_code)]
    pub fn finish_and_present(&mut self) -> Result<(), String> {
        self.finish()?;
        self.present()
    }

    /// Read back the current RGBA8 framebuffer (top-to-bottom).
    pub fn read_rgba_pixels(&mut self) -> Vec<u8> {
        match &mut self.renderer {
            ActiveRenderer::Gl(gl) => gl.read_rgba_pixels(),
            ActiveRenderer::Cpu(cpu) => cpu.pixels().to_vec(),
        }
    }

    /// Cleanly release GPU objects and close the SDL window.
    pub fn close(&mut self) {
        self.set_relative_mouse(false);
        self.set_text_input(false);
        if let ActiveRenderer::Gl(gl) = &mut self.renderer {
            gl.with_device_mut(|dev| dev.delete_stream_buffers());
            let _ = gl.close_inner();
        }
        if let (Some(host_rc), Some(win_rc)) = (self.sdl_host.take(), self.window.take()) {
            let mut host = host_rc.borrow_mut();
            let _ = win_rc.borrow_mut().close(&mut *host);
        }
    }
}

impl Drop for DisplaySession {
    fn drop(&mut self) {
        self.close();
    }
}
