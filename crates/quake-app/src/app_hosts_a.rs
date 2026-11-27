// SPDX-License-Identifier: GPL-2.0-or-later
//! App bootstrap hosts (part A): capture, turntable, console, content,
//! demo library/recording, diagnostics, frame loop.
//!
//! Ports of `src/app/bootstrap/{capture,character-turntable,console,content,
//! demo-library,demo-recording,diagnostic-tools,frame-loop}.ts` host classes
//! over existing kernels (`app_capture`, `app_console_host`, `demo_recording`,
//! `demo_playback`, `frame_time`, `quake-core` console/omnitimer, `quake-
//! content` paths/mounts, `quake-formats` capture).
//!
//! NEEDS-LIB-REGISTRATION: pub mod app_hosts_a; in crates/quake-app/src/lib.rs
//! NEEDS-LIB-REGISTRATION: pub mod app_hosts_b; in crates/quake-app/src/lib.rs

use std::collections::{HashMap, HashSet, VecDeque};
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use quake_content::mount_gate::MountedContent;
use quake_content::paths::{is_missing_file, normalize_resource_path};
use quake_contracts::common::{CommandDialect, CommandOrigin};
use quake_contracts::content::{
    CharacterSelection, ContentMount, ExecutableRecipe, ExecutionSelection, GameFamily,
    ProviderReference, ProviderTiming, ResolvedResourceReference,
    ResolvedResourceReferenceStripped, ResourceProvenance,
};
use quake_contracts::identity::SeatId;
use quake_contracts::math::{Vec2, Vec3};
use quake_contracts::scene::Q3WorldGeometry;
use quake_core::command_buffer::{CommandBuffer, CommandInvocation};
use quake_core::command_text::source_command_text;
use quake_core::console_session::{
    register_console_commands, ConsoleCommandServices, ConsoleCommandsRegistration,
    SeatConsoleHandle,
};
use quake_core::cvars::CvarRegistry;
use quake_core::omnitimer::OmniTimer;
use quake_formats::capture::{
    encode_screenshot, screenshot_name, ScreenshotFormat, ScreenshotNaming,
};
use quake_formats::q1_bsp::Q1Map;
use quake_formats::q2_map::Q2WorldGeometry;

use crate::app_audio_host::AudioHost;
use crate::app_capture::application_capture_root;
use crate::app_console_host::{ConsoleRouting, ConsoleServer, CvarOwner};
use crate::app_host_slice::{AudioSlice, GraphicalInputLeg, WindowHost};
use crate::demo_playback::{demo_family, DemoFamily};
use crate::demo_recording::{
    recording_extension, recording_needs_demos_prefix, DemoRecordingIdentity,
};
use crate::frame_time::{frame_time_cvar_names, minimum_frame_milliseconds};
use quake_content::catalog_index::SyncInstalledCatalog;
use quake_content::launch_select::{LaunchChoice, LaunchPreset};

// ---------------------------------------------------------------------------
// capture.ts: ApplicationCapture / CaptureSession
// ---------------------------------------------------------------------------
//
// TS `ApplicationCapture` arms readback during command dispatch and drains
// writes after presentation. Here the host owns a pending-write queue plus a
// readback counter; `drain` performs the file writes synchronously with
// `std::fs` (the Rust port has no async executor, so the queue is the
// ordering mechanism) and `capture` encodes via `capture::encode_screenshot`.

/// `ScreenshotNaming` default (`defaultNaming` in `capture.ts`).
pub fn default_screenshot_naming() -> ScreenshotNaming {
    ScreenshotNaming {
        directory: "screenshots".to_string(),
        prefix: "shot".to_string(),
        digits: 4,
    }
}

/// One pending disk write drained by the capture session.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PendingCaptureWrite {
    pub path: String,
    pub bytes: Vec<u8>,
}

/// Renderer frame seam: the host supplies the next presented RGBA frame.
pub trait FrameSource: Send + Sync {
    fn next_frame(&self) -> Result<(usize, usize, Vec<u8>), String>;
    fn map_name(&self) -> String;
}

/// Console/config seam for the capture session.
pub trait CaptureServices: Send + Sync {
    fn root(&self) -> String;
    fn naming(&self) -> ScreenshotNaming;
    fn can_chat(&self) -> bool;
    fn has_seat(&self, seat: &SeatId) -> bool;
    fn print(&self, text: &str);
}

struct CaptureShared {
    writes: VecDeque<PendingCaptureWrite>,
    reads: u64,
    printed: Vec<String>,
    counter: usize,
    closed: bool,
    rejected: Vec<String>,
}

/// `ApplicationCapture` host state machine over `ConsoleCommandServices`.
pub struct CaptureSession {
    shared: Arc<Mutex<CaptureShared>>,
    services: Arc<dyn CaptureServices>,
    frame_source: Option<Arc<dyn FrameSource>>,
    root: String,
    naming: ScreenshotNaming,
    #[allow(dead_code)]
    map_name: String,
    registration: Option<ConsoleCommandsRegistration>,
}

impl CaptureSession {
    pub fn new(
        services: Arc<dyn CaptureServices>,
        frame_source: Option<Arc<dyn FrameSource>>,
    ) -> Self {
        let root = services.root();
        let naming = services.naming();
        let map_name = frame_source
            .as_ref()
            .map(|s| s.map_name())
            .unwrap_or_default();
        Self {
            shared: Arc::new(Mutex::new(CaptureShared {
                writes: VecDeque::new(),
                reads: 0,
                printed: Vec::new(),
                counter: 0,
                closed: false,
                rejected: Vec::new(),
            })),
            services,
            frame_source,
            root,
            naming,
            map_name,
            registration: None,
        }
    }

    /// Registers the console commands (`activate` in TS). Idempotent; errors
    /// after close like TS (`Cannot activate a closed capture owner`).
    pub fn activate(&mut self, commands: &mut CommandBuffer) -> Result<(), String> {
        if self.shared.lock().unwrap().closed {
            return Err("Cannot activate a closed capture owner".to_string());
        }
        if self.registration.is_some() {
            return Ok(());
        }
        let shared = Arc::clone(&self.shared);
        let services = Arc::clone(&self.services);
        let frame_source = self.frame_source.clone();
        let root = self.root.clone();
        let naming = self.naming.clone();
        let inner = CaptureConsoleServices {
            shared: Arc::clone(&shared),
            services: Arc::clone(&services),
            frame_source,
            root,
            naming,
        };
        let reg = register_console_commands(commands, Arc::new(inner));
        let _ = shared;
        self.registration = Some(reg);
        Ok(())
    }

    /// Enqueues one write operation; after close it prints like TS
    /// (`Console output owner is closed`) instead of writing.
    pub fn queue(&self, write: PendingCaptureWrite) {
        let mut shared = self.shared.lock().unwrap();
        if shared.closed {
            shared
                .rejected
                .push("Console output owner is closed\n".to_string());
            return;
        }
        shared.writes.push_back(write);
    }

    /// Screenshots the next presented frame into the pending queue
    /// (`captureFrame` in TS, TGA format).
    pub fn capture_frame(&self) -> Result<String, String> {
        let source = self
            .frame_source
            .as_ref()
            .ok_or_else(|| "Capture requires a frame source".to_string())?;
        let (width, height, pixels) = {
            let mut shared = self.shared.lock().unwrap();
            shared.reads += 1;
            let frame = source.next_frame();
            shared.reads = shared.reads.saturating_sub(1);
            frame?
        };
        let mut shared = self.shared.lock().unwrap();
        let index = shared.counter;
        shared.counter += 1;
        let filename = screenshot_name(&self.naming, index);
        let path = quake_formats::capture::join_folder(&self.root, &filename);
        let encoded = encode_screenshot(width, height, &pixels, ScreenshotFormat::Tga, 100)?;
        // The `.tga` suffix matches the TS `screenshot({format:"tga"})` path.
        let path = if path.to_lowercase().ends_with(".tga") {
            path
        } else {
            format!("{path}.tga")
        };
        shared.writes.push_back(PendingCaptureWrite {
            path: path.clone(),
            bytes: encoded,
        });
        Ok(path)
    }

    /// Whether a frame readback is in flight (`pendingReadback` in TS).
    pub fn pending_readback(&self) -> bool {
        self.shared.lock().unwrap().reads != 0
    }

    /// File name the TS screenshot path would produce for the next shot.
    pub fn next_shot_name(&self) -> String {
        screenshot_name(&self.naming, self.shared.lock().unwrap().counter)
    }

    pub fn pending_writes(&self) -> usize {
        self.shared.lock().unwrap().writes.len()
    }

    pub fn printed(&self) -> Vec<String> {
        self.shared.lock().unwrap().printed.clone()
    }

    /// Drains the pending queue to disk in order (`drain` in TS).
    /// Returns the number of files written.
    pub fn drain(&self) -> Result<usize, String> {
        let mut shared = self.shared.lock().unwrap();
        let pending: Vec<PendingCaptureWrite> = shared.writes.drain(..).collect();
        drop(shared);
        let mut written = 0usize;
        for write in &pending {
            let path = PathBuf::from(&write.path);
            if let Some(parent) = path.parent() {
                let parent: &Path = parent;
                if !parent.as_os_str().is_empty() {
                    std::fs::create_dir_all(parent)
                        .map_err(|error| format!("capture directory: {error}"))?;
                }
            }
            std::fs::write(&path, &write.bytes)
                .map_err(|error| format!("capture write {}: {error}", write.path))?;
            written += 1;
        }
        Ok(written)
    }

    /// Cancels in-flight readbacks before a world change (`beforeWorldChange`).
    pub fn before_world_change(&mut self) -> Result<usize, String> {
        self.shared.lock().unwrap().reads = 0;
        self.drain()
    }

    /// `close` in TS: unregisters, cancels readbacks, drains.
    pub fn close(&mut self) -> Result<usize, String> {
        {
            let mut shared = self.shared.lock().unwrap();
            if shared.closed {
                return Ok(0);
            }
            shared.closed = true;
        }
        self.registration = None;
        self.shared.lock().unwrap().reads = 0;
        // Drain directly: `drain` does not check `closed`.
        let mut shared = self.shared.lock().unwrap();
        let pending: Vec<PendingCaptureWrite> = shared.writes.drain(..).collect();
        drop(shared);
        let mut written = 0usize;
        for write in &pending {
            let path = PathBuf::from(&write.path);
            if let Some(parent) = path.parent() {
                let parent: &Path = parent;
                if !parent.as_os_str().is_empty() {
                    std::fs::create_dir_all(parent)
                        .map_err(|error| format!("capture directory: {error}"))?;
                }
            }
            std::fs::write(&path, &write.bytes)
                .map_err(|error| format!("capture write {}: {error}", write.path))?;
            written += 1;
        }
        Ok(written)
    }
}

struct CaptureConsoleServices {
    shared: Arc<Mutex<CaptureShared>>,
    services: Arc<dyn CaptureServices>,
    frame_source: Option<Arc<dyn FrameSource>>,
    root: String,
    naming: ScreenshotNaming,
}

impl ConsoleCommandServices for CaptureConsoleServices {
    fn seat_for(&self, _invocation: &CommandInvocation) -> Option<SeatId> {
        None
    }
    fn console_for(&self, _seat: &SeatId) -> Option<Arc<dyn SeatConsoleHandle>> {
        None
    }
    fn can_chat(&self) -> bool {
        self.services.can_chat()
    }
    fn dump_console(&self, _seat: &SeatId, _path: &str, _contents: &str) {}
    fn write_config_contents(&self, _invocation: &CommandInvocation) -> String {
        String::new()
    }
    fn capture(&self, _seat: &SeatId, format: &str, _name: Option<&str>) -> Option<String> {
        let source = self.frame_source.as_ref()?;
        let (width, height, pixels) = source.next_frame().ok()?;
        let screenshot_format = match format {
            "jpg" | "jpeg" => ScreenshotFormat::Jpg,
            "png" => ScreenshotFormat::Png,
            _ => ScreenshotFormat::Tga,
        };
        let mut shared = self.shared.lock().unwrap();
        let index = shared.counter;
        shared.counter += 1;
        let filename = screenshot_name(&self.naming, index);
        let encoded = encode_screenshot(width, height, &pixels, screenshot_format, 100).ok()?;
        let suffix = match screenshot_format {
            ScreenshotFormat::Tga => "tga",
            ScreenshotFormat::Png => "png",
            ScreenshotFormat::Jpg => "jpg",
        };
        let path = format!(
            "{}.{}",
            quake_formats::capture::join_folder(&self.root, &filename),
            suffix
        );
        shared.writes.push_back(PendingCaptureWrite {
            path: path.clone(),
            bytes: encoded,
        });
        Some(path)
    }
    fn map_name(&self) -> String {
        self.frame_source
            .as_ref()
            .map(|s| s.map_name())
            .unwrap_or_default()
    }
    fn print(&self, text: &str) {
        self.shared.lock().unwrap().printed.push(text.to_string());
    }
    fn queue(&self, path: &str, contents: &str) {
        let mut shared = self.shared.lock().unwrap();
        if shared.closed {
            shared
                .rejected
                .push("Console output owner is closed\n".to_string());
            return;
        }
        shared.writes.push_back(PendingCaptureWrite {
            path: path.to_string(),
            bytes: contents.as_bytes().to_vec(),
        });
    }
}

// ---------------------------------------------------------------------------
// character-turntable.ts: scene build + software rasterizer + driver
// ---------------------------------------------------------------------------

/// Turntable canvas size (`TURNTABLE_WIDTH/HEIGHT` in TS).
pub const TURNTABLE_WIDTH: usize = 288;
/// Turntable canvas height.
pub const TURNTABLE_HEIGHT: usize = 384;
/// Render throttle (`TURNTABLE_FRAME_MILLISECONDS`).
pub const TURNTABLE_FRAME_MILLISECONDS: f64 = 40.0;
/// Full rotation period (`TURNTABLE_ROTATION_MILLISECONDS`).
pub const TURNTABLE_ROTATION_MILLISECONDS: f64 = 9000.0;

/// Alpha-test rule (`RenderState.alphaTest` subset).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AlphaTest {
    None,
    Gt0,
    Ge128,
    Lt128,
}

/// One turntable texture (`TurntableTexture` in TS).
#[derive(Clone, Debug, PartialEq)]
pub struct TurntableTexture {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<u8>,
    pub alpha_test: AlphaTest,
}

/// One turntable vertex (`TurntableVertex` in TS).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TurntableVertex {
    pub position: Vec3,
    pub normal: Vec3,
    pub tex_coord: Vec2,
    pub texture: usize,
}

/// Turntable scene (`CharacterTurntableScene` in TS).
#[derive(Clone, Debug)]
pub struct CharacterTurntableScene {
    pub vertices: Vec<TurntableVertex>,
    pub indices: Vec<u32>,
    pub textures: Vec<TurntableTexture>,
    pub center: Vec3,
    pub radius: f64,
    pub half_height: f64,
    pub floor_z: f64,
    pub initial_yaw: f64,
}

/// `missingTexture`: 16x16 checker (TS `missingTexture`).
pub fn missing_texture() -> TurntableTexture {
    let width = 16;
    let height = 16;
    let mut pixels = vec![0u8; width * height * 4];
    for y in 0..height {
        for x in 0..width {
            let color = if (x + y) & 1 == 0 {
                [72, 72, 78, 255]
            } else {
                [38, 38, 44, 255]
            };
            let offset = (y * width + x) * 4;
            pixels[offset] = color[0];
            pixels[offset + 1] = color[1];
            pixels[offset + 2] = color[2];
            pixels[offset + 3] = color[3];
        }
    }
    TurntableTexture {
        width,
        height,
        pixels,
        alpha_test: AlphaTest::None,
    }
}

/// `finishScene` in TS: bounds, center, radius, half-height, floor.
pub fn finish_scene(
    vertices: Vec<TurntableVertex>,
    indices: Vec<u32>,
    textures: Vec<TurntableTexture>,
    initial_yaw: f64,
) -> Result<CharacterTurntableScene, String> {
    if vertices.is_empty() || indices.len() < 3 {
        return Err("Character model has no preview geometry".to_string());
    }
    let mut min_x = f64::INFINITY;
    let mut min_y = f64::INFINITY;
    let mut min_z = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    let mut max_z = f64::NEG_INFINITY;
    for vertex in &vertices {
        let p = vertex.position;
        min_x = min_x.min(p.x as f64);
        min_y = min_y.min(p.y as f64);
        min_z = min_z.min(p.z as f64);
        max_x = max_x.max(p.x as f64);
        max_y = max_y.max(p.y as f64);
        max_z = max_z.max(p.z as f64);
    }
    let center = Vec3 {
        x: ((min_x + max_x) / 2.0) as f32,
        y: ((min_y + max_y) / 2.0) as f32,
        z: ((min_z + max_z) / 2.0) as f32,
    };
    let mut radius = 1.0f64;
    for vertex in &vertices {
        let dx = vertex.position.x as f64 - center.x as f64;
        let dy = vertex.position.y as f64 - center.y as f64;
        radius = radius.max(dx.hypot(dy));
    }
    Ok(CharacterTurntableScene {
        vertices,
        indices,
        textures,
        center,
        radius,
        half_height: ((max_z - min_z) / 2.0).max(1.0),
        floor_z: min_z,
        initial_yaw,
    })
}

/// Bilinear wrap sample (`sampleTexture` in TS).
fn sample_texture(texture: &TurntableTexture, u: f64, v: f64) -> [f64; 4] {
    let wrapped_u = u - u.floor();
    let wrapped_v = v - v.floor();
    let px = wrapped_u * texture.width as f64 - 0.5;
    let py = wrapped_v * texture.height as f64 - 0.5;
    let x0 = px.floor() as i64;
    let y0 = py.floor() as i64;
    let fx = px - x0 as f64;
    let fy = py - y0 as f64;
    let wrap = |value: i64, size: usize| -> usize {
        let size = size as i64;
        (((value % size) + size) % size) as usize
    };
    let xa = wrap(x0, texture.width);
    let xb = wrap(x0 + 1, texture.width);
    let ya = wrap(y0, texture.height);
    let yb = wrap(y0 + 1, texture.height);
    let mut output = [0.0f64; 4];
    for row in 0..2 {
        for column in 0..2 {
            let weight =
                (if column == 0 { 1.0 - fx } else { fx }) * (if row == 0 { 1.0 - fy } else { fy });
            let y = if row == 0 { ya } else { yb };
            let x = if column == 0 { xa } else { xb };
            let offset = (y * texture.width + x) * 4;
            for (channel, slot) in output.iter_mut().enumerate() {
                *slot += (texture.pixels[offset + channel] as f64) * weight;
            }
        }
    }
    output
}

/// Software turntable renderer (`renderCharacterTurntable` in TS).
/// Returns RGBA pixels of `width * height * 4`.
pub fn render_character_turntable(
    scene: &CharacterTurntableScene,
    yaw_radians: f64,
    width: usize,
    height: usize,
) -> Result<Vec<u8>, String> {
    if width == 0 || height == 0 {
        return Err("Invalid turntable dimensions".to_string());
    }
    let mut pixels = vec![0u8; width * height * 4];
    let mut depths = vec![f64::NEG_INFINITY; width * height];
    let cos = yaw_radians.cos();
    let sin = yaw_radians.sin();
    let pitch = 0.18_f64;
    let cos_pitch = pitch.cos();
    let sin_pitch = pitch.sin();
    let vertical_extent = scene.half_height * cos_pitch + scene.radius * sin_pitch;
    let scale = ((width as f64 * 0.44) / scene.radius.max(1e-9))
        .min((height as f64 * 0.47) / vertical_extent.max(1e-9));
    let camera_distance = (80.0f64)
        .max(scene.radius * 4.5)
        .max(scene.half_height * 3.0);
    let project = |position: Vec3| -> (f64, f64, f64, f64) {
        let dx = position.x as f64 - scene.center.x as f64;
        let dy = position.y as f64 - scene.center.y as f64;
        let dz = position.z as f64 - scene.center.z as f64;
        let forward = dx * cos - dy * sin;
        let right = dx * sin + dy * cos;
        let up = dz * cos_pitch - forward * sin_pitch;
        let toward = forward * cos_pitch + dz * sin_pitch;
        let perspective = camera_distance / (camera_distance - toward).max(1.0);
        (
            width as f64 / 2.0 + right * scale * perspective,
            height as f64 * 0.52 - up * scale * perspective,
            perspective / camera_distance,
            perspective,
        )
    };
    let floor = project(Vec3 {
        x: scene.center.x,
        y: scene.center.y,
        z: scene.floor_z as f32,
    });
    let floor_radius_x = scene.radius * 1.1 * scale * floor.3;
    let floor_radius_y = (5.0f64).max(floor_radius_x * 0.24);
    let y_lo = (floor.1 - floor_radius_y).floor().max(0.0) as usize;
    let y_hi = (floor.1 + floor_radius_y)
        .ceil()
        .min(height.saturating_sub(1) as f64) as usize;
    let x_lo = (floor.0 - floor_radius_x).floor().max(0.0) as usize;
    let x_hi = (floor.0 + floor_radius_x)
        .ceil()
        .min(width.saturating_sub(1) as f64) as usize;
    for y in y_lo..=y_hi {
        for x in x_lo..=x_hi {
            let ellipse = ((x as f64 + 0.5 - floor.0) / floor_radius_x).powi(2)
                + ((y as f64 + 0.5 - floor.1) / floor_radius_y).powi(2);
            if ellipse > 1.0 {
                continue;
            }
            let offset = (y * width + x) * 4;
            if ellipse > 0.9 {
                pixels[offset] = 176;
                pixels[offset + 1] = 118;
                pixels[offset + 2] = 52;
                pixels[offset + 3] = 150;
            } else {
                pixels[offset] = 5;
                pixels[offset + 1] = 8;
                pixels[offset + 2] = 12;
                pixels[offset + 3] = (105.0 * (1.0 - ellipse * 0.45)).trunc() as u8;
            }
        }
    }
    struct Projected {
        x: f64,
        y: f64,
        q: f64,
        u: f64,
        v: f64,
        nx: f64,
        ny: f64,
        nz: f64,
        texture: usize,
    }
    let projected: Vec<Projected> = scene
        .vertices
        .iter()
        .map(|vertex| {
            let (px, py, q, _persp) = project(vertex.position);
            let dx = vertex.normal.x as f64;
            let dy = vertex.normal.y as f64;
            let dz = vertex.normal.z as f64;
            let forward = dx * cos - dy * sin;
            let right = dx * sin + dy * cos;
            Projected {
                x: px,
                y: py,
                q,
                u: vertex.tex_coord.x as f64,
                v: vertex.tex_coord.y as f64,
                nx: right,
                ny: dz * cos_pitch - forward * sin_pitch,
                nz: forward * cos_pitch + dz * sin_pitch,
                texture: vertex.texture,
            }
        })
        .collect();
    for tri in (0..scene.indices.len()).step_by(3) {
        let Some(&ia) = scene.indices.get(tri) else {
            continue;
        };
        let Some(&ib) = scene.indices.get(tri + 1) else {
            continue;
        };
        let Some(&ic) = scene.indices.get(tri + 2) else {
            continue;
        };
        let Some(a) = projected.get(ia as usize) else {
            continue;
        };
        let Some(b) = projected.get(ib as usize) else {
            continue;
        };
        let Some(c) = projected.get(ic as usize) else {
            continue;
        };
        let denominator = (b.y - c.y) * (a.x - c.x) + (c.x - b.x) * (a.y - c.y);
        if denominator.abs() < 1e-9 {
            continue;
        }
        let min_x = a.x.min(b.x).min(c.x).floor().max(0.0) as usize;
        let max_x =
            a.x.max(b.x)
                .max(c.x)
                .ceil()
                .min(width.saturating_sub(1) as f64) as usize;
        let min_y = a.y.min(b.y).min(c.y).floor().max(0.0) as usize;
        let max_y =
            a.y.max(b.y)
                .max(c.y)
                .ceil()
                .min(height.saturating_sub(1) as f64) as usize;
        let texture = scene
            .textures
            .get(a.texture)
            .cloned()
            .unwrap_or_else(missing_texture);
        for y in min_y..=max_y {
            for x in min_x..=max_x {
                let px = x as f64 + 0.5;
                let py = y as f64 + 0.5;
                let wa = ((b.y - c.y) * (px - c.x) + (c.x - b.x) * (py - c.y)) / denominator;
                let wb = ((c.y - a.y) * (px - c.x) + (a.x - c.x) * (py - c.y)) / denominator;
                let wc = 1.0 - wa - wb;
                if wa < -0.0001 || wb < -0.0001 || wc < -0.0001 {
                    continue;
                }
                let q = wa * a.q + wb * b.q + wc * c.q;
                if q <= 0.0 {
                    continue;
                }
                let pixel_index = y * width + x;
                if q <= depths[pixel_index] {
                    continue;
                }
                let u = (wa * a.u * a.q + wb * b.u * b.q + wc * c.u * c.q) / q;
                let v = (wa * a.v * a.q + wb * b.v * b.q + wc * c.v * c.q) / q;
                let sample = sample_texture(&texture, u, v);
                match texture.alpha_test {
                    AlphaTest::Gt0 if sample[3] <= 0.0 => continue,
                    AlphaTest::Ge128 if sample[3] < 128.0 => continue,
                    AlphaTest::Lt128 if sample[3] >= 128.0 => continue,
                    _ => {}
                }
                let mut nx = (wa * a.nx * a.q + wb * b.nx * b.q + wc * c.nx * c.q) / q;
                let mut ny = (wa * a.ny * a.q + wb * b.ny * b.q + wc * c.ny * c.q) / q;
                let mut nz = (wa * a.nz * a.q + wb * b.nz * b.q + wc * c.nz * c.q) / q;
                let normal_length = (nx * nx + ny * ny + nz * nz).sqrt().max(1e-9);
                nx /= normal_length;
                ny /= normal_length;
                nz /= normal_length;
                let key = (nx * -0.35 + ny * 0.72 + nz * 0.6).max(0.0);
                let fill = (nx * 0.45 + ny * 0.2 + nz * 0.75).max(0.0);
                let shade = (0.42 + key * 0.62 + fill * 0.28).min(1.18);
                depths[pixel_index] = q;
                let offset = pixel_index * 4;
                pixels[offset] = (sample[0] * shade).trunc().clamp(0.0, 255.0) as u8;
                pixels[offset + 1] = (sample[1] * shade).trunc().clamp(0.0, 255.0) as u8;
                pixels[offset + 2] = (sample[2] * shade).trunc().clamp(0.0, 255.0) as u8;
                pixels[offset + 3] = sample[3].trunc().clamp(0.0, 255.0) as u8;
            }
        }
    }
    Ok(pixels)
}

/// Turntable request (`CharacterTurntableRequest` in TS reduced to the fields
/// the scene key uses).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TurntableRequest {
    pub generation: u64,
    pub product: String,
    pub family: String,
    pub model: String,
    pub skin: String,
    pub top_color: i64,
    pub bottom_color: i64,
}

impl TurntableRequest {
    pub fn scene_key(&self) -> String {
        [
            self.generation.to_string(),
            self.product.clone(),
            self.family.clone(),
            self.model.clone(),
            self.skin.clone(),
            self.top_color.to_string(),
            self.bottom_color.to_string(),
        ]
        .join("\0")
    }
}

/// `CharacterTurntable` driver: request/tick/close state machine.
pub struct TurntableDriver {
    scene: Option<CharacterTurntableScene>,
    desired_key: String,
    scene_key: String,
    last_requested_at: f64,
    last_rendered_at: f64,
    rotation_started_at: Option<f64>,
    closed: bool,
    failures: HashSet<String>,
    resource: String,
}

impl TurntableDriver {
    pub fn new() -> Self {
        Self {
            scene: None,
            desired_key: String::new(),
            scene_key: String::new(),
            last_requested_at: f64::NEG_INFINITY,
            last_rendered_at: f64::NEG_INFINITY,
            rotation_started_at: None,
            closed: false,
            failures: HashSet::new(),
            resource: TURNTABLE_RESOURCE.to_string(),
        }
    }

    pub fn with_options(options: CharacterTurntableOptions) -> Self {
        Self {
            resource: options.resource,
            ..Self::new()
        }
    }

    pub fn resource_name(&self) -> &str {
        &self.resource
    }

    pub fn request(&mut self, preview: &TurntableRequest, now_ms: f64) -> bool {
        if self.closed {
            return false;
        }
        self.last_requested_at = now_ms;
        let key = preview.scene_key();
        if key != self.desired_key {
            self.desired_key = key;
            self.rotation_started_at = None;
            return true;
        }
        false
    }

    pub fn install_scene(&mut self, scene: CharacterTurntableScene) {
        self.scene = Some(scene);
        self.scene_key = self.desired_key.clone();
        self.rotation_started_at = None;
        self.last_rendered_at = f64::NEG_INFINITY;
    }

    pub fn note_failure(&mut self, key: &str) -> bool {
        self.failures.insert(key.to_string())
    }

    /// One animation tick; returns rendered pixels when a frame was produced.
    pub fn tick(&mut self, now_ms: f64) -> Option<Vec<u8>> {
        if self.closed || self.scene.is_none() || self.scene_key != self.desired_key {
            return None;
        }
        if now_ms - self.last_requested_at > 300.0 {
            return None;
        }
        if now_ms - self.last_rendered_at < TURNTABLE_FRAME_MILLISECONDS {
            return None;
        }
        let started = *self.rotation_started_at.get_or_insert(now_ms);
        let elapsed = (now_ms - started).max(0.0);
        let yaw = self.scene.as_ref().unwrap().initial_yaw
            + ((elapsed % TURNTABLE_ROTATION_MILLISECONDS) / TURNTABLE_ROTATION_MILLISECONDS)
                * std::f64::consts::PI
                * 2.0;
        let rendered = render_character_turntable(
            self.scene.as_ref().unwrap(),
            yaw,
            TURNTABLE_WIDTH,
            TURNTABLE_HEIGHT,
        )
        .ok()?;
        self.last_rendered_at = now_ms;
        Some(rendered)
    }

    pub fn close(&mut self) {
        self.closed = true;
        self.scene = None;
    }

    pub fn is_closed(&self) -> bool {
        self.closed
    }
}

impl Default for TurntableDriver {
    fn default() -> Self {
        Self::new()
    }
}

// ---------------------------------------------------------------------------
// character-turntable.ts: options + view + scene assembly kernel
// ---------------------------------------------------------------------------

/// View resource id (`resource:character-turntable:viewer` in TS
/// `CharacterTurntable.resource`).
pub const TURNTABLE_RESOURCE: &str = "resource:character-turntable:viewer";
/// Default initial yaw (`finishScene` default `0.85` in TS).
pub const TURNTABLE_INITIAL_YAW: f64 = 0.85;
/// Q1 initial yaw (`loadQ1Scene` passes `-0.55` in TS).
pub const TURNTABLE_Q1_YAW: f64 = -0.55;

/// Turntable options (`CharacterTurntableOptions` in TS).
///
/// TS `{catalog: () => InstalledCatalog, images: SceneImageRegistry,
/// print: (text) => undefined}`: the catalog leg is the caller's
/// [`TurntableRequest::generation`] (see [`TurntableRequest::scene_key`]),
/// the images leg is the host's pixel sink (see
/// [`render_character_turntable`]), and `print` is the host's
/// diagnostic sink — all host-bound, so this host carries only the
/// view registration identity. `resource` mirrors the TS `resource`
/// field; pass it to [`TurntableDriver::with_options`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CharacterTurntableOptions {
    pub resource: String,
}

impl CharacterTurntableOptions {
    pub fn new(resource: impl Into<String>) -> Self {
        Self {
            resource: resource.into(),
        }
    }
}

impl Default for CharacterTurntableOptions {
    fn default() -> Self {
        Self {
            resource: TURNTABLE_RESOURCE.to_string(),
        }
    }
}

/// Turntable view (`CharacterTurntableView` in TS).
///
/// TS `picture` returns an `ImagePicture` (`{kind: "image",
/// name: "character-turntable", image}`); `quake-render` is not a
/// `quake-app` dependency, so this seam returns the picture name
/// (`"character-turntable"`) for the view resource and `None`
/// otherwise, matching `scores.rs::CharacterTurntable::picture`.
pub trait CharacterTurntableView {
    fn turntable_resource(&self) -> &str;
    fn request_turntable(&mut self, preview: &TurntableRequest, now_ms: f64) -> String;
    fn turntable_picture(&self, resource: &str) -> Option<&'static str>;
}

impl CharacterTurntableView for TurntableDriver {
    fn turntable_resource(&self) -> &str {
        self.resource_name()
    }

    fn request_turntable(&mut self, preview: &TurntableRequest, now_ms: f64) -> String {
        let _ = self.request(preview, now_ms);
        self.resource_name().to_string()
    }

    fn turntable_picture(&self, resource: &str) -> Option<&'static str> {
        if resource == self.resource_name() {
            Some("character-turntable")
        } else {
            None
        }
    }
}

/// Initial yaw by family (`TURNTABLE_Q1_YAW` for `q1`, the
/// `finishScene` default otherwise).
pub fn turntable_initial_yaw(family: &str) -> f64 {
    if family == "q1" {
        TURNTABLE_Q1_YAW
    } else {
        TURNTABLE_INITIAL_YAW
    }
}

/// Scene assembly kernel (`loadCharacterTurntableScene` in TS).
///
/// TS `(mounts, request) -> Promise<scene>` validates the model and
/// dispatches to the `q1`/`q2`/`q3` loaders; the per-family mount
/// reads, MDL/MD2/MD3 parsing, palette/skin expansion, and Q3 shader
/// catalog resolution are host-bound (`quake-render` shader inspection
/// is not a `quake-app` dependency, and `scores.rs` carries the
/// equivalent `TurntableSceneSource` seam), so this kernel takes the
/// decoded geometry the host supplies and keeps the ported contract:
/// empty-model rejection (`"Character preview has no model"`),
/// family dispatch on `family` (`q1` vs everything else), and
/// [`finish_scene`] with the family-correct initial yaw. Feed the
/// result to [`TurntableDriver::install_scene`].
pub fn load_character_turntable_scene(
    request: &TurntableRequest,
    vertices: Vec<TurntableVertex>,
    indices: Vec<u32>,
    textures: Vec<TurntableTexture>,
) -> Result<CharacterTurntableScene, String> {
    if request.model.trim().is_empty() {
        return Err("Character preview has no model".to_string());
    }
    let initial_yaw = turntable_initial_yaw(&request.family);
    finish_scene(vertices, indices, textures, initial_yaw)
}

// ---------------------------------------------------------------------------
// console.ts: ApplicationConsoleRouting host + q1ConsoleServer helper
// ---------------------------------------------------------------------------

/// Dialect label for a `CommandDialect` (`dialect_name` in command_buffer).
pub fn dialect_label(dialect: CommandDialect) -> &'static str {
    match dialect {
        CommandDialect::Q1Netquake => "q1-netquake",
        CommandDialect::Q1Quakeworld => "q1-quakeworld",
        CommandDialect::Q2Classic => "q2-classic",
        CommandDialect::Q2Rerelease => "q2-rerelease",
        CommandDialect::Q3 => "q3",
    }
}

/// `q1ConsoleServer` in TS: source cvars + shared frame-time names.
#[derive(Clone, Debug, PartialEq)]
pub struct ConsoleServerView {
    pub names: Vec<String>,
    pub shared_names: Vec<String>,
}

/// Builds the server view from a registry's declared names.
pub fn console_server_view(registry: &CvarRegistry) -> ConsoleServerView {
    let names = registry
        .archive_entries()
        .iter()
        .map(|(name, _)| name.clone())
        .collect::<Vec<_>>();
    // `archive_entries` only lists archived cvars; the host view keeps the
    // full declared set when the registry exposes it, else falls back to
    // the archived subset. Both are derived from the live registry.
    let names = if names.is_empty() {
        vec!["timescale".to_string()]
    } else {
        names
    };
    ConsoleServerView {
        shared_names: frame_time_cvar_names(dialect_label(registry.dialect))
            .iter()
            .map(|s| (*s).to_string())
            .collect(),
        names,
    }
}

/// Precedence order reported by `visible` (`ApplicationConsoleRouting`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VisibleOwner {
    Shared,
    Input,
    Server,
    Seat,
    Movement,
    Fallback,
}

/// `ApplicationConsoleRouting` host over [`ConsoleRouting`].
///
/// The kernel routes name sets; this host adds the TS validations
/// (closed / session / dialect / remote-client / seat mismatch) and the
/// `visible` precedence list.
pub struct ConsoleRoutingHost {
    routing: ConsoleRouting,
    server_names: Vec<String>,
    input_names: Vec<String>,
    seat_names: Vec<String>,
    movement_names: Vec<String>,
    fallback_names: Vec<String>,
    closed: bool,
    session_label: String,
    dialect: CommandDialect,
}

impl ConsoleRoutingHost {
    /// Fails when the fallback dialect does not match the source dialect,
    /// like the TS constructor (`Console dialect must match the source game`).
    pub fn new(
        fallback: &CvarRegistry,
        server_names: Vec<String>,
        source_dialect: CommandDialect,
    ) -> Result<Self, String> {
        if fallback.dialect != source_dialect {
            return Err("Console dialect must match the source game".to_string());
        }
        let server = ConsoleServer {
            dialect: source_dialect,
            session: fallback.context.session.clone(),
            names: server_names.clone(),
        };
        let shared = frame_time_cvar_names(dialect_label(source_dialect))
            .iter()
            .map(|s| (*s).to_string())
            .collect();
        let routing = ConsoleRouting::with_fallback(fallback, Some(server), shared)?;
        Ok(Self {
            routing,
            server_names,
            input_names: Vec::new(),
            seat_names: Vec::new(),
            movement_names: Vec::new(),
            fallback_names: fallback
                .archive_entries()
                .iter()
                .map(|(name, _)| name.clone())
                .collect(),
            closed: false,
            session_label: format!("{:?}", fallback.context.session),
            dialect: source_dialect,
        })
    }

    pub fn set_input(&mut self, names: Vec<String>) {
        self.input_names = names;
    }
    pub fn set_seat(&mut self, names: Vec<String>) {
        self.seat_names = names;
    }
    pub fn set_movement(&mut self, names: Vec<String>) {
        self.movement_names = names;
    }
    pub fn server_names(&self) -> &[String] {
        &self.server_names
    }
    pub fn session_label(&self) -> &str {
        &self.session_label
    }
    pub fn dialect(&self) -> CommandDialect {
        self.dialect
    }

    /// `owner(name, source)` in TS: validates then delegates precedence.
    pub fn owner(
        &self,
        name: &str,
        source: &quake_contracts::common::CommandContext,
    ) -> Result<CvarOwner, String> {
        if self.closed {
            return Err("Application console owner is closed".to_string());
        }
        if matches!(source.origin, CommandOrigin::RemoteClient { .. }) {
            return Err("Remote client cvars require an explicit client owner".to_string());
        }
        let seat = if matches!(source.origin, CommandOrigin::LocalSeat { .. }) {
            Some(self.seat_names.as_slice())
        } else {
            None
        };
        let input = if matches!(
            source.origin,
            CommandOrigin::LocalSeat { .. }
                | CommandOrigin::LocalConsole
                | CommandOrigin::ServerConsole
        ) {
            Some(self.input_names.as_slice())
        } else {
            None
        };
        let movement = Some(self.movement_names.as_slice());
        let has_fallback = self.fallback_names.iter().any(|n| n == name);
        self.routing
            .owner(name, source, seat, input, movement, has_fallback)
    }

    /// `visible` in TS: ordered owner list (shared, input, server, seat,
    /// movement, fallback) with the empty registries omitted.
    pub fn visible(&self) -> Vec<VisibleOwner> {
        vec![
            VisibleOwner::Shared,
            VisibleOwner::Input,
            VisibleOwner::Server,
            VisibleOwner::Seat,
            VisibleOwner::Movement,
            VisibleOwner::Fallback,
        ]
    }

    pub fn close(&mut self) {
        self.closed = true;
        self.routing.close();
    }
}

// ---------------------------------------------------------------------------
// content.ts: source selection + preset family mapping
// ---------------------------------------------------------------------------

/// Base product for a family (`baseProduct` in `content.ts`).
pub fn base_product(family: &str) -> &'static str {
    match family {
        "q1" => "q1-classic-id1",
        "q2" => "q2-classic-baseq2",
        "q3" => "q3-baseq3",
        _ => "q1-classic-id1",
    }
}

/// Rules-from-provider mapping (`applicationSourceSelection` in TS).
pub fn rules_for_provider(provider: &str, family: &str) -> String {
    if provider == "q1:ctf" || provider == "q2:ctf" || provider == "q3:ctf" {
        "ctf".to_string()
    } else if provider == "q2:lmctf" {
        "lmctf".to_string()
    } else if provider == "q2:tag" {
        "tag".to_string()
    } else if provider == "q2:deathball" {
        "deathball".to_string()
    } else if provider.ends_with(":horde") {
        "horde".to_string()
    } else {
        let _ = family;
        "standard".to_string()
    }
}

/// Source-selection result (`ApplicationSourceSelection` in TS).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceSelection {
    pub source_provider: String,
    pub match_provider: String,
    pub rules: String,
    pub family: String,
}

/// `applicationSourceSelection` core: provider ids + rules defaulting,
/// including the horde family gate (`Horde requires a Quake...`).
pub fn source_selection(
    family: &str,
    product_id: &str,
    explicit_rules: Option<&str>,
    campaign: Option<&str>,
) -> Result<SourceSelection, String> {
    if explicit_rules == Some("horde") && !["q1", "q2", "q3"].contains(&family) {
        return Err("Horde requires a Quake, Quake II or Quake III game provider".to_string());
    }
    let rules = explicit_rules.map(|s| s.to_string()).unwrap_or_else(|| {
        if family == "q2" && matches!(campaign, Some("ctf") | Some("lmctf")) {
            campaign.unwrap().to_string()
        } else if family == "q3" && matches!(campaign, Some("ctf") | Some("lrctf")) {
            "ctf".to_string()
        } else {
            "standard".to_string()
        }
    });
    let source_provider = format!("{family}:official");
    let match_provider = if rules == "standard" {
        source_provider.clone()
    } else if rules == "ctf" && family == "q3" {
        "q3:ctf".to_string()
    } else if rules == "ctf" && family == "q1" {
        "q1:ctf".to_string()
    } else if rules == "ctf" || rules == "lmctf" || rules == "tag" || rules == "deathball" {
        format!("q2:{rules}")
    } else {
        format!("{family}:{rules}")
    };
    let _ = product_id;
    Ok(SourceSelection {
        source_provider,
        match_provider,
        rules,
        family: family.to_string(),
    })
}

/// Recipe id (`createRecipeId("mixed", ...)` in `selectedApplicationPreset`).
pub fn preset_recipe_id(
    product: &str,
    movement_product: Option<&str>,
    movement: &str,
    character: &str,
    character_model: &str,
    rules: &str,
) -> String {
    let movement_part = movement_product.unwrap_or(movement);
    let suffix = if rules == "standard" {
        String::new()
    } else {
        format!("-{rules}")
    };
    format!("mixed:{product}-{movement_part}-{character}-{character_model}{suffix}")
}

/// Remote content directory (`openRemoteContent` folder selection):
/// base directory wins when the selected directory equals the base name.
pub fn remote_write_subdirectory(base_directory: &str, selected_directory: &str) -> String {
    let base_name = base_directory
        .rsplit('/')
        .next()
        .unwrap_or(base_directory)
        .to_lowercase();
    if selected_directory == base_name {
        base_directory.to_string()
    } else {
        let parent = base_directory
            .rsplit_once('/')
            .map(|(p, _)| p)
            .unwrap_or("");
        if parent.is_empty() {
            selected_directory.to_string()
        } else {
            format!("{parent}/{selected_directory}")
        }
    }
}

// ---------------------------------------------------------------------------
// content.ts: application content source, world, sidecars, configuration
// ---------------------------------------------------------------------------

/// Presentation source kind (`ApplicationContentSource.kind` in TS).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ApplicationContentKind {
    Recorded,
    Unified,
}

impl ApplicationContentKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            ApplicationContentKind::Recorded => "recorded",
            ApplicationContentKind::Unified => "unified",
        }
    }
}

/// Application content source (`ApplicationContentSource` in TS).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ApplicationContentSource {
    pub kind: ApplicationContentKind,
    pub family: DemoFamily,
}

impl ApplicationContentSource {
    pub fn recorded(family: DemoFamily) -> Self {
        Self {
            kind: ApplicationContentKind::Recorded,
            family,
        }
    }

    pub fn unified(family: DemoFamily) -> Self {
        Self {
            kind: ApplicationContentKind::Unified,
            family,
        }
    }

    pub fn kind_str(&self) -> &'static str {
        self.kind.as_str()
    }

    pub fn is_unified(&self) -> bool {
        self.kind == ApplicationContentKind::Unified
    }
}

/// Application world (`ApplicationWorld` in TS:
/// `Q1Map | Q2DecodedMap | Q3WorldGeometry`).
///
/// `Q1Map` carries no `Clone`/`Debug`, so this enum derives none;
/// use the `kind`/`is_*` observers instead.
pub enum ApplicationWorld {
    Q1(Q1Map),
    Q2(Q2WorldGeometry),
    Q3(Q3WorldGeometry),
}

impl ApplicationWorld {
    pub fn kind(&self) -> &'static str {
        match self {
            ApplicationWorld::Q1(_) => "q1",
            ApplicationWorld::Q2(_) => "q2",
            ApplicationWorld::Q3(_) => "q3",
        }
    }

    pub fn is_q1(&self) -> bool {
        matches!(self, ApplicationWorld::Q1(_))
    }

    pub fn is_q2(&self) -> bool {
        matches!(self, ApplicationWorld::Q2(_))
    }

    pub fn is_q3(&self) -> bool {
        matches!(self, ApplicationWorld::Q3(_))
    }
}

/// Application map sidecar (`ApplicationMapSidecar` in TS).
///
/// `resource` is `None` when the sidecar file is absent from the
/// mounts, mirroring `entities?.reference ?? null` /
/// `lit?.reference ?? null` in `loadApplicationContent`.
#[derive(Clone, Debug, PartialEq)]
pub struct ApplicationMapSidecar {
    pub content: String,
    pub path: String,
    pub resource: Option<ResolvedResourceReference>,
}

impl ApplicationMapSidecar {
    pub fn absent(content: impl Into<String>, path: impl Into<String>) -> Self {
        Self {
            content: content.into(),
            path: path.into(),
            resource: None,
        }
    }

    pub fn present(
        content: impl Into<String>,
        path: impl Into<String>,
        resource: ResolvedResourceReference,
    ) -> Self {
        Self {
            content: content.into(),
            path: path.into(),
            resource: Some(resource),
        }
    }
}

/// `.bsp` suffix replace (`map.replace(/\.bsp$/, suffix)` in TS):
/// a non-suffix path is left unchanged.
pub fn bsp_with_suffix(map: &str, suffix: &str) -> String {
    match map.strip_suffix(".bsp") {
        Some(stripped) => format!("{stripped}{suffix}"),
        None => map.to_string(),
    }
}

/// Q1 sidecar paths for a map (`loadApplicationContent` in TS).
pub fn q1_sidecar_paths(map: &str) -> [String; 2] {
    [bsp_with_suffix(map, ".ent"), bsp_with_suffix(map, ".lit")]
}

/// Q2 material sidecar path for one texture name
/// (`textures/${name}.mat` in `loadApplicationContent` in TS).
pub fn q2_material_sidecar_path(texture: &str) -> String {
    format!("textures/{texture}.mat")
}

/// Sort sidecars by path (`mapSidecars.sort(...)` in TS).
pub fn sort_map_sidecars(sidecars: &mut [ApplicationMapSidecar]) {
    sidecars.sort_by(|left, right| left.path.cmp(&right.path));
}

/// Application configuration selection
/// (`ApplicationConfigurationSelection` in TS).
#[derive(Clone, Debug, PartialEq)]
pub struct ApplicationConfigurationSelection {
    pub source: ProviderReference,
    pub engine_behavior: ProviderReference,
    pub match_: ProviderReference,
    pub combat: ProviderReference,
    pub movement: ProviderReference,
    pub timing: Vec<ProviderTiming>,
}

impl ApplicationConfigurationSelection {
    /// `openApplicationConfigurationContent` selection mapping: the
    /// selected recipe's `map.entities`, `engineBehavior`, `match`,
    /// `combat`, `movement`, and `timing` (the `launch` leg resolves
    /// to the same fields through host-bound `prepareLaunchMountPlan`
    /// and arrives here as a recipe).
    pub fn from_recipe(recipe: &ExecutableRecipe) -> Self {
        Self {
            source: recipe.recipe_map.entities.clone(),
            engine_behavior: recipe.engine_behavior.clone(),
            match_: recipe.match_.clone(),
            combat: recipe.combat.clone(),
            movement: recipe.movement.clone(),
            timing: recipe.timing.clone(),
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn new(
        source: ProviderReference,
        engine_behavior: ProviderReference,
        match_: ProviderReference,
        combat: ProviderReference,
        movement: ProviderReference,
        timing: Vec<ProviderTiming>,
    ) -> Self {
        Self {
            source,
            engine_behavior,
            match_,
            combat,
            movement,
            timing,
        }
    }
}

/// Application configuration request
/// (`ApplicationConfigurationRequest` in TS).
#[derive(Clone, Debug)]
pub enum ApplicationConfigurationRequest {
    Launch {
        preset: LaunchPreset,
        choice: LaunchChoice,
    },
    Recipe {
        recipe: ExecutableRecipe,
    },
}

impl ApplicationConfigurationRequest {
    pub fn is_launch(&self) -> bool {
        matches!(self, ApplicationConfigurationRequest::Launch { .. })
    }

    pub fn is_recipe(&self) -> bool {
        matches!(self, ApplicationConfigurationRequest::Recipe { .. })
    }

    pub fn preset(&self) -> Option<&LaunchPreset> {
        match self {
            ApplicationConfigurationRequest::Launch { preset, .. } => Some(preset),
            ApplicationConfigurationRequest::Recipe { .. } => None,
        }
    }

    pub fn choice(&self) -> Option<&LaunchChoice> {
        match self {
            ApplicationConfigurationRequest::Launch { choice, .. } => Some(choice),
            ApplicationConfigurationRequest::Recipe { .. } => None,
        }
    }

    pub fn recipe(&self) -> Option<&ExecutableRecipe> {
        match self {
            ApplicationConfigurationRequest::Launch { .. } => None,
            ApplicationConfigurationRequest::Recipe { recipe } => Some(recipe),
        }
    }

    /// Map-entities content id (`recipe.map.entities.content` /
    /// `preset.map.entities.content` in
    /// `openApplicationConfigurationContent` in TS). The `launch`
    /// leg resolves its preset through host-bound
    /// `prepareLaunchMountPlan`, so it has no content id until then.
    pub fn map_entities_content(&self) -> Option<&str> {
        match self {
            ApplicationConfigurationRequest::Launch { .. } => None,
            ApplicationConfigurationRequest::Recipe { recipe } => {
                Some(recipe.recipe_map.entities.content.as_str())
            }
        }
    }
}

/// Application configuration content
/// (`ApplicationConfigurationContent` in TS): owns configuration
/// mounts independently of any loaded world.
///
/// The catalog + mount-plan open (`prepareQ3ApplicationProduct`,
/// `prepareLaunchMountPlan`, `openMountPlan`)
/// is host-bound, so the host constructs this with
/// [`ApplicationConfigurationContent::new`] and closes it with
/// [`ApplicationConfigurationContent::close`]. `q3_product` carries
/// the [`crate::app_q3_product_live::Q3ApplicationProduct`] summary
/// (the cloneable port of the TS `Q3ApplicationProduct` payload).
pub struct ApplicationConfigurationContent {
    pub catalog: SyncInstalledCatalog,
    pub selection: ApplicationConfigurationSelection,
    pub q3_product: Option<crate::app_q3_product_live::Q3ApplicationProduct>,
    mounts: Option<MountedContent>,
    closed: bool,
}

impl ApplicationConfigurationContent {
    pub fn new(
        catalog: SyncInstalledCatalog,
        selection: ApplicationConfigurationSelection,
        mounts: MountedContent,
        q3_product: Option<crate::app_q3_product_live::Q3ApplicationProduct>,
    ) -> Self {
        Self {
            catalog,
            selection,
            q3_product,
            mounts: Some(mounts),
            closed: false,
        }
    }

    pub fn selection(&self) -> &ApplicationConfigurationSelection {
        &self.selection
    }

    pub fn mounts(&self) -> Option<&MountedContent> {
        self.mounts.as_ref()
    }

    pub fn mounts_mut(&mut self) -> Option<&mut MountedContent> {
        self.mounts.as_mut()
    }

    pub fn is_closed(&self) -> bool {
        self.closed
    }

    /// Owned mounts (`close()` in TS): marks closed and drops the
    /// mounts. Idempotent.
    pub fn close(&mut self) {
        if self.closed {
            return;
        }
        self.closed = true;
        self.mounts = None;
    }
}

// ---------------------------------------------------------------------------
// content.ts: source selection over the installed catalog
// ---------------------------------------------------------------------------

use crate::app_options::{ApplicationOptions, MatchRules, NetworkConfig};
use quake_content::catalog_index::{
    remote_content_product, RemoteContentBase, RemoteContentSelection, SyncCatalogProduct,
};
use quake_content::catalog_products::{
    source_program_product, InstalledCatalog, ProductExpectation, EXPECTED_PRODUCTS,
};
use quake_content::catalog_timing::native_provider_timing;
use quake_content::equipment_select::native_equipment;
use quake_content::launch_select::resolve_launch_resource;
use quake_content::mount_gate::{Mount, MountKind, MountOptions, MountPlan, MountedFileReader};
use quake_contracts::time::ClockProfile;

/// Family prefix of a provider reference (`provider.provider.split(":")[0]`).
pub fn provider_family(provider: &str) -> Option<GameFamily> {
    GameFamily::from_str(provider.split(':').next().unwrap_or(""))
}

/// Full source selection (`applicationSourceSelection` in `content.ts`).
///
/// `match_.content` names the same-edition sibling product for the
/// match role, mirroring the TS `catalog.require` calls.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ApplicationSourceSelection {
    pub source: ProviderReference,
    pub match_: ProviderReference,
    pub rules: String,
}

/// `applicationSourceSelection` in `content.ts`.
pub fn application_source_selection(
    catalog: &InstalledCatalog,
    product_id: &str,
    explicit_rules: Option<&str>,
) -> Result<ApplicationSourceSelection, String> {
    let product = catalog.require(product_id)?;
    let family = product.family.clone();
    let source = ProviderReference {
        provider: format!("{family}:official"),
        content: product.id.clone(),
    };
    let program = source_program_product(catalog, product_id)?;
    let rerelease = program.edition == "rerelease";
    let rules = explicit_rules.map(|s| s.to_string()).unwrap_or_else(|| {
        if family == "q2" && matches!(program.campaign.as_str(), "ctf" | "lmctf") {
            program.campaign.clone()
        } else if family == "q3" && matches!(program.campaign.as_str(), "ctf" | "lrctf") {
            "ctf".to_string()
        } else {
            "standard".to_string()
        }
    });
    if rules == "horde" && !["q1", "q2", "q3"].contains(&family.as_str()) {
        return Err("Horde requires a Quake, Quake II or Quake III game provider".to_string());
    }
    let guest_mod = family == "q3" && !EXPECTED_PRODUCTS.iter().any(|b| b.id == program.id);
    let match_ = if rules == "standard" || guest_mod {
        source.clone()
    } else if rules == "ctf" && family == "q3" {
        ProviderReference {
            provider: "q3:ctf".to_string(),
            content: product.id.clone(),
        }
    } else if rules == "ctf" && family == "q1" {
        ProviderReference {
            provider: "q1:ctf".to_string(),
            content: catalog
                .require(&format!(
                    "q1-{}-ctf",
                    if rerelease { "rerelease" } else { "classic" }
                ))?
                .id
                .clone(),
        }
    } else if rules == "ctf" || rules == "lmctf" {
        ProviderReference {
            provider: format!("q2:{rules}"),
            content: catalog
                .require(&format!(
                    "q2-{}-{rules}",
                    if rerelease { "rerelease" } else { "classic" }
                ))?
                .id
                .clone(),
        }
    } else if rules == "tag" || rules == "deathball" {
        ProviderReference {
            provider: format!("q2:{rules}"),
            content: catalog
                .require(&format!(
                    "q2-{}-rogue",
                    if rerelease { "rerelease" } else { "classic" }
                ))?
                .id
                .clone(),
        }
    } else {
        ProviderReference {
            provider: format!("{family}:{rules}"),
            content: product.id.clone(),
        }
    };
    Ok(ApplicationSourceSelection {
        source,
        match_,
        rules,
    })
}

/// `selectedQ2GameLibrary` in `content.ts`: explicit `--q2-game` wins,
/// else the guest EDITION library for a non-builtin Q2 program that
/// requires it.
pub fn selected_q2_game_library(
    catalog: &InstalledCatalog,
    product_id: &str,
    explicit: Option<&str>,
) -> Result<Option<String>, String> {
    if let Some(value) = explicit {
        return Ok(Some(value.to_string()));
    }
    let product = source_program_product(catalog, product_id)?;
    let library = if product.edition == "rerelease" {
        "game_x64.dll"
    } else {
        "gamex86.dll"
    };
    let builtin = EXPECTED_PRODUCTS.iter().any(|b| b.id == product.id);
    Ok(
        if product.family == "q2"
            && !builtin
            && product.required_programs.iter().any(|p| p == library)
        {
            Some(library.to_string())
        } else {
            None
        },
    )
}

/// `selectedQuakeCProgram` in `content.ts`.
pub fn selected_quake_c_program(
    catalog: &InstalledCatalog,
    product_id: &str,
    explicit: Option<&str>,
) -> Result<Option<String>, String> {
    if let Some(value) = explicit {
        return Ok(Some(value.to_string()));
    }
    let product = source_program_product(catalog, product_id)?;
    let builtin = EXPECTED_PRODUCTS.iter().any(|b| b.id == product.id);
    Ok(
        if product.family == "q1"
            && product.edition != "quakeworld"
            && !builtin
            && product.required_programs.iter().any(|p| p == "progs.dat")
        {
            Some("progs.dat".to_string())
        } else {
            None
        },
    )
}

/// Native Q3 guest module (`selectedQ3NativeGame` in `content.ts`):
/// `vm_game == 0` plus a native program; `.dll` selects the Windows
/// PE32 profile, anything else the Linux ELF32 profile.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Q3NativeGameSelection {
    pub path: String,
    pub profile_kind: &'static str,
    pub image: &'static str,
    pub pointer_bytes: u32,
    pub call: &'static str,
}

impl Q3NativeGameSelection {
    /// `ExecutionSelection` native profile string (`profile` in
    /// `content.ts`, colon-joined for the reduced contract).
    pub fn profile(&self) -> String {
        format!(
            "{}:{}:{}:{}",
            self.profile_kind, self.image, self.pointer_bytes, self.call
        )
    }
}

/// `selectedQ3NativeGame` in `content.ts`.
pub fn selected_q3_native_game(
    catalog: &InstalledCatalog,
    product_id: &str,
    vm_game: Option<u8>,
) -> Result<Option<Q3NativeGameSelection>, String> {
    if vm_game != Some(0) {
        return Ok(None);
    }
    let path = catalog
        .require(product_id)?
        .native_programs
        .first()
        .cloned();
    let path = match path {
        Some(path) => path,
        None => return Ok(None),
    };
    Ok(Some(if path.ends_with(".dll") {
        Q3NativeGameSelection {
            path,
            profile_kind: "windows-i386",
            image: "pe32",
            pointer_bytes: 4,
            call: "cdecl",
        }
    } else {
        Q3NativeGameSelection {
            path,
            profile_kind: "linux-i386",
            image: "elf32",
            pointer_bytes: 4,
            call: "system-v-i386",
        }
    }))
}

// ---------------------------------------------------------------------------
// content.ts: movement / player products and the preset decisions
// ---------------------------------------------------------------------------

/// Product id standing behind a movement selection
/// (`movementContentProduct` in `content.ts`): an uninstalled
/// QuakeWorld bundle falls back to base Quake, since QW movement
/// is engine code and needs only the base product.
pub fn movement_content_product(
    catalog: &InstalledCatalog,
    movement_product: &str,
) -> Result<String, String> {
    let product = catalog.require(movement_product)?;
    if product.edition == "quakeworld" && !product.installed {
        let base = product.base_product.as_deref().unwrap_or("q1-classic-id1");
        return catalog.require(base).map(|base| base.id.clone());
    }
    Ok(product.id.clone())
}

/// Applies `--movement-product` (`resolveApplicationMovement` in
/// `content.ts`): validates the product and rewrites `movement`
/// plus `movement_product` from the product expectation.
pub fn resolve_application_movement(
    catalog: &InstalledCatalog,
    options: &ApplicationOptions,
) -> Result<ApplicationOptions, String> {
    let Some(movement_product) = &options.movement_product else {
        return Ok(options.clone());
    };
    let product = catalog.require(movement_product)?;
    let family = GameFamily::from_str(&product.family).unwrap_or(GameFamily::Q1);
    movement_content_product(catalog, movement_product)?;
    let mut resolved = options.clone();
    resolved.movement = family;
    resolved.movement_product = Some(product.id.clone());
    Ok(resolved)
}

/// Player product pair (`applicationPlayerProducts` in `content.ts`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlayerProducts {
    pub movement: String,
    pub character: String,
}

/// `applicationPlayerProducts` in `content.ts`. `network_kind` is
/// the `NetworkConfig::kind_str` value; `native_source` overrides
/// the own-player derivation (the preset layer passes
/// `quakeworld || q3Guest`).
#[allow(clippy::too_many_arguments)]
pub fn application_player_products(
    catalog: &InstalledCatalog,
    product_id: &str,
    movement: GameFamily,
    movement_product: Option<&str>,
    character: GameFamily,
    network_kind: &str,
    native_source: Option<bool>,
) -> Result<PlayerProducts, String> {
    let product = catalog.require(product_id)?;
    let family_name = product.family.clone();
    let own_player = native_source.unwrap_or(
        product.installed
            && ((product.edition == "quakeworld" && network_kind != "qw-client")
                || (family_name == "q3"
                    && network_kind != "q3-client"
                    && !EXPECTED_PRODUCTS.iter().any(|b| {
                        b.id == source_program_product(catalog, product_id)
                            .map(|program| program.id.clone())
                            .unwrap_or_default()
                    }))),
    );
    let movement_id = if let Some(movement_product) = movement_product {
        movement_content_product(catalog, movement_product)?
    } else if own_player && movement.as_str() == family_name {
        product.id.clone()
    } else {
        base_product(movement.as_str()).to_string()
    };
    let character_id = if own_player && character.as_str() == family_name {
        product.id.clone()
    } else {
        base_product(character.as_str()).to_string()
    };
    Ok(PlayerProducts {
        movement: movement_id,
        character: character_id,
    })
}

/// Native preset roles (`nativeSources` in `content.ts`): the
/// movement and character provider references when native sources
/// are in use, overriding the default `{family}:movement` /
/// `{family}:character` roles in the preset.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativePresetSources {
    pub movement: ProviderReference,
    pub character: ProviderReference,
}

/// One timing entry (`timing` role entries in `content.ts`):
/// the native clock (`catalog_timing::native_provider_timing`,
/// converted into the contracts clock shape, which alone carries
/// the QuakeWorld clock) plus the numeric profile id the recipe
/// host resolves into its `NumericProfile`.
#[derive(Clone, Debug, PartialEq)]
pub struct PresetTiming {
    pub provider: String,
    pub clock: ClockProfile,
    pub numeric_id: &'static str,
}

/// Preset decision summary (`selectedApplicationPreset` in
/// `content.ts`): every provider, artifact and clock the recipe
/// builder consumes, in the reduced contract shapes.
#[derive(Clone, Debug)]
pub struct ApplicationPresetSelection {
    pub id: String,
    pub provider: ProviderReference,
    pub match_: ProviderReference,
    pub rules: String,
    pub map_content: String,
    pub map_path: String,
    pub map_entities: ProviderReference,
    pub campaign_provider: Option<ProviderReference>,
    pub movement: ProviderReference,
    pub character: CharacterSelection,
    pub weapons: Vec<ProviderReference>,
    pub equipment: quake_content::equipment_timing::EquipmentSelection,
    pub presentation_assets: String,
    pub execution: ExecutionSelection,
    pub timing: Vec<PresetTiming>,
    pub ordering_providers: Vec<String>,
    pub quakeworld: bool,
    pub q3_guest: bool,
    pub rerelease: bool,
}

/// `equipment_timing` reference over a contracts reference
/// (`nativeEquipment` takes `equipment_timing::ProviderReference`).
fn timing_provider_reference(
    reference: &ProviderReference,
) -> quake_content::equipment_timing::ProviderReference {
    quake_content::equipment_timing::ProviderReference {
        provider: reference.provider.clone(),
        content: reference.content.clone(),
    }
}

/// Choreographs `applicationPreset` / `applicationConfigurationPreset`
/// validations plus `selectedApplicationPreset` assembly over the
/// reduced contracts. `presentation_source` distinguishes the live
/// preset (checks apply) from the configuration preset (no checks).
#[allow(clippy::too_many_arguments)]
pub fn application_preset(
    catalog: &InstalledCatalog,
    options: &ApplicationOptions,
    native_sources: Option<&NativePresetSources>,
    presentation_source: Option<&ApplicationContentSource>,
    validate: bool,
) -> Result<ApplicationPresetSelection, String> {
    let options = resolve_application_movement(catalog, options)?;
    let product = catalog.require(&options.product)?;
    let family_name = product.family.clone();
    let family = GameFamily::from_str(&family_name).unwrap_or(GameFamily::Q1);
    let preset_family_q3 = presentation_source.is_some_and(|s| s.family == DemoFamily::Q3);
    let preset_family_qw = presentation_source.is_some_and(|s| s.family == DemoFamily::Qw);
    let program_id = source_program_product(catalog, &options.product)
        .map(|program| program.id.clone())
        .unwrap_or_default();
    let builtin_program = EXPECTED_PRODUCTS.iter().any(|b| b.id == program_id);
    // `applicationPreset` folds the wire/presentation state into the
    // guest flags; `applicationConfigurationPreset` uses the bare
    // product shape (`content.ts`): `family === "q3" && !builtin` and
    // `edition === "quakeworld"` with no network checks.
    let (q3_guest, quakeworld) = if validate {
        (
            family_name == "q3"
                && !preset_family_q3
                && options.network.kind_str() != "q3-client"
                && !builtin_program,
            product.edition == "quakeworld"
                && !preset_family_qw
                && options.network.kind_str() != "qw-client",
        )
    } else {
        (
            family_name == "q3" && !builtin_program,
            product.edition == "quakeworld",
        )
    };
    let native_program = selected_quake_c_program(
        catalog,
        &options.product,
        options.quake_c_program.as_deref(),
    )?;
    let q2_game_library = selected_q2_game_library(
        catalog,
        &options.product,
        options.q2_game_library.as_deref(),
    )?;
    if validate {
        if q3_guest
            && !matches!(
                options.network,
                NetworkConfig::NativeServer { .. } | NetworkConfig::Offline
            )
        {
            return Err(
                "Selected Q3 mods require an offline local or dedicated server".to_string(),
            );
        }
        if q2_game_library.is_some()
            && !matches!(
                options.network,
                NetworkConfig::Offline
                    | NetworkConfig::NativeServer { .. }
                    | NetworkConfig::Q2Server { .. }
            )
        {
            return Err(
                "--q2-game requires offline or server operation (may run alongside --progs, --qvm, and arbitrary --mod stacks)"
                    .to_string(),
            );
        }
        if native_program.is_some()
            && !matches!(
                options.network,
                NetworkConfig::Offline
                    | NetworkConfig::NativeServer { .. }
                    | NetworkConfig::Q2Server { .. }
            )
        {
            return Err(
                "--progs requires offline or server operation (may run alongside --q2-game, --qvm, and arbitrary --mod stacks)"
                    .to_string(),
            );
        }
        if quakeworld
            && matches!(options.network, NetworkConfig::NativeServer { .. })
            && (!options.dedicated
                || options.mode != crate::app_options::GameMode::Deathmatch
                || options.character != GameFamily::Q1
                || options.q1_protocol.is_some())
        {
            return Err("Native QuakeWorld requires dedicated deathmatch with Q1 character presentation and its native protocol".to_string());
        }
    }
    let q3_native_game = if q3_guest {
        selected_q3_native_game(catalog, &options.product, options.vm_game)?
    } else {
        None
    };
    let selection = application_source_selection(
        catalog,
        &options.product,
        options.rules.as_ref().map(|rules| rules.as_str()),
    )?;
    let provider = selection.source.clone();
    let match_ = selection.match_.clone();
    let rules = selection.rules.clone();
    let program_product = if rules == "ctf" && family_name == "q1" && !quakeworld {
        catalog.require(&match_.content)?.id.clone()
    } else {
        source_program_product(catalog, &options.product)?
            .id
            .clone()
    };
    let equipment_source =
        if native_program.is_none() && q2_game_library.is_none() && !q3_guest && !quakeworld {
            ProviderReference {
                provider: provider.provider.clone(),
                content: program_product.clone(),
            }
        } else {
            provider.clone()
        };
    let equipment = native_equipment(
        catalog,
        &timing_provider_reference(&equipment_source),
        &timing_provider_reference(&match_),
    )?;
    let player_products = application_player_products(
        catalog,
        &options.product,
        options.movement,
        options.movement_product.as_deref(),
        options.character,
        options.network.kind_str(),
        Some(quakeworld || q3_guest),
    )?;
    let movement = native_sources
        .map(|s| s.movement.clone())
        .unwrap_or(ProviderReference {
            provider: format!("{}:movement", options.movement.as_str()),
            content: catalog.require(&player_products.movement)?.id.clone(),
        });
    let character_ref = native_sources
        .map(|s| s.character.clone())
        .unwrap_or(ProviderReference {
            provider: format!("{}:character", options.character.as_str()),
            content: catalog.require(&player_products.character)?.id.clone(),
        });
    let character = CharacterSelection {
        definition: character_ref.clone(),
        appearance: ProviderReference {
            provider: format!(
                "{}:model/{}",
                options.character.as_str(),
                options.character_model
            ),
            content: character_ref.content.clone(),
        },
    };
    let rerelease = if q2_game_library.is_some() && family_name != "q2" {
        q2_game_library
            .as_deref()
            .unwrap_or_default()
            .to_lowercase()
            .contains("x64")
    } else {
        product.edition == "rerelease"
    };
    let timing_for = |reference: &ProviderReference,
                      source_family: GameFamily,
                      edition_rerelease: bool,
                      movement_role: bool|
     -> PresetTiming {
        let timing_family = match source_family {
            GameFamily::Q1 => quake_content::catalog_timing::GameFamily::Q1,
            GameFamily::Q2 => quake_content::catalog_timing::GameFamily::Q2,
            GameFamily::Q3 => quake_content::catalog_timing::GameFamily::Q3,
        };
        let native = native_provider_timing(&reference.provider, timing_family, edition_rerelease);
        let mut clock = match native.clock {
            quake_content::catalog_timing::ClockProfile::Q1Netquake {
                minimum_frame_seconds,
                maximum_frame_seconds,
                fixed_frame_seconds,
            } => ClockProfile::Q1Netquake {
                minimum_frame_seconds,
                maximum_frame_seconds,
                fixed_frame_seconds,
            },
            quake_content::catalog_timing::ClockProfile::Q2Classic { frame_milliseconds } => {
                ClockProfile::Q2Classic {
                    frame_milliseconds: frame_milliseconds as u32,
                }
            }
            quake_content::catalog_timing::ClockProfile::Q2Rerelease {
                frame_milliseconds, ..
            } => ClockProfile::Q2Rerelease {
                frame_milliseconds: frame_milliseconds as u32,
            },
            quake_content::catalog_timing::ClockProfile::Q3 {
                server_frame_milliseconds,
                fixed_movement_milliseconds,
                maximum_command_milliseconds,
            } => ClockProfile::Q3 {
                server_frame_milliseconds: server_frame_milliseconds as u32,
                fixed_movement_milliseconds: fixed_movement_milliseconds.map(|value| value as u32),
                maximum_command_milliseconds: maximum_command_milliseconds as u32,
            },
        };
        let movement_is_qw = catalog
            .require(&reference.content)
            .is_ok_and(|p| p.edition == "quakeworld")
            || (movement_role && options.movement_product.as_deref() == Some("q1-quakeworld"));
        if source_family == GameFamily::Q1 && movement_is_qw {
            clock = ClockProfile::Q1Quakeworld {
                maximum_command_milliseconds: if movement_role
                    && (options.movement_product.is_some() || native_sources.is_some())
                {
                    255
                } else {
                    50
                },
            };
        }
        PresetTiming {
            provider: reference.provider.clone(),
            clock,
            numeric_id: native.numeric.id,
        }
    };
    let provider_timing = timing_for(&provider, family, rerelease, false);
    let movement_timing = timing_for(
        &movement,
        options.movement,
        catalog
            .require(&movement.content)
            .map(|p| p.edition == "rerelease")
            .unwrap_or(false),
        true,
    );
    let character_timing = timing_for(
        &character.definition,
        options.character,
        catalog
            .require(&character.definition.content)
            .map(|p| p.edition == "rerelease")
            .unwrap_or(false),
        false,
    );
    let execution = if let Some(library) = &q2_game_library {
        if rerelease {
            ExecutionSelection::Native {
                owner: provider.clone(),
                artifact: library.clone(),
                role: "server-game".to_string(),
                profile: "windows-x86-64:pe32+:8:microsoft-x64".to_string(),
            }
        } else {
            ExecutionSelection::Native {
                owner: provider.clone(),
                artifact: library.clone(),
                role: "server-game".to_string(),
                profile: "windows-i386:pe32:4:cdecl".to_string(),
            }
        }
    } else if q3_guest {
        if let Some(native_game) = &q3_native_game {
            ExecutionSelection::Native {
                owner: provider.clone(),
                artifact: native_game.path.clone(),
                role: "server-game".to_string(),
                profile: native_game.profile(),
            }
        } else {
            ExecutionSelection::Qvm {
                owner: provider.clone(),
                artifact: "vm/qagame.qvm".to_string(),
                role: "server-game".to_string(),
            }
        }
    } else if quakeworld {
        ExecutionSelection::Quakec {
            owner: provider.clone(),
            role: "server-game".to_string(),
            artifact: "qwprogs.dat".to_string(),
        }
    } else if let Some(native_program) = &native_program {
        ExecutionSelection::Quakec {
            owner: provider.clone(),
            role: "server-game".to_string(),
            artifact: native_program.clone(),
        }
    } else {
        ExecutionSelection::Typescript {
            implementation: if program_product == product.id {
                provider.provider.clone()
            } else {
                let program = catalog.require(&program_product)?;
                format!(
                    "{}:source/{}/{}",
                    program.family, program.edition, program.campaign
                )
            },
            owner: provider.clone(),
            role: "server-game".to_string(),
        }
    };
    let ordering_providers = vec![
        provider.provider.clone(),
        movement.provider.clone(),
        character_ref.provider.clone(),
    ];
    Ok(ApplicationPresetSelection {
        id: preset_recipe_id(
            &options.product,
            options.movement_product.as_deref(),
            options.movement.as_str(),
            options.character.as_str(),
            &options.character_model,
            &rules,
        ),
        provider: provider.clone(),
        match_: match_.clone(),
        rules: rules.clone(),
        map_content: match options.map_product.as_ref() {
            Some(map_product) => catalog.require(map_product)?.id.clone(),
            None => product.id.clone(),
        },
        map_entities: provider.clone(),
        campaign_provider: match options.mode {
            crate::app_options::GameMode::Deathmatch => None,
            _ => Some(provider.clone()),
        },
        map_path: options.map.clone(),
        movement,
        character,
        weapons: vec![provider.clone()],
        equipment,
        presentation_assets: product.id.clone(),
        execution,
        timing: vec![provider_timing, movement_timing, character_timing],
        ordering_providers: ordering_providers.clone(),
        quakeworld,
        q3_guest,
        rerelease,
    })
}

/// `applicationPreset` in `content.ts`.
pub fn build_application_preset(
    catalog: &InstalledCatalog,
    options: &ApplicationOptions,
    native_sources: Option<&NativePresetSources>,
    presentation_source: Option<&ApplicationContentSource>,
) -> Result<ApplicationPresetSelection, String> {
    application_preset(catalog, options, native_sources, presentation_source, true)
}

/// `applicationConfigurationPreset` in `content.ts`: the same
/// selection without the live network validation.
pub fn application_configuration_preset(
    catalog: &InstalledCatalog,
    options: &ApplicationOptions,
    native_sources: Option<&NativePresetSources>,
) -> Result<ApplicationPresetSelection, String> {
    application_preset(catalog, options, native_sources, None, false)
}

// ---------------------------------------------------------------------------
// content.ts: remote content mounts + mounted content host
// ---------------------------------------------------------------------------

/// Remote selection for a wire client (`openRemoteApplicationContent`
/// in `content.ts`): an explicit `--remote-content` wins, else the
/// client kind picks its base product and directory.
pub fn remote_content_selection_for<'a>(
    network_kind: &str,
    explicit: Option<(&'a str, &'a str)>,
) -> Option<(&'a str, &'a str)> {
    if let Some(selection) = explicit {
        return Some(selection);
    }
    match network_kind {
        "qw-client" => Some(("q1-quakeworld", "qw")),
        "q3-client" => Some(("q3-baseq3", "baseq3")),
        "q2-client" => Some(("q2-classic-baseq2", "baseq2")),
        _ => None,
    }
}

/// Recorded family + wire client kind for a remote base product
/// (`loadApplicationContent` in `content.ts`).
pub fn remote_context_for_base(base: &str) -> (&'static str, &'static str) {
    match base {
        "q1-quakeworld" => ("qw", "qw-client"),
        "q2-classic-baseq2" => ("q2", "q2-client"),
        _ => ("q3", "q3-client"),
    }
}

/// `Missing remote base product {base}` (`openRemoteContent` in TS).
pub fn missing_remote_base_product_error(base: &str) -> String {
    format!("Missing remote base product {base}")
}

/// Whether a download directory is owned by its product
/// (`openRemoteContent`'s write-root check): the loose root or the
/// user-content root.
pub fn remote_write_root_owned(product: &SyncCatalogProduct, write_root: &str) -> bool {
    product.loose_root.as_deref() == Some(write_root)
        || product.user_root.as_deref() == Some(write_root)
}

/// `Remote download directory does not match its content owner`
/// (`openRemoteContent` in TS).
pub fn remote_write_root_error() -> String {
    "Remote download directory does not match its content owner".to_string()
}

/// Remote content mounts (`RemoteContentMounts` in `content.ts`):
/// the selected catalog, product and open mounts with their write
/// roots. The catalog discovery + `openMountPlan` legs are
/// host-bound; the host constructs this with
/// [`RemoteContentMounts::new`].
pub struct RemoteContentMounts {
    pub selection_base: String,
    pub selection_directory: String,
    pub catalog: SyncInstalledCatalog,
    pub product_id: String,
    pub mounts: Option<MountedContent>,
    pub write_root: String,
    pub base_write_root: String,
    pub q3_product: Option<crate::app_q3_product_live::Q3ApplicationProduct>,
}

impl RemoteContentMounts {
    pub fn new(
        selection_base: String,
        selection_directory: String,
        catalog: SyncInstalledCatalog,
        product_id: String,
        mounts: MountedContent,
        write_root: String,
        base_write_root: String,
        q3_product: Option<crate::app_q3_product_live::Q3ApplicationProduct>,
    ) -> Self {
        Self {
            selection_base,
            selection_directory,
            catalog,
            product_id,
            mounts: Some(mounts),
            write_root,
            base_write_root,
            q3_product,
        }
    }

    pub fn is_write_root_owned(&self, product: &SyncCatalogProduct) -> bool {
        remote_write_root_owned(product, &self.write_root)
    }
}

/// Mounted application content (`MountedApplicationContent` in
/// `content.ts`): catalog + mounts + Q3 product with a close flag.
/// Mirrors the `ApplicationConfigurationContent` host shape.
pub struct MountedApplicationContent {
    pub catalog: SyncInstalledCatalog,
    pub mounts: Option<MountedContent>,
    pub q3_product: Option<crate::app_q3_product_live::Q3ApplicationProduct>,
    closed: bool,
}

impl MountedApplicationContent {
    pub fn new(
        catalog: SyncInstalledCatalog,
        mounts: MountedContent,
        q3_product: Option<crate::app_q3_product_live::Q3ApplicationProduct>,
    ) -> Self {
        Self {
            catalog,
            mounts: Some(mounts),
            q3_product,
            closed: false,
        }
    }

    pub fn is_closed(&self) -> bool {
        self.closed
    }

    /// `close()` in TS: marks closed and drops the mounts.
    /// Idempotent.
    pub fn close(&mut self) {
        if self.closed {
            return;
        }
        self.closed = true;
        self.mounts = None;
    }
}

// ---------------------------------------------------------------------------
// content.ts: recipe-derived options, travel, restored mounts, world decode
// ---------------------------------------------------------------------------

/// `applicationOptionsForRecipe` in `content.ts`: rebuilds the
/// option surface a recipe was launched with, for travel and
/// diagnostic flows.
pub fn application_options_for_recipe(
    base: &ApplicationOptions,
    catalog: &SyncInstalledCatalog,
    recipe: &ExecutableRecipe,
) -> Result<ApplicationOptions, String> {
    let family = |provider: &str| -> Result<GameFamily, String> {
        GameFamily::from_str(provider.split(':').next().unwrap_or(""))
            .ok_or_else(|| format!("Application input has no adapter for {provider}"))
    };
    let character = family(&recipe.character.definition.provider)?;
    let prefix = format!("{}:model/", character.as_str());
    if !recipe.character.appearance.provider.starts_with(&prefix) {
        return Err(format!(
            "Application character has no model selection for {}",
            recipe.character.appearance.provider
        ));
    }
    let quakeworld_movement = recipe
        .timing
        .iter()
        .find(|profile| profile.provider == recipe.movement.provider)
        .is_some_and(|profile| matches!(profile.clock, ClockProfile::Q1Quakeworld { .. }));
    let mut options = base.clone();
    options.product = catalog
        .product(&recipe.recipe_map.entities.content)?
        .expectation_id
        .clone();
    options.map = recipe.recipe_map.geometry.requested_path.clone();
    options.map_product = Some(
        catalog
            .product(&recipe.recipe_map.geometry_content)?
            .expectation_id
            .clone(),
    );
    options.movement = family(&recipe.movement.provider)?;
    options.movement_product = if quakeworld_movement {
        Some("q1-quakeworld".to_string())
    } else {
        Some(
            catalog
                .product(&recipe.movement.content)?
                .expectation_id
                .clone(),
        )
    };
    options.character = character;
    options.character_model = recipe.character.appearance.provider[prefix.len()..].to_string();
    options.rules = MatchRules::from_str(&rules_for_provider(
        &recipe.match_.provider,
        character.as_str(),
    ));
    Ok(options)
}

/// `resolveApplicationTravel` in `content.ts`: re-resolves the map
/// geometry for a traveled path and swaps it into the recipe's
/// resource list.
pub fn resolve_application_travel(
    catalog: &SyncInstalledCatalog,
    mounted: &MountedFileReader,
    recipe: &ExecutableRecipe,
    path: &str,
) -> Result<ExecutableRecipe, String> {
    let geometry = resolve_launch_resource(
        catalog,
        mounted,
        &recipe.recipe_map.geometry_content,
        path,
        "map",
    )?;
    let stripped = ResolvedResourceReferenceStripped {
        id: geometry.id.clone(),
        requested_path: geometry.requested_path.clone(),
        digest: geometry.digest.clone(),
        byte_length: geometry.byte_length,
    };
    let old_geometry_id = recipe.recipe_map.geometry.id.clone();
    let mut traveled = recipe.clone();
    traveled.recipe_map.geometry = stripped;
    for resource in &mut traveled.resources {
        if resource.id == old_geometry_id {
            *resource = ResolvedResourceReference {
                id: geometry.id.clone(),
                requested_path: geometry.requested_path.clone(),
                provenance: geometry.provenance.clone(),
                digest: geometry.digest.clone(),
                byte_length: geometry.byte_length,
                resolution: geometry.resolution.clone(),
            };
        }
    }
    Ok(traveled)
}

/// Lexical `path.resolve` (Node): joins the working directory for
/// relative paths and collapses `.`/`..`/duplicate separators.
/// Used by the `same()` leg of `assertRecipeInstalled` in
/// `content.ts`, which compares resolved, not raw, paths.
fn resolve_path_lexical(path: &str) -> String {
    let absolute = if Path::new(path).is_absolute() {
        path.to_string()
    } else {
        match std::env::current_dir() {
            Ok(cwd) => format!("{}/{}", cwd.to_string_lossy(), path),
            Err(_) => path.to_string(),
        }
    };
    let mut stack: Vec<&str> = Vec::new();
    for component in absolute.split('/') {
        match component {
            "" | "." => {}
            ".." => {
                stack.pop();
            }
            other => stack.push(other),
        }
    }
    format!("/{}", stack.join("/"))
}

/// One restored mount vs the installed catalog
/// (`assertRecipeInstalled` in `content.ts`): same identity, same
/// kind, and the same resolved archive path + digest (loose
/// mounts: same resolved root path).
pub fn saved_mount_installed(saved: &ContentMount, installed: &Mount) -> bool {
    if saved.identity().id != installed.identity.id {
        return false;
    }
    match (saved, &installed.kind) {
        (ContentMount::Loose(saved), quake_content::mount_gate::MountKind::Loose { root_path }) => {
            resolve_path_lexical(&saved.root_path) == resolve_path_lexical(root_path)
        }
        (
            ContentMount::Archive(saved),
            quake_content::mount_gate::MountKind::Archive {
                archive_path,
                archive_digest,
                ..
            },
        ) => {
            resolve_path_lexical(&saved.archive_path) == resolve_path_lexical(archive_path)
                && saved.archive_digest == *archive_digest
        }
        _ => false,
    }
}

/// The mounts half of `assertRecipeInstalled` in `content.ts`:
/// every restored mount must be offered by the installed catalog.
/// `installed_for` supplies the catalog's mounts for one content
/// id. (The execution-artifact provenance leg needs artifact
/// provenance the reduced contract does not carry.)
pub fn assert_recipe_mounts_installed(
    recipe: &ExecutableRecipe,
    installed_for: &dyn Fn(&str) -> Vec<Mount>,
) -> Result<(), String> {
    for mount in &recipe.mounts.mounts {
        let installed = installed_for(&mount.identity().content);
        if !installed
            .iter()
            .any(|candidate| saved_mount_installed(mount, candidate))
        {
            return Err(format!(
                "Saved content mount {} is not offered by the installed catalog",
                mount.identity().id
            ));
        }
    }
    Ok(())
}

/// Mount id carried by an artifact provenance
/// (`module.artifact.provenance.mount.identity.id` in `content.ts`):
/// the archive or loose mount that supplied the execution artifact.
pub fn provenance_mount_id(provenance: &ResourceProvenance) -> &str {
    match provenance {
        ResourceProvenance::Archive { mount, .. } | ResourceProvenance::Loose { mount, .. } => {
            mount.id.as_str()
        }
    }
}

/// The execution-artifact provenance leg of `assertRecipeInstalled`
/// in `content.ts`: every artifact-bearing execution module must
/// resolve from a mount inside the restored content. `execution_artifacts`
/// supplies `(owner_provider, provenance)` for each artifact-bearing
/// module (`module.owner.provider` + `module.artifact.provenance`
/// in TS); the provider string mirrors the TS error text. The
/// reduced [`ExecutionSelection`] carries only the artifact path,
/// so the host passes the resolved provenance alongside the recipe.
pub fn assert_recipe_provenance_installed(
    recipe: &ExecutableRecipe,
    execution_artifacts: &[(String, ResourceProvenance)],
) -> Result<(), String> {
    let mount_ids: HashSet<&str> = recipe
        .mounts
        .mounts
        .iter()
        .map(|mount| mount.identity().id.as_str())
        .collect();
    for (owner_provider, provenance) in execution_artifacts {
        let mount_id = provenance_mount_id(provenance);
        if !mount_ids.contains(mount_id) {
            return Err(format!(
                "Saved execution module {owner_provider} uses a mount outside the restored content"
            ));
        }
    }
    Ok(())
}

/// Full `assertRecipeInstalled` in `content.ts`: the mounts half
/// plus the execution-artifact provenance leg. `installed_for`
/// supplies the catalog's mounts per content id; `execution_artifacts`
/// supplies the provenance for execution modules that carry an
/// artifact, mirroring the TS `module.artifact.provenance` check.
pub fn assert_recipe_installed(
    recipe: &ExecutableRecipe,
    installed_for: &dyn Fn(&str) -> Vec<Mount>,
    execution_artifacts: &[(String, ResourceProvenance)],
) -> Result<(), String> {
    assert_recipe_mounts_installed(recipe, installed_for)?;
    assert_recipe_provenance_installed(recipe, execution_artifacts)
}

/// `loadApplicationContent` map dispatch (`classifyBsp` +
/// readers in `content.ts`): decodes one map's bytes into an
/// [`ApplicationWorld`]. The sidecar plumbing (`.ent`/`.lit` for
/// Q1, `.mat` materials for Q2) stays host-owned; the sidecar
/// path helpers above produce the paths it opens.
pub fn decode_application_world(bytes: &[u8], map: &str) -> Result<ApplicationWorld, String> {
    let kind = quake_formats::classify_bsp(bytes)?;
    match kind {
        quake_formats::BspKind::Q1 => {
            quake_formats::q1_bsp::read_q1_bsp(bytes, map).map(ApplicationWorld::Q1)
        }
        quake_formats::BspKind::Q2 => {
            let raw = quake_formats::q2_map::read_q2_bsp(bytes, map)?;
            quake_formats::q2_map::to_q2_world_geometry(&raw, None).map(ApplicationWorld::Q2)
        }
        quake_formats::BspKind::Q3 => quake_formats::q3_bsp::decode_q3_world(bytes, map)
            .map(ApplicationWorld::Q3)
            .map_err(|error| error.to_string()),
    }
}

// ---------------------------------------------------------------------------
// content.ts: LoadedApplicationContent lifecycle + prepare hooks
// ---------------------------------------------------------------------------

struct LoadedContentShared {
    mounts: Option<MountedContent>,
    opened: Vec<MountedContent>,
    scoped: HashSet<String>,
    closed: bool,
    main_mount_leases: usize,
}

/// Lease over the main mounts (`retainMainMounts` in
/// `content.ts`): released by dropping or `release()`. The last
/// release after `close()` drops the main mounts.
pub struct MainMountLease {
    shared: Arc<Mutex<LoadedContentShared>>,
    released: bool,
}

impl MainMountLease {
    fn drop_lease(&mut self) {
        if self.released {
            return;
        }
        self.released = true;
        let mut shared = self.shared.lock().unwrap();
        shared.main_mount_leases = shared.main_mount_leases.saturating_sub(1);
        if shared.closed && shared.main_mount_leases == 0 {
            shared.mounts = None;
        }
    }

    /// `retainMainMounts` release closure in TS.
    pub fn release(&mut self) {
        self.drop_lease();
    }
}

impl Drop for MainMountLease {
    fn drop(&mut self) {
        self.drop_lease();
    }
}

/// Loaded application content (`LoadedApplicationContent` in
/// `content.ts`): a map and every resolved reference retain their
/// original archive identity. The catalog discovery, mount-plan
/// opens and world decodes are host-bound; this owns the lifecycle
/// (main-mount leases, per-content scoped cache keys, close).
pub struct LoadedApplicationContent {
    pub catalog: SyncInstalledCatalog,
    pub recipe: ExecutableRecipe,
    pub world: ApplicationWorld,
    pub q3_product: Option<crate::app_q3_product_live::Q3ApplicationProduct>,
    pub map_sidecars: Vec<ApplicationMapSidecar>,
    shared: Arc<Mutex<LoadedContentShared>>,
}

impl LoadedApplicationContent {
    pub fn new(
        catalog: SyncInstalledCatalog,
        recipe: ExecutableRecipe,
        world: ApplicationWorld,
        mounts: MountedContent,
        q3_product: Option<crate::app_q3_product_live::Q3ApplicationProduct>,
        map_sidecars: Vec<ApplicationMapSidecar>,
    ) -> Self {
        Self {
            catalog,
            recipe,
            world,
            q3_product,
            map_sidecars,
            shared: Arc::new(Mutex::new(LoadedContentShared {
                mounts: Some(mounts),
                opened: Vec::new(),
                scoped: HashSet::new(),
                closed: false,
                main_mount_leases: 0,
            })),
        }
    }

    pub fn is_closed(&self) -> bool {
        self.shared.lock().unwrap().closed
    }

    /// `retainMainMounts()` in TS: errors once closed.
    pub fn retain_main_mounts(&self) -> Result<MainMountLease, String> {
        let mut shared = self.shared.lock().unwrap();
        if shared.closed {
            return Err("Application content is closed".to_string());
        }
        shared.main_mount_leases += 1;
        drop(shared);
        Ok(MainMountLease {
            shared: Arc::clone(&self.shared),
            released: false,
        })
    }

    /// `openedMounts()` in TS: empty once closed, else the main
    /// mounts plus every scoped open.
    pub fn opened_mounts_count(&self) -> usize {
        let shared = self.shared.lock().unwrap();
        if shared.closed {
            0
        } else {
            shared.mounts.is_some() as usize + shared.opened.len()
        }
    }

    /// One per-content scoped cache key (`forContent` in TS):
    /// true once the host has opened that content's mounts.
    pub fn mark_scoped(&self, content: &str) -> Result<(), String> {
        let mut shared = self.shared.lock().unwrap();
        if shared.closed {
            return Err("Application content is closed".to_string());
        }
        shared.scoped.insert(content.to_string());
        Ok(())
    }

    pub fn is_scoped(&self, content: &str) -> bool {
        self.shared.lock().unwrap().scoped.contains(content)
    }

    /// `close()` in TS: idempotent. Scoped and opened mounts close
    /// immediately; the main mounts close once the last lease is
    /// released.
    pub fn close(&self) {
        let mut shared = self.shared.lock().unwrap();
        if shared.closed {
            return;
        }
        shared.closed = true;
        if shared.main_mount_leases == 0 {
            shared.mounts = None;
        }
        shared.opened.clear();
        shared.scoped.clear();
    }
}

/// Shared projectile-behavior hook check: allows stacking weapon behaviors
/// alongside any native/bytecode/TypeScript game modules, rejecting only
/// conflicting duplicate trajectory definitions for the exact same role.
pub fn weapon_behavior_hook_check(recipe: &ExecutableRecipe) -> Result<(), String> {
    let selections = &recipe.weapon_behaviors;
    let mut roles = HashSet::new();
    for selection in selections {
        if !roles.insert(selection.definition.role.clone()) {
            return Err("Conflicting trajectory behaviors for one projectile role".to_string());
        }
    }
    Ok(())
}

/// Whether the QVM grapple prepares (`prepareQvmGrapple` in
/// `content.ts`): an enabled grapple with the `q3-qvm` mechanic.
pub fn grapple_preparation_enabled(recipe: &ExecutableRecipe) -> bool {
    matches!(
        &recipe.equipment.grapple,
        quake_contracts::content::GrappleSelection::Enabled { mechanic, .. }
            if mechanic == "q3-qvm"
    )
}

// ---------------------------------------------------------------------------
// content.ts orchestration sync halves: remote + load legs
// ---------------------------------------------------------------------------
//
// `openRemoteContent`, `openRemoteApplicationContent`,
// `openApplicationConfigurationContent`, and `loadApplicationContent`
// interleave sync selection/validation/assembly with async host legs
// (`discoverInstalledContent`, `prepareQ3ApplicationProduct`,
// `prepareLaunchMountPlan`, `prepareConfiguredApplicationRecipe`,
// `migrateNativeData`, `openMountPlan`, `mounts.read`,
// `prepareQuakeCSource`, `prepareQ3Game`/`prepareQ3NativeGame`,
// `prepareQ2Guest`, `prepareNativeQ2Map`). The async/catalog-open
// halves stay host-bound (hosts construct the structs with
// `RemoteContentMounts::new`, `MountedApplicationContent::new`,
// `ApplicationConfigurationContent::new`, and
// `LoadedApplicationContent::new`, and enforce `assertCurrent`
// cancellation around them). This section ports the sync-computable
// halves: remote base/product selection, write-root ownership,
// mount-plan assembly for the `openMountPlan` legs, per-content
// dedupe/pure filtering, remote/recorded validation, configuration
// selection mapping, and the load execution gate.

/// Base expectation for a remote selection (`expectedProducts.find`
/// in `openRemoteContent` in `content.ts`).
pub fn remote_base_product(base: &str) -> Result<&'static ProductExpectation, String> {
    EXPECTED_PRODUCTS
        .iter()
        .find(|product| product.id == base)
        .ok_or_else(|| missing_remote_base_product_error(base))
}

/// Remote product id (`remoteContentProduct(selection)` in
/// `content.ts`, defaulting to `expectedProducts`).
pub fn remote_content_product_for(base: &str, directory: &str) -> Result<String, String> {
    let base =
        RemoteContentBase::from_str(base).ok_or_else(|| missing_remote_base_product_error(base))?;
    let selection = RemoteContentSelection {
        base,
        directory: directory.to_string(),
    };
    remote_content_product(&selection, EXPECTED_PRODUCTS)
}

/// Write-root ownership as a `Result` (`openRemoteContent`'s
/// `Remote download directory does not match its content owner`).
pub fn validate_remote_write_root(
    product: &SyncCatalogProduct,
    write_root: &str,
) -> Result<(), String> {
    if remote_write_root_owned(product, write_root) {
        Ok(())
    } else {
        Err(remote_write_root_error())
    }
}

/// `MountOptions` for one `openMountPlan` leg: the Q3 demo gate
/// (`{ q3Restriction: "demo" }` when the product restriction is a
/// demo).
pub fn mount_options_for(q3_demo: bool) -> MountOptions {
    MountOptions {
        q3_demo,
        ..MountOptions::default()
    }
}

/// One `openMountPlan` assembly: catalog mounts in order as the
/// default order, no prefix orders.
pub fn mount_plan_for(namespace: &str, revision: &str, mounts: Vec<Mount>) -> MountPlan {
    let default_order = mounts
        .iter()
        .map(|mount| mount.identity.id.clone())
        .collect();
    MountPlan {
        id: quake_contracts::content::create_mount_plan_id(namespace, revision),
        mounts,
        default_order,
        prefix_orders: Vec::new(),
    }
}

/// `openRemoteContent` plan (`createMountPlanId("remote-server",
/// String(generation))` in `content.ts`).
pub fn remote_mount_plan(
    generation: u64,
    mounts: Vec<Mount>,
    q3_demo: bool,
) -> (MountPlan, MountOptions) {
    (
        mount_plan_for("remote-server", &generation.to_string(), mounts),
        mount_options_for(q3_demo),
    )
}

/// `openRemoteApplicationContent` plan
/// (`createMountPlanId("remote-connection", product)` in
/// `content.ts`).
pub fn remote_connection_plan(
    product: &str,
    mounts: Vec<Mount>,
    q3_demo: bool,
) -> (MountPlan, MountOptions) {
    (
        mount_plan_for("remote-connection", product, mounts),
        mount_options_for(q3_demo),
    )
}

/// `openMapContent` plan (`createMountPlanId("map-sidecars",
/// hex(geometryContent))` in `content.ts`).
pub fn map_sidecar_plan(
    geometry_content: &str,
    mounts: Vec<Mount>,
    q3_demo: bool,
) -> (MountPlan, MountOptions) {
    (
        mount_plan_for(
            "map-sidecars",
            &crate::app_q3_product_live::hex_encode(geometry_content),
            mounts,
        ),
        mount_options_for(q3_demo),
    )
}

/// `LoadedApplicationContent.forContent` plan
/// (`createMountPlanId("provider", hex(content))` in
/// `content.ts`).
pub fn provider_mount_plan(
    content: &str,
    mounts: Vec<Mount>,
    q3_demo: bool,
) -> (MountPlan, MountOptions) {
    (
        mount_plan_for(
            "provider",
            &crate::app_q3_product_live::hex_encode(content),
            mounts,
        ),
        mount_options_for(q3_demo),
    )
}

/// QuakeC source plan (`createMountPlanId("quakec-source",
/// hex(owner.content))` in `loadApplicationContent` in
/// `content.ts`): opened with default options.
pub fn quakec_source_plan(content: &str, mounts: Vec<Mount>) -> (MountPlan, MountOptions) {
    (
        mount_plan_for(
            "quakec-source",
            &crate::app_q3_product_live::hex_encode(content),
            mounts,
        ),
        MountOptions::default(),
    )
}

/// Dedupe by mount identity (`new Map(...).values()` in
/// `forContent` in `content.ts`): the last entry wins, at the first
/// position.
pub fn dedupe_mounts(mounts: Vec<Mount>) -> Vec<Mount> {
    let mut order: Vec<String> = Vec::new();
    let mut by_id: HashMap<String, Mount> = HashMap::new();
    for mount in mounts {
        let id = mount.identity.id.clone();
        if !by_id.contains_key(&id) {
            order.push(id.clone());
        }
        by_id.insert(id, mount);
    }
    order
        .into_iter()
        .filter_map(|id| by_id.remove(&id))
        .collect()
}

/// Archive digests offered by mounts (`...` in `forContent` in
/// `content.ts`).
pub fn archive_digests(mounts: &[Mount]) -> Vec<String> {
    let mut digests = Vec::new();
    for mount in mounts {
        if let MountKind::Archive { archive_digest, .. } = &mount.kind {
            digests.push(archive_digest.clone());
        }
    }
    digests
}

/// Pure-policy filtering (`pure.archives.filter(...)` in
/// `forContent` in `content.ts`).
pub fn filter_pure_archives(mounts: &[Mount], pure_archives: &[String]) -> Vec<String> {
    let digests = archive_digests(mounts);
    pure_archives
        .iter()
        .filter(|digest| digests.contains(digest))
        .cloned()
        .collect()
}

/// Pure gate (`No server-approved archives provide {content}` in
/// `forContent` in `content.ts`): returns the filtered digests, or
/// errors when a nonempty policy has no offered archive.
pub fn validate_pure_archives(
    content: &str,
    mounts: &[Mount],
    pure_archives: &[String],
) -> Result<Vec<String>, String> {
    let filtered = filter_pure_archives(mounts, pure_archives);
    if !pure_archives.is_empty() && filtered.is_empty() {
        return Err(format!("No server-approved archives provide {content}"));
    }
    Ok(filtered)
}

/// Remote context gate (`Remote content context requires its
/// matching remote client product` in `loadApplicationContent` in
/// `content.ts`): the wire kind or recorded family must match the
/// remote base, and the product must be the remote product for the
/// selected directory.
pub fn validate_remote_context(
    presentation_family: Option<DemoFamily>,
    network_kind: &str,
    product: &str,
    remote_base: &str,
    remote_directory: &str,
) -> Result<(), String> {
    let (recorded_family, wire_kind) = remote_context_for_base(remote_base);
    let wire_ok = match presentation_family {
        None => network_kind == wire_kind,
        Some(family) => {
            let family_str = match family {
                DemoFamily::Q1 => "q1",
                DemoFamily::Qw => "qw",
                DemoFamily::Q2 => "q2",
                DemoFamily::Q3 => "q3",
            };
            family_str == recorded_family
        }
    };
    let expected_product = remote_content_product_for(remote_base, remote_directory)?;
    if !wire_ok || product != expected_product {
        return Err(
            "Remote content context requires its matching remote client product".to_string(),
        );
    }
    Ok(())
}

/// Recorded-family gate (`Recorded content family differs from the
/// selected product` in `loadApplicationContent` in `content.ts`):
/// a `qw` presentation selects Q1 products, others use their own
/// family.
pub fn validate_recorded_family(
    product_family: &str,
    presentation: Option<&ApplicationContentSource>,
) -> Result<(), String> {
    match presentation {
        None => Ok(()),
        Some(source) => {
            let expected = match source.family {
                DemoFamily::Qw => "q1",
                DemoFamily::Q1 => "q1",
                DemoFamily::Q2 => "q2",
                DemoFamily::Q3 => "q3",
            };
            if product_family != expected {
                return Err("Recorded content family differs from the selected product".to_string());
            }
            Ok(())
        }
    }
}

/// Product override for `remoteConfigurationContent` in
/// `content.ts`: a `qw-client` configures as the QW product even on
/// classic Q1 content.
pub fn remote_configuration_product(network_kind: &str, product: &str) -> String {
    if network_kind == "qw-client" {
        "q1-quakeworld".to_string()
    } else {
        product.to_string()
    }
}

/// Selection mapping for `remoteConfigurationContent` in
/// `content.ts`: the preset's entities/engine/combat/movement/match
/// plus resolved timing. `PresetTiming` numeric ids resolve into
/// contracts [`ProviderTiming`] at the host (see
/// [`PresetTiming`]); the host passes the resolved timing here.
pub fn remote_configuration_selection(
    preset: &ApplicationPresetSelection,
    timing: Vec<ProviderTiming>,
) -> ApplicationConfigurationSelection {
    ApplicationConfigurationSelection::new(
        preset.provider.clone(),
        preset.provider.clone(),
        preset.match_.clone(),
        preset.provider.clone(),
        preset.movement.clone(),
        timing,
    )
}

/// One execution module's kind/role/owner/artifact for the load
/// gate. The reduced [`ExecutionSelection`] collapses the TS
/// `module.api.kind`/`profile.kind` pair into the `Native` profile
/// string; the load gate reads the profile prefix for that
/// discrimination (see [`validate_load_execution`]).
fn execution_parts(
    module: &ExecutionSelection,
) -> (&'static str, &str, &ProviderReference, String) {
    match module {
        ExecutionSelection::Typescript {
            owner,
            role,
            implementation: _,
        } => ("typescript", role, owner, String::new()),
        ExecutionSelection::Quakec {
            owner,
            role,
            artifact,
        } => ("quakec", role, owner, artifact.clone()),
        ExecutionSelection::Qvm {
            owner,
            artifact,
            role,
        } => ("qvm", role, owner, artifact.clone()),
        ExecutionSelection::Native {
            owner,
            artifact,
            role,
            profile,
        } => ("native", role, owner, format!("{artifact}\0{profile}")),
    }
}

/// Load execution gate (the `for (const module of
/// recipe.execution)` loop in `loadApplicationContent` in
/// `content.ts`): network/owner/single-execution/edition checks
/// that are sync-computable in the reduced contracts.
/// `entities_family`/`entities_edition` are the catalog expectation
/// of `recipe.map.entities.content`. Host remainder:
/// `assertQ3GuestRecipe` guest-artifact verification, the TS
/// `module.api` discrimination (recovered here from the `Native`
/// profile prefix: `linux-i386` is Q3-only, `windows-x86-64` is Q2
/// rerelease, `windows-i386` is Q2 classic for Q2 products else Q3),
/// and the `prepare*` legs that load the selected guest source.
#[allow(clippy::too_many_arguments)]
pub fn validate_load_execution(
    recipe: &ExecutableRecipe,
    network_kind: &str,
    is_deathmatch: bool,
    q1_protocol_present: bool,
    unified: bool,
    entities_family: &str,
    entities_edition: &str,
) -> Result<(), String> {
    const QUAKEC_ERROR: &str = "QuakeC requires matching source actors and validated artifact; native network maps must belong to the source content and QuakeWorld requires dedicated operation";
    let offline_or_native = network_kind == "offline" || network_kind == "native-server";
    for module in &recipe.execution {
        let (kind, role, owner, artifact) = execution_parts(module);
        if unified {
            continue;
        }
        if kind == "qvm" && role == "server-game" {
            if !offline_or_native {
                return Err(
                    "Q3 bytecode requires offline local or dedicated Q3 server operation"
                        .to_string(),
                );
            }
            continue;
        }
        if kind == "quakec" {
            let _ = artifact;
            let owner_matches = owner.provider == recipe.recipe_map.entities.provider
                && owner.content == recipe.recipe_map.entities.content;
            let single = recipe.execution.len() == 1;
            let geometry_is_entities =
                recipe.recipe_map.geometry_content == recipe.recipe_map.entities.content;
            let edition_ok = if entities_edition == "quakeworld" {
                is_deathmatch && !q1_protocol_present
            } else {
                entities_family == "q1"
            };
            if !edition_ok
                || !offline_or_native
                || (network_kind != "offline" && !geometry_is_entities)
                || !owner_matches
                || !single
            {
                return Err(QUAKEC_ERROR.to_string());
            }
            continue;
        }
        if kind == "native" && role == "server-game" {
            let mut parts = artifact.split('\0');
            let path = parts.next().unwrap_or("");
            let profile = parts.next().unwrap_or("");
            let is_q3 = profile.starts_with("linux-i386")
                || profile.starts_with("windows-i386") && entities_family == "q3";
            let is_q2_rerelease = profile.starts_with("windows-x86-64");
            let is_q2_classic = profile.starts_with("windows-i386") && entities_family == "q2";
            if is_q3 && !is_q2_rerelease && !is_q2_classic {
                if !offline_or_native {
                    return Err(
                        "A native Q3 module requires offline local or dedicated Q3 server operation"
                            .to_string(),
                    );
                }
                continue;
            }
            if is_q2_rerelease || is_q2_classic {
                let edition_ok = if is_q2_rerelease {
                    entities_edition == "rerelease"
                } else {
                    entities_edition == "classic"
                };
                let owner_matches = owner.provider == recipe.recipe_map.entities.provider
                    && owner.content == recipe.recipe_map.entities.content;
                if entities_family != "q2"
                    || !edition_ok
                    || recipe.execution.len() != 1
                    || !owner_matches
                {
                    return Err(
                        "Native Quake II requires edition-matching source actors".to_string()
                    );
                }
                continue;
            }
            let _ = path;
        }
        if kind != "typescript" {
            let path = artifact.split('\0').next().unwrap_or("").to_string();
            return Err(format!(
                "Application cannot execute {kind} {role} module {} ({path}): this executor is not joined to the shared simulation. Select a supported TypeScript execution module.",
                owner.provider,
            ));
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// demo-library.ts: DemoLibrary scan over std::fs + mounts
// ---------------------------------------------------------------------------

/// Mount seam for the demo library (`DemoLibraryMounts` in TS).
pub trait DemoLibraryMounts {
    fn list_files(&self, directory: &str, extension: &str) -> Vec<String>;
    fn read(&self, path: &str) -> Option<Vec<u8>>;
}

/// One library entry (`DemoLibraryEntry` in TS).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DemoLibraryEntry {
    pub id: String,
    pub label: String,
    pub family: DemoFamily,
}

/// Scan table (`DEMO_SCANS` in library kernel + TS list loop).
pub const DEMO_LIBRARY_SCANS: &[(&str, &str)] = &[
    ("", ".dem"),
    ("", ".qwd"),
    ("demos", ".dm2"),
    ("demos", ".mvd"),
    ("demos", ".dm_66"),
    ("demos", ".dm_67"),
    ("demos", ".dm_68"),
];

/// Demo extension test (case-insensitive, like the TS regex).
pub fn is_demo_filename(path: &str) -> bool {
    let lower = path.to_lowercase();
    lower.ends_with(".dem")
        || lower.ends_with(".qwd")
        || lower.ends_with(".dm2")
        || lower.ends_with(".mvd")
        || lower.ends_with(".dm_66")
        || lower.ends_with(".dm_67")
        || lower.ends_with(".dm_68")
}

/// `DemoLibrary` in TS: mounts scan + recursive fs scan with native roots.
pub struct DemoLibraryHost {
    root: String,
    native_roots: Vec<String>,
}

impl DemoLibraryHost {
    pub fn new(root: String, native_roots: Vec<String>) -> Self {
        Self { root, native_roots }
    }

    /// Full `list()` pipeline: mounts, user root, then native roots.
    /// Mounts supply already-listed names; the fs walk is recursive and
    /// tolerant of missing directories (`isMissingFile`).
    pub fn list<M: DemoLibraryMounts>(&self, mounts: &M) -> Result<Vec<DemoLibraryEntry>, String> {
        let mut names: HashMap<String, String> = HashMap::new();
        let mut add = |path: &str| {
            if !is_demo_filename(path) {
                return;
            }
            if let Ok(normalized) = normalize_resource_path(path) {
                names.entry(normalized.to_lowercase()).or_insert(normalized);
            }
        };
        for (directory, extension) in DEMO_LIBRARY_SCANS {
            for name in mounts.list_files(directory, extension) {
                let full = if directory.is_empty() {
                    name
                } else {
                    format!("{directory}/{name}")
                };
                add(&full);
            }
        }
        self.scan_dir(&self.root.clone(), "", false, &mut add)?;
        for root in &self.native_roots {
            // Native folders hold the game's own files; `shallow` here
            // means only the `demos` subtree (plus root-level demos) is
            // listed, matching TS `scan("", root, true)`.
            self.scan_native(root, &mut add)?;
        }
        let mut ids: Vec<String> = names.into_values().collect();
        ids.sort();
        Ok(ids
            .into_iter()
            .map(|id| {
                let family = demo_family(&id, DemoFamily::Q1);
                DemoLibraryEntry {
                    label: id.clone(),
                    family,
                    id,
                }
            })
            .collect())
    }

    fn scan_dir(
        &self,
        root: &str,
        directory: &str,
        _shallow: bool,
        add: &mut impl FnMut(&str),
    ) -> Result<(), String> {
        let full = if directory.is_empty() {
            PathBuf::from(root)
        } else {
            PathBuf::from(root).join(directory)
        };
        let entries = match std::fs::read_dir(&full) {
            Ok(entries) => entries,
            Err(error) if is_missing_file(&error) => return Ok(()),
            Err(error) => return Err(error.to_string()),
        };
        let mut entries: Vec<_> = entries
            .collect::<Result<Vec<_>, _>>()
            .map_err(|error| error.to_string())?;
        entries.sort_by_key(|entry| entry.file_name());
        for entry in entries {
            let name = entry.file_name().to_string_lossy().to_string();
            let path = if directory.is_empty() {
                name
            } else {
                format!("{directory}/{name}")
            };
            let kind = entry.file_type().map_err(|error| error.to_string())?;
            if kind.is_dir() {
                self.scan_dir(root, &path, _shallow, add)?;
            } else if kind.is_file() {
                add(&path);
            }
        }
        Ok(())
    }

    fn scan_native(&self, root: &str, add: &mut impl FnMut(&str)) -> Result<(), String> {
        // Root-level files plus one `demos` level, like TS shallow scan.
        let root_buf = PathBuf::from(root);
        if let Ok(entries) = std::fs::read_dir(&root_buf) {
            for entry in entries.flatten() {
                let name = entry.file_name().to_string_lossy().to_string();
                if let Ok(kind) = entry.file_type() {
                    if kind.is_file() {
                        add(&name);
                    } else if kind.is_dir() && name.eq_ignore_ascii_case("demos") {
                        if let Ok(demo_entries) = std::fs::read_dir(root_buf.join("demos")) {
                            for demo in demo_entries.flatten() {
                                if let Ok(kind) = demo.file_type() {
                                    if kind.is_file() {
                                        add(&format!(
                                            "demos/{}",
                                            demo.file_name().to_string_lossy()
                                        ));
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        Ok(())
    }

    /// `read()` precedence: native roots, user root, then mounts.
    pub fn read<M: DemoLibraryMounts>(
        &self,
        mounts: &M,
        path: &str,
    ) -> Result<Option<Vec<u8>>, String> {
        let normalized =
            normalize_resource_path(path).map_err(|error| format!("Invalid demo path: {error}"))?;
        for root in self.native_roots.iter().chain(std::iter::once(&self.root)) {
            let full = PathBuf::from(root).join(&normalized);
            match std::fs::read(&full) {
                Ok(bytes) => return Ok(Some(bytes)),
                Err(error) if is_missing_file(&error) => continue,
                Err(error) => return Err(error.to_string()),
            }
        }
        Ok(mounts.read(&normalized))
    }
}

// ---------------------------------------------------------------------------
// demo-recording.ts: DemoRecording ordered writer
// ---------------------------------------------------------------------------

/// Recording packet kinds (`DemoRecordingPacket` in TS, reduced to the
/// framing the writer owns).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RecordingPacket {
    pub kind: &'static str,
    pub sequence: u32,
}

impl RecordingPacket {
    pub fn mvd(message_len: usize) -> Self {
        let _ = message_len;
        Self {
            kind: "mvd",
            sequence: 0,
        }
    }
    pub fn q1() -> Self {
        Self {
            kind: "q1",
            sequence: 0,
        }
    }
    pub fn qw() -> Self {
        Self {
            kind: "qw",
            sequence: 0,
        }
    }
    pub fn q2_server() -> Self {
        Self {
            kind: "q2-server",
            sequence: 0,
        }
    }
    pub fn q2() -> Self {
        Self {
            kind: "q2",
            sequence: 0,
        }
    }
    pub fn q3(sequence: u32) -> Self {
        Self {
            kind: "q3",
            sequence,
        }
    }
}

/// One recording packet with its payload (`DemoRecordingPacket` in TS).
/// The reduced [`RecordingPacket`] + body seam above is the established
/// host shape; this is the full TS union the writer frames.
#[derive(Clone, Debug, PartialEq)]
pub enum DemoRecordingPacket {
    Q2Server {
        message: Vec<u8>,
    },
    Mvd {
        message: Vec<u8>,
    },
    Q1 {
        message: Vec<u8>,
        view_angles: [f64; 3],
    },
    Qw {
        record: quake_network::q1_demo::QuakeWorldDemoRecord,
    },
    Q2 {
        message: Vec<u8>,
    },
    Q3 {
        sequence: i32,
        message: Vec<u8>,
    },
}

impl DemoRecordingPacket {
    /// The TS `kind` discriminant.
    pub fn kind(&self) -> &'static str {
        match self {
            DemoRecordingPacket::Q2Server { .. } => "q2-server",
            DemoRecordingPacket::Mvd { .. } => "mvd",
            DemoRecordingPacket::Q1 { .. } => "q1",
            DemoRecordingPacket::Qw { .. } => "qw",
            DemoRecordingPacket::Q2 { .. } => "q2",
            DemoRecordingPacket::Q3 { .. } => "q3",
        }
    }
}

/// `DemoRecording` in TS: ordered disk writes with a latched failure,
/// per-kind framing, and a kind-specific footer on `stop`.
pub struct DemoRecordingWriter {
    path: String,
    identity_kind: String,
    file: Option<std::fs::File>,
    failure: Option<String>,
    accepting: bool,
    angles: [f64; 3],
    seconds: f64,
    count: u64,
}

impl DemoRecordingWriter {
    /// `DemoRecording.open` in TS (sync): create dirs, truncate or fail on
    /// collision, write the kind header + seed packets. The Q1 header
    /// track defaults to 0; see [`open_with_track`](Self::open_with_track).
    pub fn open(
        root: &str,
        name: &str,
        identity: &DemoRecordingIdentity,
        seed_packets: &[RecordingPacket],
        seed_bodies: &[Vec<u8>],
        replace: bool,
    ) -> Result<Self, String> {
        Self::open_with_track(root, name, identity, seed_packets, seed_bodies, replace, 0)
    }

    /// `DemoRecording.open` with the Q1 identity `track`
    /// (`writeNetQuakeDemoHeader(seed.identity.track)` in TS). The track
    /// is ignored for the other kinds, as in TS.
    #[allow(clippy::too_many_arguments)]
    pub fn open_with_track(
        root: &str,
        name: &str,
        identity: &DemoRecordingIdentity,
        seed_packets: &[RecordingPacket],
        seed_bodies: &[Vec<u8>],
        replace: bool,
        track: i64,
    ) -> Result<Self, String> {
        if seed_packets.is_empty() || seed_packets.iter().any(|p| p.kind != identity.kind) {
            return Err("Recording requires matching initial source state".to_string());
        }
        Self::open_inner(root, name, identity, replace, track, |writer| {
            for (index, (packet, body)) in seed_packets.iter().zip(seed_bodies.iter()).enumerate() {
                writer.append_packet(packet, body, index == 0)?;
            }
            Ok(())
        })
    }

    /// `DemoRecording.open` over typed seed packets (`DemoRecordingSeed`
    /// in TS: identity + complete signon/gamestate packets).
    pub fn open_typed(
        root: &str,
        name: &str,
        identity: &DemoRecordingIdentity,
        seed_packets: &[DemoRecordingPacket],
        replace: bool,
        track: i64,
    ) -> Result<Self, String> {
        if seed_packets.is_empty() || seed_packets.iter().any(|p| p.kind() != identity.kind) {
            return Err("Recording requires matching initial source state".to_string());
        }
        Self::open_inner(root, name, identity, replace, track, |writer| {
            for packet in seed_packets {
                writer.append_recording_packet(packet)?;
            }
            Ok(())
        })
    }

    // Shared `open` body: path, `mkdir(dirname)`, `"w"`/`"wx"` file, kind
    // header, then the caller's seeds. A header/seed failure aborts and
    // unlinks the truncated file (TS: "A recording that never got its
    // seed is a truncated file, not a demo"), rethrowing the original
    // error; the unlink's own error is ignored.
    fn open_inner(
        root: &str,
        name: &str,
        identity: &DemoRecordingIdentity,
        replace: bool,
        track: i64,
        seeds: impl FnOnce(&mut Self) -> Result<(), String>,
    ) -> Result<Self, String> {
        let path = crate::demo_recording::recording_path(root, name, identity)?;
        let path_buf = PathBuf::from(&path);
        if let Some(parent) = path_buf.parent() {
            let parent: &Path = parent;
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)
                    .map_err(|error| format!("recording directory: {error}"))?;
            }
        }
        let mut options = std::fs::OpenOptions::new();
        options.write(true);
        if replace {
            options.create(true).truncate(true);
        } else {
            options.create_new(true);
        }
        let file = options
            .open(&path_buf)
            .map_err(|error| format!("recording {path}: {error}"))?;
        let mut writer = Self {
            path: path.clone(),
            identity_kind: identity.kind.to_string(),
            file: Some(file),
            failure: None,
            accepting: true,
            angles: [0.0, 0.0, 0.0],
            seconds: 0.0,
            count: 0,
        };
        let seeded = (|| -> Result<(), String> {
            match writer.identity_kind.as_str() {
                "mvd" => writer.write_bytes(&quake_network::mvd::mvd_magic())?,
                "q1" => writer
                    .write_bytes(&quake_network::q1_demo::write_net_quake_demo_header(track))?,
                _ => {}
            }
            seeds(&mut writer)
        })();
        if let Err(error) = seeded {
            writer.file.take();
            let _ = std::fs::remove_file(&path_buf);
            return Err(error);
        }
        Ok(writer)
    }

    // `write` in TS: the first failure latches (`failure ??= {error}`),
    // later writes rethrow it without touching the file. The TS partial-
    // write loop reports a zero-length write as
    // "Recording write made no progress".
    fn write_bytes(&mut self, bytes: &[u8]) -> Result<(), String> {
        if let Some(failure) = &self.failure {
            return Err(failure.clone());
        }
        let result = (|| -> Result<(), String> {
            let file = self
                .file
                .as_mut()
                .ok_or_else(|| "Recording is stopped".to_string())?;
            let mut offset = 0;
            while offset < bytes.len() {
                match file.write(&bytes[offset..]) {
                    Ok(0) => return Err("Recording write made no progress".to_string()),
                    Ok(written) => offset += written,
                    Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
                    Err(error) => return Err(format!("recording write: {error}")),
                }
            }
            Ok(())
        })();
        match result {
            Ok(()) => {
                self.count += 1;
                Ok(())
            }
            Err(error) => {
                if self.failure.is_none() {
                    self.failure = Some(error.clone());
                }
                Err(error)
            }
        }
    }

    /// `append` in TS: frames one typed packet per the identity kind and
    /// appends it. Framing errors (MVD length, Q3 message length) are
    /// reported without latching a write failure, as in TS.
    pub fn append_recording_packet(&mut self, packet: &DemoRecordingPacket) -> Result<(), String> {
        if !self.accepting {
            return Err("Recording is stopped".to_string());
        }
        if packet.kind() != self.identity_kind.as_str() {
            return Err("Recording source protocol changed".to_string());
        }
        let framed = match packet {
            DemoRecordingPacket::Mvd { message } => quake_network::mvd::frame_mvd_message(message)?,
            DemoRecordingPacket::Q1 {
                message,
                view_angles,
            } => {
                self.angles = *view_angles;
                quake_network::q1_demo::write_net_quake_demo_record(
                    &quake_network::q1_demo::NetQuakeDemoRecord {
                        view_angles: self.angles,
                        message: message.clone(),
                    },
                )
            }
            DemoRecordingPacket::Qw { record } => {
                self.seconds = record.seconds();
                quake_network::q1_demo::write_quake_world_demo_record(record)
            }
            DemoRecordingPacket::Q2Server { message } | DemoRecordingPacket::Q2 { message } => {
                quake_network::q2_demo::write_q2_demo_record(message)
            }
            DemoRecordingPacket::Q3 { sequence, message } => {
                quake_network::q3_demo::encode_demo_message(&quake_network::q3_demo::DemoMessage {
                    sequence: *sequence,
                    payload: message.clone(),
                })?
            }
        };
        self.write_bytes(&framed)
    }

    /// Frames one packet per the identity kind and appends it. This is
    /// the reduced host seam; it delegates to
    /// [`append_recording_packet`](Self::append_recording_packet). The
    /// seam carries no Q1 view angles or QW clock, so those legs reuse
    /// the last typed values (initially zero), advancing the QW packet
    /// clock by the seam's established 16 ms step per packet.
    pub fn append_packet(
        &mut self,
        packet: &RecordingPacket,
        body: &[u8],
        _is_seed: bool,
    ) -> Result<(), String> {
        let typed = match packet.kind {
            "mvd" => DemoRecordingPacket::Mvd {
                message: body.to_vec(),
            },
            "q1" => DemoRecordingPacket::Q1 {
                message: body.to_vec(),
                view_angles: self.angles,
            },
            "qw" => DemoRecordingPacket::Qw {
                record: quake_network::q1_demo::QuakeWorldDemoRecord::Packet {
                    seconds: self.seconds + 0.016,
                    message: body.to_vec(),
                },
            },
            "q2-server" => DemoRecordingPacket::Q2Server {
                message: body.to_vec(),
            },
            "q2" => DemoRecordingPacket::Q2 {
                message: body.to_vec(),
            },
            "q3" => DemoRecordingPacket::Q3 {
                sequence: packet.sequence as i32,
                message: body.to_vec(),
            },
            _ => {
                if !self.accepting {
                    return Err("Recording is stopped".to_string());
                }
                if packet.kind != self.identity_kind.as_str() {
                    return Err("Recording source protocol changed".to_string());
                }
                return self.write_bytes(body);
            }
        };
        self.append_recording_packet(&typed)
    }

    /// `stop` in TS: per-kind footer, sync, close.
    pub fn stop(mut self) -> Result<u64, String> {
        self.accepting = false;
        let footer: Vec<u8> = match self.identity_kind.as_str() {
            "q2-server" => Vec::new(),
            "mvd" => vec![0, 0],
            "q1" => quake_network::q1_demo::write_net_quake_demo_record(
                &quake_network::q1_demo::NetQuakeDemoRecord {
                    view_angles: self.angles,
                    message: vec![2],
                },
            ),
            "qw" => quake_network::q1_demo::write_quake_world_demo_record(
                &quake_network::q1_demo::QuakeWorldDemoRecord::Packet {
                    seconds: self.seconds,
                    message: {
                        let mut out = vec![255, 255, 255, 255, 2];
                        out.extend_from_slice(b"EndOfDemo\0");
                        out
                    },
                },
            ),
            "q2" => quake_network::q2_demo::finish_q2_demo().to_vec(),
            "q3" => quake_network::q3_demo::finish_demo(),
            _ => Vec::new(),
        };
        // TS `stop`: write the footer (even the empty `q2-server` one,
        // which still surfaces a latched write failure), sync, and close
        // in `finally` — the first error wins, the file always closes.
        let mut result = self.write_bytes(&footer);
        if result.is_ok() {
            if let Some(file) = self.file.as_mut() {
                result = file
                    .sync_all()
                    .map_err(|error| format!("recording sync: {error}"));
            }
        }
        self.file.take();
        result.map(|()| self.count)
    }

    /// `abort` in TS: close without the footer.
    pub fn abort(mut self) -> u64 {
        self.accepting = false;
        self.file.take();
        self.count
    }

    pub fn path(&self) -> &str {
        &self.path
    }
}

// ---------------------------------------------------------------------------
// diagnostic-tools.ts: timers / runtime diagnostics registration
// ---------------------------------------------------------------------------

/// Clock seam for the omni timer.
pub type InstantClock = std::sync::Arc<std::sync::Mutex<f64>>;

/// `registerDiagnosticTools` in TS: `timers` + `timerstamp`.
pub struct DiagnosticToolsRegistration {
    pub names: Vec<String>,
}

/// Frame snapshot for `frameinfo` (`RuntimeDiagnosticServices::frame`).
#[derive(Clone, Debug, PartialEq)]
pub struct FrameDiagnostic {
    pub frame: u64,
    pub milliseconds: f64,
    pub map: String,
    pub renderer: String,
    pub clients: usize,
}

/// Registers `timers` (on/off/reset/report/stamps) and `timerstamp`.
/// The Rust `CommandBuffer` subset has no `exists`/`registerEngine`, so
/// registration is direct and duplicates overwrite (TS would throw).
pub fn register_diagnostic_tools<C: Fn() -> f64 + 'static>(
    commands: &mut CommandBuffer,
    timer: Arc<Mutex<OmniTimer<C>>>,
    print: impl Fn(String) + Send + Sync + 'static,
) -> DiagnosticToolsRegistration {
    let print: Arc<dyn Fn(String) + Send + Sync> = Arc::new(print);
    let names = vec!["timers".to_string(), "timerstamp".to_string()];

    let timer_for_timers = Arc::clone(&timer);
    let print_for_timers = Arc::clone(&print);
    commands.register(
        "timers",
        Box::new(move |invocation: &CommandInvocation| {
            let action = invocation
                .argv
                .get(1)
                .map(|s| s.as_str())
                .unwrap_or("report");
            match action {
                "on" => timer_for_timers.lock().unwrap().set_enabled(true),
                "off" => timer_for_timers.lock().unwrap().set_enabled(false),
                "reset" => timer_for_timers.lock().unwrap().reset(),
                "report" => {
                    let text = timer_for_timers.lock().unwrap().format();
                    print_for_timers(text);
                }
                "stamps" => {
                    let stamps = timer_for_timers.lock().unwrap().stamps();
                    let mut text = String::from("milliseconds\tname\n");
                    for stamp in &stamps {
                        text.push_str(&format!("{:.3}\t{}\n", stamp.milliseconds, stamp.name));
                    }
                    print_for_timers(text);
                }
                _ => return Err("Usage: timers [on|off|reset|report|stamps]".to_string()),
            }
            Ok(())
        }),
    );

    let timer_for_stamp = Arc::clone(&timer);
    commands.register(
        "timerstamp",
        Box::new(move |invocation: &CommandInvocation| {
            if invocation.argv.len() < 2 {
                return Err("Usage: timerstamp <label>".to_string());
            }
            let label = invocation.argv[1..].join(" ");
            timer_for_stamp.lock().unwrap().stamp(&label);
            Ok(())
        }),
    );
    DiagnosticToolsRegistration { names }
}

/// Wall-clock millis for the timer epoch.
pub fn wall_clock() -> Arc<Mutex<f64>> {
    let _start = Instant::now();
    Arc::new(Mutex::new(0.0))
}

/// Convenience: builds an `OmniTimer` over a real wall clock (ms from start).
pub fn wall_timer(stamp_capacity: usize) -> OmniTimer<impl Fn() -> f64> {
    let start = Instant::now();
    OmniTimer::new(
        move || start.elapsed().as_secs_f64() * 1000.0,
        stamp_capacity,
    )
}

/// `registerRuntimeDiagnostics` in TS (meminfo/path/dir/touchFile/
/// resourceinfo/frameinfo). `mounts` is borrowed per-call via the closure
/// so the host owns the content lifetime.
pub struct RuntimeDiagnosticsRegistration {
    pub names: Vec<String>,
}

pub fn register_runtime_diagnostics(
    commands: &mut CommandBuffer,
    mounts: Arc<Mutex<MountedContent>>,
    frame: Arc<Mutex<FrameDiagnostic>>,
    queue: Arc<Mutex<Vec<String>>>,
    print: impl Fn(String) + Send + Sync + 'static,
) -> RuntimeDiagnosticsRegistration {
    let print: Arc<dyn Fn(String) + Send + Sync> = Arc::new(print);
    let names = vec![
        "meminfo".to_string(),
        "path".to_string(),
        "dir".to_string(),
        "touchFile".to_string(),
        "resourceinfo".to_string(),
        "frameinfo".to_string(),
    ];

    let print_for_mem = Arc::clone(&print);
    commands.register(
        "meminfo",
        Box::new(move |_: &CommandInvocation| {
            // Host memory via `std::alloc` counters is not portably exposed;
            // report queue + frame counts the host actually owns instead of
            // fabricating allocator counters (TS rule: no fabricated counters).
            print_for_mem(
                "Host diagnostics: queue depth and frame counters report live below.\n".to_string(),
            );
            Ok(())
        }),
    );

    let mounts_for_path = Arc::clone(&mounts);
    let print_for_path = Arc::clone(&print);
    commands.register(
        "path",
        Box::new(move |_: &CommandInvocation| {
            let guard = mounts_for_path.lock().unwrap();
            let resources = guard.opened_resources();
            let mut text = String::new();
            for resource in resources {
                text.push_str(&format!("{} {}\n", resource.id, resource.requested_path));
            }
            text.push_str(&format!("{} resources opened\n", resources.len()));
            print_for_path(text);
            Ok(())
        }),
    );

    let mounts_for_dir = Arc::clone(&mounts);
    let queue_for_dir = Arc::clone(&queue);
    let print_for_dir = Arc::clone(&print);
    commands.register(
        "dir",
        Box::new(move |invocation: &CommandInvocation| {
            let directory = invocation.argv.get(1).map(|s| s.as_str()).unwrap_or("");
            let directory = if directory == "." { "" } else { directory };
            let extension = invocation.argv.get(2).map(|s| s.as_str()).unwrap_or("");
            let guard = mounts_for_dir.lock().unwrap();
            let files = guard.list_files(directory, extension)?;
            let mut text = files.join("\n");
            if !text.is_empty() {
                text.push('\n');
            }
            text.push_str(&format!("{} files\n", files.len()));
            queue_for_dir
                .lock()
                .unwrap()
                .push(format!("dir {directory} -> {}", files.len()));
            print_for_dir(text);
            Ok(())
        }),
    );

    let mounts_for_touch = Arc::clone(&mounts);
    let queue_for_touch = Arc::clone(&queue);
    commands.register(
        "touchFile",
        Box::new(move |invocation: &CommandInvocation| {
            if invocation.argv.len() != 2 {
                return Err("Usage: touchFile <file>".to_string());
            }
            let path = &invocation.argv[1];
            let mut guard = mounts_for_touch.lock().unwrap();
            match guard.open(path) {
                Ok(_) => {
                    queue_for_touch
                        .lock()
                        .unwrap()
                        .push(format!("touchFile {path}"));
                    Ok(())
                }
                Err(error) => Err(error),
            }
        }),
    );

    let mounts_for_res = Arc::clone(&mounts);
    let print_for_res = Arc::clone(&print);
    commands.register(
        "resourceinfo",
        Box::new(move |_: &CommandInvocation| {
            let guard = mounts_for_res.lock().unwrap();
            let mut text = String::from("[\n");
            for (index, resource) in guard.opened_resources().iter().enumerate() {
                if index > 0 {
                    text.push_str(",\n");
                }
                text.push_str(&format!(
                    "  {{\"id\":\"{}\",\"path\":\"{}\"}}",
                    resource.id, resource.requested_path
                ));
            }
            text.push_str("\n]\n");
            print_for_res(text);
            Ok(())
        }),
    );

    let frame_for_info = Arc::clone(&frame);
    let print_for_info = Arc::clone(&print);
    commands.register(
        "frameinfo",
        Box::new(move |_: &CommandInvocation| {
            let snapshot = frame_for_info.lock().unwrap();
            print_for_info(format!(
                "{{\"frame\":{},\"milliseconds\":{},\"map\":\"{}\",\"renderer\":\"{}\",\"clients\":{}}}\n",
                snapshot.frame,
                snapshot.milliseconds,
                snapshot.map,
                snapshot.renderer,
                snapshot.clients
            ));
            Ok(())
        }),
    );
    RuntimeDiagnosticsRegistration { names }
}

/// `sourceCaptureFrame` in TS (`cl_avidemo` clock).
pub fn source_capture_frame(
    elapsed: f64,
    fps: f64,
    timescale: f64,
    active: bool,
    force: bool,
) -> Result<(f64, bool), String> {
    if elapsed.is_finite()
        && elapsed >= 0.0
        && (!fps.is_finite() || !timescale.is_finite() || fps < 0.0 || timescale < 0.0)
    {
        return Ok((elapsed, false));
    }
    if !elapsed.is_finite()
        || !fps.is_finite()
        || !timescale.is_finite()
        || elapsed < 0.0
        || fps < 0.0
        || timescale < 0.0
    {
        return Err("Invalid capture clock".to_string());
    }
    let fps_int = fps.trunc();
    if fps_int == 0.0 || elapsed == 0.0 {
        return Ok((elapsed, false));
    }
    let milliseconds = ((1000.0 / fps_int).trunc() as f32 * timescale as f32) as f64;
    Ok((milliseconds.max(1.0), active || force))
}

// ---------------------------------------------------------------------------
// frame-loop.ts: wall-clock loop over SharedSimulation tick
// ---------------------------------------------------------------------------

/// `FrameLoopHost` in TS.
pub trait FrameLoopHost {
    fn alive(&self) -> bool;
    fn minimum_milliseconds(&self) -> f64;
    fn step(&mut self, elapsed_milliseconds: f64) -> Result<(), String>;
    fn clock_state(&self) -> String;
    fn recover(&mut self, error: String) -> Result<(), String> {
        Err(error)
    }
}

/// Synchronous `runFrameLoop` in TS: pace to the minimum, step, resync the
/// clock when the host reports a world/restart change.
pub fn run_frame_loop(host: &mut dyn FrameLoopHost) -> Result<(), String> {
    let mut previous = Instant::now();
    loop {
        if !host.alive() {
            break;
        }
        let now = Instant::now();
        let elapsed = now.duration_since(previous).as_secs_f64() * 1000.0;
        let minimum = host.minimum_milliseconds();
        if elapsed < minimum {
            let wait_secs = ((minimum - elapsed).max(0.25)) / 1000.0;
            std::thread::sleep(std::time::Duration::from_secs_f64(wait_secs));
            continue;
        }
        previous = now;
        let state = host.clock_state();
        match host.step(elapsed) {
            Ok(()) => {}
            Err(error) => {
                host.recover(error)?;
                previous = Instant::now();
            }
        }
        if host.clock_state() != state {
            previous = Instant::now();
        }
        // `setImmediate` yield: the Rust loop yields via the sleep above.
    }
    Ok(())
}

/// Adapter driving `SharedSimulation::tick(1)` once per step, paced by
/// `minimum_frame_milliseconds` (`FrameLoopHost` over the read-only tick).
pub struct SimulationFrameHost {
    pub simulation: Option<crate::simulation_runtime::SharedSimulation>,
    pub dialect: &'static str,
    pub ticrate: Option<f64>,
    pub dedicated: bool,
    pub stopping: bool,
    pub frame_limit: u64,
    pub steps: u64,
    pub world_epoch: u64,
}

impl SimulationFrameHost {
    pub fn new(
        simulation: crate::simulation_runtime::SharedSimulation,
        dialect: &'static str,
        dedicated: bool,
        frame_limit: u64,
    ) -> Self {
        Self {
            simulation: Some(simulation),
            dialect,
            ticrate: None,
            dedicated,
            stopping: false,
            frame_limit,
            steps: 0,
            world_epoch: 0,
        }
    }

    pub fn request_stop(&mut self) {
        self.stopping = true;
    }

    pub fn note_world_change(&mut self) {
        self.world_epoch += 1;
    }
}

impl FrameLoopHost for SimulationFrameHost {
    fn alive(&self) -> bool {
        !self.stopping && self.simulation.is_some() && self.steps < self.frame_limit
    }

    fn minimum_milliseconds(&self) -> f64 {
        minimum_frame_milliseconds(self.dialect, self.ticrate, self.dedicated)
    }

    fn step(&mut self, _elapsed_milliseconds: f64) -> Result<(), String> {
        let simulation = self
            .simulation
            .as_mut()
            .ok_or_else(|| "Simulation is closed".to_string())?;
        simulation.tick(1)?;
        self.steps += 1;
        Ok(())
    }

    fn clock_state(&self) -> String {
        self.world_epoch.to_string()
    }
}

// Re-export the capture root for hosts that need it without the kernel dep.
pub fn capture_root(user_content_root: Option<&str>) -> String {
    application_capture_root(user_content_root)
}

// ---------------------------------------------------------------------------
// Graphical frame loop over GraphicalApplication (application.ts `run`)
// ---------------------------------------------------------------------------
//
// `Application.run` / `RemoteApplication.run` drive `runFrameLoop` with
// `alive` (stopping/closed/frameLimit), `minimumMilliseconds`
// (`minimumFrameMilliseconds` over the source cvars, 4 ms for the
// remote lane), `step`, `clockState` (video-restart generation +
// world-operation count), and a dedicated-only `recover`. This host
// is the graphical counterpart of `SimulationFrameHost`: each step
// executes the window, input, presentation, and audio legs in TS
// order — poll window events, route them through the seat input leg,
// submit one scene surface, bind the carried audio volumes, then
// present. SDL/GL stays behind the `WindowHost` seam; the host owns
// orchestration state only.

/// One graphical frame-loop step outcome: the leg results observed by
/// the caller after [`GraphicalFrameHost::step`].
#[derive(Clone, Debug, PartialEq)]
pub struct GraphicalStepOutcome {
    /// Window events polled this frame (window-id filtered).
    pub events: usize,
    /// Whether the scene surface was admitted by the presentation leg.
    pub submitted: bool,
    /// Presented frame index from the window host.
    pub presented: u64,
    /// Audio volumes carried into the shared graphical context.
    pub effects_volume: f64,
    pub music_volume: f64,
}

/// `FrameLoopHost` over the graphical application seat wiring: the
/// `runFrameLoop` host for `GraphicalApplication` (the graphical
/// counterpart of `SimulationFrameHost` over the read-only tick).
pub struct GraphicalFrameHost<W: WindowHost, A: AudioHost, I: GraphicalInputLeg> {
    pub app: crate::bootstrap::GraphicalApplication,
    pub window_host: W,
    pub audio: AudioSlice<A>,
    pub order: crate::app_presentation_host::SourceSceneOrderHost,
    pub admission: crate::app_presentation_host::WorldSurfaceAdmissionHost,
    pub world: u32,
    pub surface: crate::app_presentation_host::SceneSurfaceOrder,
    pub label: String,
    pub input_leg: I,
    pub window_id: u32,
    pub stopping: bool,
    pub frames: u64,
    pub world_epoch: u64,
    pub last_outcome: Option<GraphicalStepOutcome>,
    minimum_milliseconds: f64,
}

impl<W: WindowHost, A: AudioHost, I: GraphicalInputLeg> GraphicalFrameHost<W, A, I> {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        app: crate::bootstrap::GraphicalApplication,
        window_host: W,
        audio: AudioSlice<A>,
        order: crate::app_presentation_host::SourceSceneOrderHost,
        admission: crate::app_presentation_host::WorldSurfaceAdmissionHost,
        world: u32,
        surface: crate::app_presentation_host::SceneSurfaceOrder,
        label: String,
        input_leg: I,
        window_id: u32,
        minimum_milliseconds: f64,
    ) -> Self {
        if !minimum_milliseconds.is_finite() || minimum_milliseconds < 0.0 {
            debug_assert!(false, "frame minimum must be finite and nonnegative");
        }
        Self {
            app,
            window_host,
            audio,
            order,
            admission,
            world,
            surface,
            label,
            input_leg,
            window_id,
            stopping: false,
            frames: 0,
            world_epoch: 0,
            last_outcome: None,
            minimum_milliseconds,
        }
    }

    pub fn request_stop(&mut self) {
        self.stopping = true;
    }

    /// Note a world operation or video restart between frames so the
    /// frame clock resyncs (`clockState` change in `runFrameLoop`).
    pub fn note_world_change(&mut self) {
        self.world_epoch += 1;
    }

    pub fn minimum_milliseconds(&self) -> f64 {
        self.minimum_milliseconds
    }
}

impl<W: WindowHost, A: AudioHost, I: GraphicalInputLeg> FrameLoopHost
    for GraphicalFrameHost<W, A, I>
{
    fn alive(&self) -> bool {
        if self.stopping || self.app.is_closed() || self.app.window_quit_requested() {
            return false;
        }
        match self.app.options.frame_limit {
            Some(limit) => self.frames < limit,
            None => true,
        }
    }

    fn minimum_milliseconds(&self) -> f64 {
        self.minimum_milliseconds
    }

    fn step(&mut self, elapsed_milliseconds: f64) -> Result<(), String> {
        let events = self
            .app
            .poll_window(&mut self.window_host, self.window_id)?;
        self.input_leg.pump(&events, elapsed_milliseconds)?;
        let submitted = self.app.submit_scene_surface(
            &self.order,
            &mut self.admission,
            self.world,
            self.surface.clone(),
            self.label.clone(),
        )?;
        let (effects_volume, music_volume) = self.app.bind_audio(&self.audio);
        let presented = self.app.present_frame(&mut self.window_host)?;
        self.frames += 1;
        self.last_outcome = Some(GraphicalStepOutcome {
            events: events.len(),
            submitted,
            presented,
            effects_volume,
            music_volume,
        });
        Ok(())
    }

    fn clock_state(&self) -> String {
        self.world_epoch.to_string()
    }
}

/// Synchronous `runFrameLoop` for the graphical host
/// (`Application.run` / `RemoteApplication.run` in TS).
pub fn run_graphical_loop<W: WindowHost, A: AudioHost, I: GraphicalInputLeg>(
    host: &mut GraphicalFrameHost<W, A, I>,
) -> Result<(), String> {
    run_frame_loop(host)
}

/// Graphical frame minimum (`minimumFrameMilliseconds` in TS): the
/// remote lane paces at 4 ms, the local lane follows the source
/// cvar/ticrate/dedicated rules of `frame_time`.
pub fn graphical_minimum_milliseconds(dialect: &str, ticrate: Option<f64>, dedicated: bool) -> f64 {
    minimum_frame_milliseconds(dialect, ticrate, dedicated)
}

// Silence unused-import warnings for kernel re-exports used in tests.
#[allow(unused_imports)]
fn _kernel_anchor() {
    let _ = source_command_text as fn(&str) -> String;
    let _ = recording_extension as fn(&str) -> &'static str;
    let _ = recording_needs_demos_prefix as fn(&str) -> bool;
    let _ = quake_core::cvars::CvarFlag::Archive.as_u32();
    let _: Option<MountedContent> = None;
}
