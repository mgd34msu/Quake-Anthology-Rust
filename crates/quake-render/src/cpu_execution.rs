// NEEDS-LIB-REGISTRATION
// SPDX-License-Identifier: GPL-2.0-or-later
//! CPU execution backend: the executor face of `SoftwareRenderer`.
//! Port of the `SoftwareRenderer` `RendererBackend` surface in
//! `src/render/cpu/rasterizer.ts` (it `implements RendererBackend`).
//!
//! Drives the live triangle path end to end:
//! `RenderExecutor` → [`CpuExecutionBackend`] →
//! `prepare_geometry` → `drawBatch` → `drawTriangle` → `triangle` →
//! `runTriangleRows`. Failures surface as panics like the GL
//! backend (`unwrap_or_else`); the in-crate `CpuBackend` surface
//! (`cpu_commands.rs`) keeps its `Result` form for the command
//! target.
//!
//! The opacity composite mirrors `withObjectOpacity` in the TS
//! rasterizer (backdrop snapshot, viewport blend, no nesting) but
//! blends over the shared framebuffer instead of swapping in a
//! scratch framebuffer, so nested prepared draws stay `'static`.
//!
//! Host-only survivors (documented, no FFI added):
//!
//! * `prepare_geometry` snapshots and validates at draw time
//!   (`SoftwareRenderer::draw`); the TS early-validation inside
//!   `prepareBatch` (fragment-attribute cache warming, texture
//!   resolve timing) has no executor-visible effect after the
//!   executor resolves textures before `prepare_geometry`.
//! * The row-parallel worker pool (`RowParallelPool`) stays
//!   serial: [`SoftwareRenderer::run_row_bands`] covers the same
//!   bands with identical per-pixel order.
//! * The GL device (FFI) from `TASKS.md` Task C stays out: the
//!   host trait [`crate::execution::RendererBackend`] is the
//!   complete GL face and no GL calls are added here.

use crate::cpu_rasterizer::SoftwareRenderer;
use crate::execution::{PreparedBackendDraw, RenderViewState, RendererBackend, RendererDrawBuffer};
use crate::resources::ImageResourceOperation;
use crate::submissions::{
    BatchLighting, BatchPrimitive, BatchSpace, BatchTexturing, DrawBatch, Rect, RenderOperation,
    RenderVertex, RendererImage, TextureBinding,
};
use quake_contracts::math::{Vec2, Vec4};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

fn expected_units(batch: &DrawBatch) -> u32 {
    match &batch.texturing {
        BatchTexturing::Pair { .. } => 2,
        BatchTexturing::Single { .. } => 1,
    }
}

/// Prepared phase (`phase` in the TS `prepareBatch` closure).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PreparedPhase {
    Prepared,
    Begun,
    Drawn,
    Cleaned,
}

/// Shared prepared draw for the owned backend: the batch is
/// snapshotted and validated by `SoftwareRenderer::draw`; the
/// texture-unit order the TS closure enforces is checked here.
pub struct CpuPreparedDraw {
    inner: Rc<RefCell<SoftwareRenderer>>,
    batch: DrawBatch,
    phase: PreparedPhase,
    next_unit: u32,
}

impl CpuPreparedDraw {
    fn begin_inner(&mut self) {
        if self.phase != PreparedPhase::Prepared {
            panic!("CPU prepared draw has already begun");
        }
        self.phase = PreparedPhase::Begun;
    }

    fn apply_inner(&mut self, unit: u32, _binding: &TextureBinding) {
        if self.phase != PreparedPhase::Begun
            || unit != self.next_unit
            || unit > 1
            || (unit == 1 && expected_units(&self.batch) != 2)
        {
            panic!("CPU texture slots must execute in order");
        }
        self.next_unit += 1;
    }

    fn draw_inner(&mut self) {
        if self.phase != PreparedPhase::Begun || self.next_unit != expected_units(&self.batch) {
            panic!("CPU prepared draw has unapplied texture slots");
        }
        self.inner
            .borrow_mut()
            .draw(&self.batch)
            .unwrap_or_else(|error| panic!("{error}"));
        self.phase = PreparedPhase::Drawn;
    }

    fn cleanup_inner(&mut self) {
        if self.phase != PreparedPhase::Drawn {
            panic!("CPU prepared draw has not completed");
        }
        self.phase = PreparedPhase::Cleaned;
    }
}

impl PreparedBackendDraw for CpuPreparedDraw {
    fn begin(&mut self) {
        self.begin_inner();
    }

    fn apply_texture(&mut self, unit: u32, binding: &TextureBinding) {
        self.apply_inner(unit, binding);
    }

    fn draw(&mut self) {
        self.draw_inner();
    }

    fn cleanup(&mut self) {
        self.cleanup_inner();
    }
}

fn read_stencil_overdraw(renderer: &SoftwareRenderer, destination: &mut [u8]) {
    let width = renderer.width;
    let height = renderer.height;
    let Some(stencil) = renderer.framebuffer().stencil.clone() else {
        panic!("CPU stencil readback requires stencil storage");
    };
    if destination.len() < width * height {
        panic!("CPU stencil destination is too small");
    }
    for row in 0..height {
        for x in 0..width {
            destination[row * width + x] = (stencil[(height - 1 - row) * width + x] & 255) as u8;
        }
    }
}

fn read_depth_pixel(renderer: &SoftwareRenderer, window_x: f64, window_y: f64) -> f64 {
    if !window_x.is_finite()
        || !window_y.is_finite()
        || window_x.fract() != 0.0
        || window_y.fract() != 0.0
    {
        panic!("CPU depth readback coordinates must be inside the framebuffer");
    }
    renderer
        .read_depth_pixel(window_x as usize, window_y as usize)
        .unwrap_or_else(|error| panic!("{error}"))
}

fn draw_show_image(
    renderer: &mut SoftwareRenderer,
    image: &RendererImage,
    rect: &Rect,
    proportional: bool,
) {
    let (width, height) = if proportional {
        let (image_width, image_height) = renderer
            .image_dimensions(image.ordinal)
            .unwrap_or_else(|| panic!("CPU image has not been uploaded"));
        (
            rect.width * (image_width as f64 / 512.0),
            rect.height * (image_height as f64 / 512.0),
        )
    } else {
        (rect.width, rect.height)
    };
    let viewport_width = renderer.width as f64;
    let viewport_height = renderer.height as f64;
    let point = |x: f64, y: f64, s: f64, t: f64| RenderVertex {
        position: Vec4 {
            x: (((x * 2.0) / viewport_width) - 1.0) as f32,
            y: (1.0 - ((y * 2.0) / viewport_height)) as f32,
            z: -1.0,
            w: 1.0,
        },
        tex_coord: Vec2 {
            x: s as f32,
            y: t as f32,
        },
        color: Vec4 {
            x: 1.0,
            y: 1.0,
            z: 1.0,
            w: 1.0,
        },
    };
    renderer
        .draw(&DrawBatch {
            fog: None,
            texture_effect: None,
            space: BatchSpace::Clip,
            primitive: Rc::new(BatchPrimitive::Triangles),
            indices: vec![0, 1, 2, 0, 2, 3],
            texture: Rc::new(TextureBinding::BindImage {
                image: Rc::new(*image),
            }),
            state: renderer.retained_state(),
            lighting: BatchLighting::Vertex,
            texturing: BatchTexturing::Single {
                vertices: vec![
                    point(rect.x, rect.y, 0.0, 0.0),
                    point(rect.x + width, rect.y, 1.0, 0.0),
                    point(rect.x + width, rect.y + height, 1.0, 1.0),
                    point(rect.x, rect.y + height, 0.0, 1.0),
                ],
            },
        })
        .unwrap_or_else(|error| panic!("{error}"));
}

/// CPU execution backend (`SoftwareRenderer` + `RendererBackend` in
/// `src/render/cpu/rasterizer.ts`): owns the software renderer and
/// serves it as the executor's backend.
pub struct CpuExecutionBackend {
    inner: Rc<RefCell<SoftwareRenderer>>,
    opacity_active: Cell<bool>,
}

impl CpuExecutionBackend {
    /// `new CpuExecutionBackend(renderer)`.
    pub fn new(renderer: SoftwareRenderer) -> Self {
        CpuExecutionBackend {
            inner: Rc::new(RefCell::new(renderer)),
            opacity_active: Cell::new(false),
        }
    }

    /// Shared handle to the owned software renderer (the host reads
    /// presented pixels through it).
    pub fn inner(&self) -> Rc<RefCell<SoftwareRenderer>> {
        self.inner.clone()
    }
}

impl RendererBackend for CpuExecutionBackend {
    fn width(&self) -> u32 {
        self.inner.borrow().width as u32
    }

    fn height(&self) -> u32 {
        self.inner.borrow().height as u32
    }

    fn stencil_bits(&self) -> u32 {
        self.inner.borrow().stencil_bits
    }

    fn apply_image_resource(&mut self, operation: &ImageResourceOperation) {
        self.inner
            .borrow_mut()
            .apply_image_resource(operation)
            .unwrap_or_else(|error| panic!("{error}"));
    }

    fn prepare_geometry(&mut self, batch: &DrawBatch) -> Box<dyn PreparedBackendDraw> {
        Box::new(CpuPreparedDraw {
            inner: self.inner.clone(),
            batch: batch.clone(),
            phase: PreparedPhase::Prepared,
            next_unit: 0,
        })
    }

    fn with_object_opacity(
        &mut self,
        opacity: f64,
        draw: &mut dyn FnMut(&mut dyn RendererBackend),
    ) {
        if !opacity.is_finite() || opacity < 0.0 || opacity > 1.0 {
            panic!("Object opacity must be in 0..1");
        }
        if self.opacity_active.get() {
            panic!("Object opacity scopes cannot nest");
        }
        if opacity == 0.0 {
            return;
        }
        struct OpacityFlagGuard(*const std::cell::Cell<bool>);
        impl Drop for OpacityFlagGuard {
            fn drop(&mut self) {
                // SAFETY: `self.opacity_active` outlives `_guard` within `with_object_opacity`.
                unsafe {
                    (*self.0).set(false);
                }
            }
        }
        if opacity == 1.0 {
            self.opacity_active.set(true);
            let _guard = OpacityFlagGuard(&self.opacity_active as *const _);
            draw(self);
            return;
        }
        let (backdrop, viewport, width, height, alpha_zero) = {
            let renderer = self.inner.borrow();
            (
                renderer.pixels().to_vec(),
                renderer.viewport(),
                renderer.width,
                renderer.height,
                renderer.alpha_bits == 0,
            )
        };
        {
            self.opacity_active.set(true);
            let _guard = OpacityFlagGuard(&self.opacity_active as *const _);
            draw(self);
        }
        let mut renderer = self.inner.borrow_mut();
        let framebuffer = renderer.framebuffer_mut();
        let left = viewport.x.max(0.0) as usize;
        let right = (viewport.x + viewport.width).min(width as f64) as usize;
        let top = viewport.y.max(0.0) as usize;
        let bottom = (viewport.y + viewport.height).min(height as f64) as usize;
        for y in top..bottom {
            let start = (y * width + left) * 4;
            let end = (y * width + right) * 4;
            for (rel, (&backdrop_byte, pixel_slot)) in backdrop[start..end]
                .iter()
                .zip(framebuffer.pixels[start..end].iter_mut())
                .enumerate()
            {
                let offset = start + rel;
                let backdrop_f = backdrop_byte as f64;
                let result_f = *pixel_slot as f64;
                *pixel_slot = if alpha_zero && offset % 4 == 3 {
                    255
                } else {
                    (backdrop_f * (1.0 - opacity) + result_f * opacity).round() as u8
                };
            }
        }
        framebuffer.sync_words_to_pixels();
    }

    fn begin_view(&mut self, view: &RenderViewState) {
        self.inner
            .borrow_mut()
            .begin_view(view)
            .unwrap_or_else(|error| panic!("{error}"));
    }

    fn draw_immediate(&mut self, operation: &RenderOperation) {
        self.inner
            .borrow_mut()
            .draw_immediate(operation)
            .unwrap_or_else(|error| panic!("{error}"));
    }

    fn select_draw_buffer(&mut self, buffer: RendererDrawBuffer, clear: bool) {
        self.inner
            .borrow_mut()
            .select_draw_buffer(buffer, clear)
            .unwrap_or_else(|error| panic!("{error}"));
    }

    fn read_stencil_overdraw(&mut self, destination: &mut [u8]) {
        read_stencil_overdraw(&self.inner.borrow(), destination);
    }

    fn read_depth_pixel(&mut self, window_x: f64, window_y: f64) -> f64 {
        read_depth_pixel(&self.inner.borrow(), window_x, window_y)
    }

    fn draw_show_image(&mut self, image: &RendererImage, rect: &Rect, proportional: bool) {
        let mut renderer = self.inner.borrow_mut();
        draw_show_image(&mut renderer, image, rect, proportional);
    }

    fn clear_color_buffer(&mut self) {
        self.inner
            .borrow_mut()
            .clear_color_buffer()
            .unwrap_or_else(|error| panic!("{error}"));
    }

    fn finish(&mut self) {
        self.inner
            .borrow_mut()
            .finish()
            .unwrap_or_else(|error| panic!("{error}"));
    }

    fn set_output_gamma(&mut self, gamma: f64) {
        self.inner
            .borrow_mut()
            .set_output_gamma(gamma)
            .unwrap_or_else(|error| panic!("{error}"));
    }

    fn set_overdraw_measurement(&mut self, enabled: bool) {
        self.inner
            .borrow_mut()
            .set_overdraw_measurement(enabled)
            .unwrap_or_else(|error| panic!("{error}"));
    }

    fn read_rgba_pixels(&mut self) -> Vec<u8> {
        let mut renderer = self.inner.borrow_mut();
        renderer.finish().unwrap_or_else(|error| panic!("{error}"));
        renderer.pixels().to_vec()
    }
}
