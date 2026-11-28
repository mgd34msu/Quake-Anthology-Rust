// SPDX-License-Identifier: GPL-2.0-or-later
//! Row-parallel threaded pump.
//! Port of `render/cpu/row-parallel.ts` (`RowParallelPool`) and
//! `render/cpu/row-worker.ts` worker loop, adapted from Node `worker_threads`
//! + `SharedArrayBuffer`/`Atomics` to `std::thread` channels.
//!
//! The coordinator sends the same `TriangleSetup` list to every worker via
//! `std::sync::mpsc` channels. To keep setups `Send` across threads despite
//! `BatchLighting` holding `Rc`, the pump encodes each setup into a
//! `SendableSetup` (owned `Vec` storage) and workers reconstruct a
//! `TriangleSetup` per band. Bands are `max(1, ceil(height/(workers*4)))`
//! with `ceil(height/bandRows)` bands; each band is claimed atomically and
//! rasterized in draw order over the shared framebuffer, so output is
//! bit-identical to the serial band loop. Workers signal readiness before
//! the pool is returned, spawn failures are reported through the `failed`
//! callback, and a panicking worker records its (truncated) message and
//! still signals completion instead of hanging the coordinator.

use crate::cpu_lighting::CpuTriangleLighting;
use crate::resources::DepthImageLevel;
use crate::submissions::{
    BatchFog, BatchLighting, Q2FragmentLight, Q2ModelShadowLight, Q2ShadowAtlas, Q2WorldPass,
};
use crate::triangle_kernel::{run_triangle_rows, BoundTexture, Framebuffer, Sample, TriangleSetup};
use quake_contracts::math::Vec3;
use std::sync::{
    atomic::{AtomicBool, AtomicUsize, Ordering},
    mpsc, Arc, Mutex,
};

pub const ROW_LEVEL_BUDGET_BYTES: usize = 96 * 1024 * 1024;

/// `fail` in `render/cpu/row-worker.ts` truncates the error text before
/// encoding it into the shared error buffer (`text.slice(0, 1024)`).
/// JavaScript `slice` counts UTF-16 code units, not characters, so an
/// astral-plane character counts twice; a slice that splits a surrogate
/// pair leaves a lone surrogate, which `TextEncoder` encodes as U+FFFD.
const ROW_ERROR_CODE_UNIT_LIMIT: usize = 1024;

/// Coordinator readiness deadline: `RowParallelPool` in
/// `render/cpu/row-parallel.ts` waits 30s for workers to become ready.
const ROW_READY_DEADLINE: std::time::Duration = std::time::Duration::from_secs(30);

/// Stores a worker error in the shared error slot, truncated to
/// `ROW_ERROR_CODE_UNIT_LIMIT` UTF-16 code units like the
/// `text.slice(0, 1024)` in `fail` (`render/cpu/row-worker.ts`).
/// `String::from_utf16_lossy` encodes a slice-split surrogate as U+FFFD,
/// matching `TextEncoder` on a lone surrogate.
fn store_worker_error(slot: &Arc<Mutex<Option<String>>>, text: String) {
    let units: Vec<u16> = text
        .encode_utf16()
        .take(ROW_ERROR_CODE_UNIT_LIMIT)
        .collect();
    let truncated: String = String::from_utf16_lossy(&units);
    if let Ok(mut guard) = slot.lock() {
        *guard = Some(truncated);
    }
}

/// Extracts a human-readable message from a panic payload.
fn panic_message(payload: Box<dyn std::any::Any + Send>) -> String {
    if let Some(text) = payload.downcast_ref::<&str>() {
        (*text).to_string()
    } else if let Some(text) = payload.downcast_ref::<String>() {
        text.clone()
    } else {
        "Row-parallel worker panicked".to_string()
    }
}

pub fn configured_worker_count() -> usize {
    if let Ok(raw) = std::env::var("QTS_CPU_WORKERS") {
        if let Ok(parsed) = raw.parse::<i64>() {
            return (parsed.clamp(0, 16)) as usize;
        }
        return 0;
    }
    let available = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(1);
    if available <= 1 {
        0
    } else {
        (available - 1).min(4)
    }
}

pub fn row_band_count(height: usize, band_rows: usize) -> usize {
    let band_rows = band_rows.max(1);
    height.div_ceil(band_rows)
}

pub fn default_band_rows(height: usize, workers: usize) -> usize {
    let denom = (workers.max(1) * 4).max(1);
    height.div_ceil(denom).max(1)
}

#[derive(Clone, Debug)]
enum SendableLighting {
    Vertex,
    VertexOverbright {
        scale: f64,
    },
    Q2World {
        pass: Q2WorldPass,
        atlas: Option<Q2ShadowAtlas>,
        lights: Vec<Q2FragmentLight>,
        world_positions: Vec<Vec3>,
        normals: Vec<Vec3>,
        shade_scale: Option<f64>,
    },
    Q2ModelShadow {
        world_positions: Vec<Vec3>,
        lights: Vec<Q2ModelShadowLight>,
        shade_scale: f64,
        atlas: Q2ShadowAtlas,
    },
}

impl SendableLighting {
    fn from_batch(l: &BatchLighting) -> Self {
        match l {
            BatchLighting::Vertex => Self::Vertex,
            BatchLighting::VertexOverbright { scale } => Self::VertexOverbright { scale: *scale },
            BatchLighting::Q2World {
                pass,
                atlas,
                lights,
                world_positions,
                normals,
                shade_scale,
            } => Self::Q2World {
                pass: *pass,
                atlas: atlas.as_ref().map(|a| **a),
                lights: lights.as_ref().clone(),
                world_positions: world_positions.clone(),
                normals: normals.clone(),
                shade_scale: *shade_scale,
            },
            BatchLighting::Q2ModelShadow {
                world_positions,
                lights,
                shade_scale,
                atlas,
            } => Self::Q2ModelShadow {
                world_positions: world_positions.clone(),
                lights: lights.as_ref().clone(),
                shade_scale: *shade_scale,
                atlas: **atlas,
            },
        }
    }
    fn to_batch(&self) -> BatchLighting {
        match self {
            Self::Vertex => BatchLighting::Vertex,
            Self::VertexOverbright { scale } => BatchLighting::VertexOverbright { scale: *scale },
            Self::Q2World {
                pass,
                atlas,
                lights,
                world_positions,
                normals,
                shade_scale,
            } => BatchLighting::Q2World {
                pass: *pass,
                atlas: atlas.map(std::rc::Rc::new),
                lights: std::rc::Rc::new(lights.clone()),
                world_positions: world_positions.clone(),
                normals: normals.clone(),
                shade_scale: *shade_scale,
            },
            Self::Q2ModelShadow {
                world_positions,
                lights,
                shade_scale,
                atlas,
            } => BatchLighting::Q2ModelShadow {
                world_positions: world_positions.clone(),
                lights: std::rc::Rc::new(lights.clone()),
                shade_scale: *shade_scale,
                atlas: std::rc::Rc::new(*atlas),
            },
        }
    }
}

#[derive(Clone, Debug)]
struct SendableSetup {
    fog_depth_scale: f64,
    fog: Option<BatchFog>,
    luminance_alpha: bool,
    lighting_params: SendableLighting,
    lighting_depth: Option<DepthImageLevel>,
    lighting_positions: [Vec3; 3],
    lighting_normals: [Vec3; 3],
    min_x: i64,
    max_x: i64,
    min_y: i64,
    max_y: i64,
    inverse_area: f64,
    depth_near: f64,
    depth_far: f64,
    edge_ax: f64,
    edge_ay: f64,
    edge_ac: f64,
    edge_bx: f64,
    edge_by: f64,
    edge_bc: f64,
    edge_cx: f64,
    edge_cy: f64,
    edge_cc: f64,
    attribute_ax: f64,
    attribute_ay: f64,
    attribute_ac: f64,
    attribute_bx: f64,
    attribute_by: f64,
    attribute_bc: f64,
    attribute_cx: f64,
    attribute_cy: f64,
    attribute_cc: f64,
    az: f64,
    bz: f64,
    cz: f64,
    polygon_depth_offset: f64,
    plane_depth: f64,
    aiw: f64,
    biw: f64,
    ciw: f64,
    au: f64,
    bu: f64,
    cu: f64,
    av: f64,
    bv: f64,
    cv: f64,
    au2: f64,
    bu2: f64,
    cu2: f64,
    av2: f64,
    bv2: f64,
    cv2: f64,
    ar: f64,
    br: f64,
    cr: f64,
    ag: f64,
    bg: f64,
    cg: f64,
    ab: f64,
    bb: f64,
    cb: f64,
    aa: f64,
    ba: f64,
    ca: f64,
    edge_a_inclusive: bool,
    edge_b_inclusive: bool,
    edge_c_inclusive: bool,
    white: bool,
    depth_write: bool,
    stencil_enabled: bool,
    color_write: bool,
    texture_consumed: bool,
    primary_alpha: bool,
    secondary_alpha: bool,
    constant_depth: bool,
    width: i64,
    height: i64,
    blend_source: crate::submissions::BlendFactor,
    blend_destination: crate::submissions::BlendFactor,
    alpha_bits: u32,
    blending: crate::triangle_kernel::Blending,
    depth_test: crate::submissions::DepthTest,
    alpha_test: crate::submissions::AlphaTest,
    secondary_environment: Option<crate::triangle_kernel::TextureEnvironment>,
    texture: BoundTexture,
    secondary_texture: BoundTexture,
    derivative: crate::triangle_kernel::TexturePlaneDerivative,
    secondary_derivative: crate::triangle_kernel::TexturePlaneDerivative,
    stencil_function: crate::triangle_kernel::StencilFunction,
    stencil_compare_mask: u32,
    stencil_write_mask: u32,
    stencil_maximum: u32,
    stencil_depth_fail: crate::triangle_kernel::StencilOperation,
    stencil_depth_pass: crate::triangle_kernel::StencilOperation,
}

impl SendableSetup {
    fn from_setup(s: &TriangleSetup) -> Self {
        Self {
            fog_depth_scale: s.fog_depth_scale,
            fog: s.fog.clone(),
            luminance_alpha: s.luminance_alpha,
            lighting_params: SendableLighting::from_batch(&s.lighting.parameters),
            lighting_depth: s.lighting.depth.clone(),
            lighting_positions: s.lighting.positions,
            lighting_normals: s.lighting.normals,
            min_x: s.min_x,
            max_x: s.max_x,
            min_y: s.min_y,
            max_y: s.max_y,
            inverse_area: s.inverse_area,
            depth_near: s.depth_near,
            depth_far: s.depth_far,
            edge_ax: s.edge_ax,
            edge_ay: s.edge_ay,
            edge_ac: s.edge_ac,
            edge_bx: s.edge_bx,
            edge_by: s.edge_by,
            edge_bc: s.edge_bc,
            edge_cx: s.edge_cx,
            edge_cy: s.edge_cy,
            edge_cc: s.edge_cc,
            attribute_ax: s.attribute_ax,
            attribute_ay: s.attribute_ay,
            attribute_ac: s.attribute_ac,
            attribute_bx: s.attribute_bx,
            attribute_by: s.attribute_by,
            attribute_bc: s.attribute_bc,
            attribute_cx: s.attribute_cx,
            attribute_cy: s.attribute_cy,
            attribute_cc: s.attribute_cc,
            az: s.az,
            bz: s.bz,
            cz: s.cz,
            polygon_depth_offset: s.polygon_depth_offset,
            plane_depth: s.plane_depth,
            aiw: s.aiw,
            biw: s.biw,
            ciw: s.ciw,
            au: s.au,
            bu: s.bu,
            cu: s.cu,
            av: s.av,
            bv: s.bv,
            cv: s.cv,
            au2: s.au2,
            bu2: s.bu2,
            cu2: s.cu2,
            av2: s.av2,
            bv2: s.bv2,
            cv2: s.cv2,
            ar: s.ar,
            br: s.br,
            cr: s.cr,
            ag: s.ag,
            bg: s.bg,
            cg: s.cg,
            ab: s.ab,
            bb: s.bb,
            cb: s.cb,
            aa: s.aa,
            ba: s.ba,
            ca: s.ca,
            edge_a_inclusive: s.edge_a_inclusive,
            edge_b_inclusive: s.edge_b_inclusive,
            edge_c_inclusive: s.edge_c_inclusive,
            white: s.white,
            depth_write: s.depth_write,
            stencil_enabled: s.stencil_enabled,
            color_write: s.color_write,
            texture_consumed: s.texture_consumed,
            primary_alpha: s.primary_alpha,
            secondary_alpha: s.secondary_alpha,
            constant_depth: s.constant_depth,
            width: s.width,
            height: s.height,
            blend_source: s.blend_source,
            blend_destination: s.blend_destination,
            alpha_bits: s.alpha_bits,
            blending: s.blending,
            depth_test: s.depth_test,
            alpha_test: s.alpha_test,
            secondary_environment: s.secondary_environment,
            texture: s.texture.clone(),
            secondary_texture: s.secondary_texture.clone(),
            derivative: s.derivative,
            secondary_derivative: s.secondary_derivative,
            stencil_function: s.stencil_function,
            stencil_compare_mask: s.stencil_compare_mask,
            stencil_write_mask: s.stencil_write_mask,
            stencil_maximum: s.stencil_maximum,
            stencil_depth_fail: s.stencil_depth_fail,
            stencil_depth_pass: s.stencil_depth_pass,
        }
    }
    fn to_setup(&self) -> TriangleSetup {
        TriangleSetup {
            fog_depth_scale: self.fog_depth_scale,
            fog: self.fog.clone(),
            luminance_alpha: self.luminance_alpha,
            lighting: CpuTriangleLighting {
                parameters: self.lighting_params.to_batch(),
                depth: self.lighting_depth.clone(),
                positions: self.lighting_positions,
                normals: self.lighting_normals,
            },
            min_x: self.min_x,
            max_x: self.max_x,
            min_y: self.min_y,
            max_y: self.max_y,
            inverse_area: self.inverse_area,
            depth_near: self.depth_near,
            depth_far: self.depth_far,
            edge_ax: self.edge_ax,
            edge_ay: self.edge_ay,
            edge_ac: self.edge_ac,
            edge_bx: self.edge_bx,
            edge_by: self.edge_by,
            edge_bc: self.edge_bc,
            edge_cx: self.edge_cx,
            edge_cy: self.edge_cy,
            edge_cc: self.edge_cc,
            attribute_ax: self.attribute_ax,
            attribute_ay: self.attribute_ay,
            attribute_ac: self.attribute_ac,
            attribute_bx: self.attribute_bx,
            attribute_by: self.attribute_by,
            attribute_bc: self.attribute_bc,
            attribute_cx: self.attribute_cx,
            attribute_cy: self.attribute_cy,
            attribute_cc: self.attribute_cc,
            az: self.az,
            bz: self.bz,
            cz: self.cz,
            polygon_depth_offset: self.polygon_depth_offset,
            plane_depth: self.plane_depth,
            aiw: self.aiw,
            biw: self.biw,
            ciw: self.ciw,
            au: self.au,
            bu: self.bu,
            cu: self.cu,
            av: self.av,
            bv: self.bv,
            cv: self.cv,
            au2: self.au2,
            bu2: self.bu2,
            cu2: self.cu2,
            av2: self.av2,
            bv2: self.bv2,
            cv2: self.cv2,
            ar: self.ar,
            br: self.br,
            cr: self.cr,
            ag: self.ag,
            bg: self.bg,
            cg: self.cg,
            ab: self.ab,
            bb: self.bb,
            cb: self.cb,
            aa: self.aa,
            ba: self.ba,
            ca: self.ca,
            edge_a_inclusive: self.edge_a_inclusive,
            edge_b_inclusive: self.edge_b_inclusive,
            edge_c_inclusive: self.edge_c_inclusive,
            white: self.white,
            depth_write: self.depth_write,
            stencil_enabled: self.stencil_enabled,
            color_write: self.color_write,
            texture_consumed: self.texture_consumed,
            primary_alpha: self.primary_alpha,
            secondary_alpha: self.secondary_alpha,
            constant_depth: self.constant_depth,
            width: self.width,
            height: self.height,
            blend_source: self.blend_source,
            blend_destination: self.blend_destination,
            alpha_bits: self.alpha_bits,
            blending: self.blending,
            depth_test: self.depth_test,
            alpha_test: self.alpha_test,
            secondary_environment: self.secondary_environment,
            texture: self.texture.clone(),
            secondary_texture: self.secondary_texture.clone(),
            derivative: self.derivative,
            secondary_derivative: self.secondary_derivative,
            stencil_function: self.stencil_function,
            stencil_compare_mask: self.stencil_compare_mask,
            stencil_write_mask: self.stencil_write_mask,
            stencil_maximum: self.stencil_maximum,
            stencil_depth_fail: self.stencil_depth_fail,
            stencil_depth_pass: self.stencil_depth_pass,
        }
    }
}

#[derive(Clone)]
struct RowJob {
    setups: Arc<[SendableSetup]>,
    band_rows: usize,
}

pub struct RowParallelPool {
    framebuffer: Arc<Mutex<Framebuffer>>,
    width: usize,
    height: usize,
    next_band: Arc<AtomicUsize>,
    done_count: Arc<AtomicUsize>,
    error: Arc<Mutex<Option<String>>>,
    closed: AtomicBool,
    senders: Vec<mpsc::SyncSender<RowJob>>,
    handles: Vec<std::thread::JoinHandle<()>>,
    jobs_run: usize,
}

impl RowParallelPool {
    pub fn try_create(
        framebuffer: Arc<Mutex<Framebuffer>>,
        failed: Option<&mut dyn FnMut(String)>,
    ) -> Option<Self> {
        let count = configured_worker_count();
        if count < 1 {
            if let Some(cb) = failed {
                cb("Row-parallel workers disabled (QTS_CPU_WORKERS=0 or single CPU)".to_string());
            }
            return None;
        }
        Self::with_workers(framebuffer, count, failed)
    }

    pub fn with_workers(
        framebuffer: Arc<Mutex<Framebuffer>>,
        count: usize,
        mut failed: Option<&mut dyn FnMut(String)>,
    ) -> Option<Self> {
        if count < 1 {
            if let Some(cb) = failed {
                cb("Row-parallel workers disabled".to_string());
            }
            return None;
        }
        let (width, height) = {
            let guard = framebuffer.lock().ok()?;
            (guard.width, guard.height)
        };
        let next_band = Arc::new(AtomicUsize::new(0));
        let done_count = Arc::new(AtomicUsize::new(0));
        let error: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));
        let ready = Arc::new(AtomicUsize::new(0));
        let mut senders: Vec<mpsc::SyncSender<RowJob>> = Vec::with_capacity(count);
        let mut handles: Vec<std::thread::JoinHandle<()>> = Vec::with_capacity(count);
        for _ in 0..count {
            let (tx, rx) = mpsc::sync_channel::<RowJob>(1);
            senders.push(tx);
            let fb = Arc::clone(&framebuffer);
            let next = Arc::clone(&next_band);
            let done = Arc::clone(&done_count);
            let err = Arc::clone(&error);
            let ready_c = Arc::clone(&ready);
            let height_c = height;
            let handle = std::thread::Builder::new()
                .name("row-parallel-worker".to_string())
                .spawn(move || {
                    worker_loop(rx, fb, next, done, err, ready_c, height_c);
                });
            match handle {
                Ok(handle) => handles.push(handle),
                Err(e) => {
                    drop(senders);
                    for handle in handles {
                        let _ = handle.join();
                    }
                    if let Some(cb) = &mut failed {
                        cb(format!("Row-parallel worker spawn failed: {e}"));
                    }
                    return None;
                }
            }
        }
        // Wait for the workers' ready signal (control slot READY in TS).
        let deadline = std::time::Instant::now() + ROW_READY_DEADLINE;
        while ready.load(Ordering::SeqCst) < count {
            if std::time::Instant::now() > deadline {
                drop(senders);
                for handle in handles {
                    let _ = handle.join();
                }
                if let Some(cb) = &mut failed {
                    cb("Row-parallel workers did not become ready".to_string());
                }
                return None;
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        Some(Self {
            framebuffer,
            width,
            height,
            next_band,
            done_count,
            error,
            closed: AtomicBool::new(false),
            senders,
            handles,
            jobs_run: 0,
        })
    }

    pub fn worker_count(&self) -> usize {
        self.senders.len()
    }
    pub fn jobs_run(&self) -> usize {
        self.jobs_run
    }
    pub fn framebuffer(&self) -> &Arc<Mutex<Framebuffer>> {
        &self.framebuffer
    }
    pub fn width(&self) -> usize {
        self.width
    }
    pub fn height(&self) -> usize {
        self.height
    }

    pub fn run(&mut self, setups: &[TriangleSetup]) -> Result<(), String> {
        if self.closed.load(Ordering::SeqCst) {
            return Err("Row-parallel pool is closed".to_string());
        }
        let sendable: Arc<[SendableSetup]> = setups
            .iter()
            .map(SendableSetup::from_setup)
            .collect::<Vec<_>>()
            .into();
        let band_rows = default_band_rows(self.height, self.senders.len());
        let job = RowJob {
            setups: Arc::clone(&sendable),
            band_rows,
        };
        let band_rows_c = band_rows;
        let band_count = row_band_count(self.height, band_rows_c);
        self.next_band.store(0, Ordering::SeqCst);
        self.done_count.store(0, Ordering::SeqCst);
        if let Ok(mut slot) = self.error.lock() {
            *slot = None;
        }
        for sender in &self.senders {
            if sender.send(job.clone()).is_err() {
                return Err("Row-parallel job dispatch failed".to_string());
            }
        }
        let mut coordinator_failure: Option<String> = None;
        let fb = Arc::clone(&self.framebuffer);
        let next = Arc::clone(&self.next_band);
        let height = self.height;
        loop {
            let band = next.fetch_add(1, Ordering::SeqCst);
            if band >= band_count {
                break;
            }
            let first_y = band * band_rows_c;
            let last_y = (first_y + band_rows_c - 1).min(height.saturating_sub(1));
            for setup in setups {
                if setup.max_y < first_y as i64 || setup.min_y > last_y as i64 {
                    continue;
                }
                let mut setup_clone = setup.clone();
                let mut sampled = Sample {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: 1.0,
                };
                let result = {
                    let mut guard = fb
                        .lock()
                        .map_err(|_| "Row-parallel framebuffer lock poisoned".to_string())?;
                    run_triangle_rows(
                        &mut setup_clone,
                        &mut guard,
                        &mut sampled,
                        Some(first_y as i64),
                        Some(last_y as i64),
                    )
                };
                if let Err(e) = result {
                    coordinator_failure = Some(e);
                    break;
                }
            }
            if coordinator_failure.is_some() {
                break;
            }
        }
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(120);
        loop {
            let done = self.done_count.load(Ordering::SeqCst);
            if done >= self.senders.len() {
                break;
            }
            if std::time::Instant::now() > deadline {
                return Err("Row-parallel rasterization timed out".to_string());
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        self.jobs_run += 1;
        if let Ok(slot) = self.error.lock() {
            if let Some(text) = slot.as_ref() {
                return Err(format!("Row-parallel worker failed: {text}"));
            }
        }
        if let Some(failure) = coordinator_failure {
            return Err(failure);
        }
        Ok(())
    }

    pub fn close(&mut self) {
        if self.closed.swap(true, Ordering::SeqCst) {
            return;
        }
        self.senders.clear();
        for handle in std::mem::take(&mut self.handles) {
            let _ = handle.join();
        }
    }
}

impl Drop for RowParallelPool {
    fn drop(&mut self) {
        if !self.closed.load(Ordering::SeqCst) {
            self.close();
        }
    }
}

fn worker_loop(
    rx: mpsc::Receiver<RowJob>,
    framebuffer: Arc<Mutex<Framebuffer>>,
    next_band: Arc<AtomicUsize>,
    done_count: Arc<AtomicUsize>,
    error: Arc<Mutex<Option<String>>>,
    ready: Arc<AtomicUsize>,
    height: usize,
) {
    // Ready signal (control slot READY in TS).
    ready.fetch_add(1, Ordering::SeqCst);
    while let Ok(job) = rx.recv() {
        // `fail` in TS catches everything and the done increment runs
        // unconditionally after it; a panic must not skip the done signal.
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            process_job(&job, &framebuffer, &next_band, &error, height);
        }));
        if let Err(payload) = outcome {
            store_worker_error(&error, panic_message(payload));
        }
        done_count.fetch_add(1, Ordering::SeqCst);
    }
}

fn process_job(
    job: &RowJob,
    framebuffer: &Arc<Mutex<Framebuffer>>,
    next_band: &Arc<AtomicUsize>,
    error: &Arc<Mutex<Option<String>>>,
    height: usize,
) {
    let band_count = row_band_count(height, job.band_rows);
    let band_rows = job.band_rows.max(1);
    loop {
        let band = next_band.fetch_add(1, Ordering::SeqCst);
        if band >= band_count {
            break;
        }
        let first_y = band * band_rows;
        let last_y = (first_y + band_rows - 1).min(height.saturating_sub(1));
        for sendable in job.setups.iter() {
            if sendable.max_y < first_y as i64 || sendable.min_y > last_y as i64 {
                continue;
            }
            let mut setup = sendable.to_setup();
            let mut sampled = Sample {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: 1.0,
            };
            let result = {
                match framebuffer.lock() {
                    Ok(mut guard) => run_triangle_rows(
                        &mut setup,
                        &mut guard,
                        &mut sampled,
                        Some(first_y as i64),
                        Some(last_y as i64),
                    ),
                    Err(_) => Err("Row-parallel framebuffer lock poisoned".to_string()),
                }
            };
            if let Err(e) = result {
                store_worker_error(error, e);
                break;
            }
        }
        if error.lock().map(|g| g.is_some()).unwrap_or(false) {
            break;
        }
    }
}

pub fn run_threaded_pump(
    setups: &[TriangleSetup],
    framebuffer: Arc<Mutex<Framebuffer>>,
    worker_count: usize,
    band_rows: usize,
) -> Result<(), String> {
    let worker_count = if worker_count == 0 {
        configured_worker_count().max(1)
    } else {
        worker_count
    };
    let height = framebuffer
        .lock()
        .map_err(|_| "framebuffer lock poisoned".to_string())?
        .height;
    let band_rows = band_rows.max(1);
    let band_count = row_band_count(height, band_rows);
    let sendable: Arc<[SendableSetup]> = setups
        .iter()
        .map(SendableSetup::from_setup)
        .collect::<Vec<_>>()
        .into();
    let next_band = Arc::new(AtomicUsize::new(0));
    let error: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));
    let mut handles = Vec::with_capacity(worker_count);
    for _ in 0..worker_count {
        let fb = Arc::clone(&framebuffer);
        let next = Arc::clone(&next_band);
        let err = Arc::clone(&error);
        let setups_shared = Arc::clone(&sendable);
        let handle = std::thread::Builder::new()
            .name("row-parallel-pump-worker".to_string())
            .spawn(move || loop {
                let band = next.fetch_add(1, Ordering::SeqCst);
                if band >= band_count {
                    break;
                }
                let first_y = band * band_rows;
                let last_y = (first_y + band_rows - 1).min(height.saturating_sub(1));
                for sendable in setups_shared.iter() {
                    if sendable.max_y < first_y as i64 || sendable.min_y > last_y as i64 {
                        continue;
                    }
                    let mut setup = sendable.to_setup();
                    let mut sampled = Sample {
                        r: 1.0,
                        g: 1.0,
                        b: 1.0,
                        a: 1.0,
                    };
                    let result = {
                        match fb.lock() {
                            Ok(mut guard) => run_triangle_rows(
                                &mut setup,
                                &mut guard,
                                &mut sampled,
                                Some(first_y as i64),
                                Some(last_y as i64),
                            ),
                            Err(_) => Err("Row-parallel framebuffer lock poisoned".to_string()),
                        }
                    };
                    if let Err(e) = result {
                        store_worker_error(&err, e);
                        break;
                    }
                }
                if err.lock().map(|g| g.is_some()).unwrap_or(false) {
                    break;
                }
            })
            .map_err(|e| format!("Row-parallel worker spawn failed: {e}"))?;
        handles.push(handle);
    }
    for handle in handles {
        if handle.join().is_err() {
            return Err("Row-parallel worker panicked".to_string());
        }
    }
    if let Ok(slot) = error.lock() {
        if let Some(text) = slot.as_ref() {
            return Err(text.clone());
        }
    }
    Ok(())
}

pub fn run_serial_bands(
    setups: &mut [TriangleSetup],
    framebuffer: &mut Framebuffer,
    sampled: &mut Sample,
    height: usize,
    band_rows: usize,
) -> Result<(), String> {
    crate::cpu_rasterizer::SoftwareRenderer::run_row_bands(
        setups,
        framebuffer,
        sampled,
        height,
        band_rows,
    )
}
