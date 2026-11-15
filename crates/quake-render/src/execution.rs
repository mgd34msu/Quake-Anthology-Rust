// SPDX-License-Identifier: GPL-2.0-or-later
//! Command interpreter: `RenderExecutor` + dynamic-texture resolution.
//! Port of `src/render/execution.ts` + `src/render/commands/dynamic-texture.ts`.
//!
//! The interpreter is identical on the frontend and render worker. Backend
//! and services are staged as trait objects: the full `RendererBackend`
//! contract (owner, stencilBits, overdraw, depth pixel, drawShowImage,
//! finish/close) lands with the GL/worker layers; the executor only reads
//! `width`/`height` plus the calls below. `RendererImage` in texture
//! bindings is the staged `submissions::RendererImage { ordinal }` identity
//! (see `submissions.rs`); `ImageResourceOperation` is the full
//! `resources.rs` contract type.
//!
//! `DynamicImageSource.resolve` in TS is a method on the source object. The
//! staged `submissions::DynamicImageSource` carries only an identity id, so
//! resolution is supplied by a caller-provided resolve closure keyed on
//! that id; observable behavior (resolve-once-per-draw caching, apply
//! plumbing, batch identity for unchanged resolutions) is preserved.
//!
//! `resolve_draw_textures` returns `Cow<DrawBatch>`: `Borrowed` is the TS
//! identity fast path ("backends can retain packed geometry for the static
//! surfaces that reuse the same batch object"), `Owned` the resolved copy.

use crate::resources::ImageResourceOperation;
use crate::submissions::{
    BatchLighting, BlendFactor, DrawBatch, DynamicImageSource, Rect, RenderOperation, RenderState,
    RenderVertex, TextureBinding,
};
use quake_contracts::math::{Mat4, Vec2, Vec4};
use std::borrow::Cow;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

/// `RendererDrawBuffer` in `contracts/render.ts`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RendererDrawBuffer {
    Front,
    Back,
    BackLeft,
    BackRight,
}

/// `RenderViewState` in `contracts/render.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct RenderViewState {
    pub viewport: Rect,
    pub clear_depth: Option<f64>,
    pub clear_color: Option<Vec4>,
    pub clear_stencil: bool,
    pub clip_plane: Option<Vec4>,
    pub view_projection: Option<Mat4>,
}

/// `ExecutionView` in `render/execution.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct ExecutionView {
    pub state: RenderViewState,
    pub before_view: Vec<ExecutionOperation>,
    pub operations: Vec<ExecutionOperation>,
}

/// `ExecutionCommand` in `render/execution.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum ExecutionCommand {
    DrawBuffer {
        buffer: RendererDrawBuffer,
        clear: bool,
    },
    ImageResource {
        /// `Rc` identity: the worker decoder's acknowledgment map keys
        /// on the same object (`WireDecoder.acknowledgment`).
        operation: Rc<ImageResourceOperation>,
    },
    SetColor {
        color: Vec4,
    },
    StretchPic {
        rect: Rect,
        uv: (f64, f64, f64, f64),
        image: crate::submissions::RendererImage,
    },
    View {
        view: ExecutionView,
    },
    SwapBuffers {
        captures: Vec<u64>,
    },
}

/// An operation as the executor dispatches it (the full `RenderOperation`;
/// `draw`/`object-opacity` wrappers in TS are the same variants).
pub type ExecutionOperation = RenderOperation;

/// `ExecutionServices` in `render/execution.ts`. `swap` receives the
/// backend explicitly: TS service closures capture the current backend
/// object; Rust staging passes the executor's backend as a disjoint
/// borrow instead. `image_applied` ops arrive by value reference; the
/// worker services key acknowledgments on the reference pointer (heap
///-stable for decoder-issued ops, the only ones that acknowledge).
pub trait ExecutionServices {
    fn image_applied(&mut self, operation: &ImageResourceOperation);
    fn swap(&mut self, backend: &mut dyn RendererBackend, captures: &[u64]);
}

/// `PreparedBackendDraw` in `contracts/render.ts`.
pub trait PreparedBackendDraw {
    fn begin(&mut self);
    fn apply_texture(&mut self, unit: u32, binding: &TextureBinding);
    fn draw(&mut self);
    fn cleanup(&mut self);
}

/// Executor/worker-relevant facet of `RendererBackend` in
/// `contracts/render.ts`. The executor reads only `width`/`height` plus
/// the dispatch calls; the worker runtime additionally uses the
/// readback/finish facet. `with_object_opacity` differs from TS
/// (`draw: () => undefined`): Rust hands the closure the backend
/// reborrowed, which is the same object `draw()` resolves through in
/// TS — the draw is invoked by the backend at the same points.
pub trait RendererBackend {
    fn width(&self) -> u32;
    fn height(&self) -> u32;
    fn stencil_bits(&self) -> u32;
    fn apply_image_resource(&mut self, operation: &ImageResourceOperation);
    fn prepare_geometry(&mut self, batch: &DrawBatch) -> Box<dyn PreparedBackendDraw>;
    fn with_object_opacity(&mut self, opacity: f64, draw: &mut dyn FnMut(&mut dyn RendererBackend));
    fn begin_view(&mut self, view: &RenderViewState);
    fn draw_immediate(&mut self, operation: &RenderOperation);
    fn select_draw_buffer(&mut self, buffer: RendererDrawBuffer, clear: bool);
    fn read_stencil_overdraw(&mut self, destination: &mut [u8]);
    fn read_depth_pixel(&mut self, window_x: f64, window_y: f64) -> f64;
    fn draw_show_image(
        &mut self,
        image: &crate::submissions::RendererImage,
        rect: &Rect,
        proportional: bool,
    );
    fn clear_color_buffer(&mut self);
    fn finish(&mut self);
    /// `setOutputGamma` on the software/GL backends.
    fn set_output_gamma(&mut self, gamma: f64);
    /// `setOverdrawMeasurement` in `contracts/render.ts`.
    fn set_overdraw_measurement(&mut self, enabled: bool);
    /// `readRgba` (software) / `readPixels` (GL): row-major RGBA bytes.
    fn read_rgba_pixels(&mut self) -> Vec<u8>;
}

/// The resolve step: `source.resolve(apply)` in TS, supplied by the caller
/// because the staged source is identity-only. Returns the resolved image.
pub type ImageResolverFn = dyn Fn(
    &DynamicImageSource,
    &mut dyn FnMut(&ImageResourceOperation),
) -> Rc<crate::submissions::RendererImage>;

/// `createTextureResolver` in `render/commands/dynamic-texture.ts`:
/// resolve each source once per draw. Returns the resolved binding, or
/// `None` when the binding needs no resolution (identity fast path).
pub fn create_texture_resolver<'a>(
    apply: &'a mut dyn FnMut(&ImageResourceOperation),
    resolve: &'a ImageResolverFn,
) -> impl FnMut(&TextureBinding) -> Option<TextureBinding> + 'a {
    let mut resolved: HashMap<u32, Rc<crate::submissions::RendererImage>> = HashMap::new();
    move |binding: &TextureBinding| -> Option<TextureBinding> {
        match binding {
            TextureBinding::DynamicImage { source } => {
                let image = resolved
                    .entry(source.id)
                    .or_insert_with(|| resolve(source, apply));
                Some(TextureBinding::BindImage {
                    image: image.clone(),
                })
            }
            TextureBinding::BindImage { .. } | TextureBinding::RetainCurrentTexture => None,
        }
    }
}

/// `resolveDrawTextures` in `render/commands/dynamic-texture.ts`.
pub fn resolve_draw_textures<'a>(
    batch: &'a DrawBatch,
    apply: &mut dyn FnMut(&ImageResourceOperation),
    resolve: &ImageResolverFn,
) -> Cow<'a, DrawBatch> {
    let mut resolver = create_texture_resolver(apply, resolve);
    match &batch.texturing {
        crate::submissions::BatchTexturing::Single { .. } => match resolver(&batch.texture) {
            Some(texture) => {
                let mut next = batch.clone();
                next.texture = Rc::new(texture);
                Cow::Owned(next)
            }
            None => Cow::Borrowed(batch),
        },
        crate::submissions::BatchTexturing::Pair { second, .. } => {
            let texture = resolver(&batch.texture);
            let binding = resolver(&second.binding);
            match (texture, binding) {
                (None, None) => Cow::Borrowed(batch),
                (texture, binding) => {
                    let mut next = batch.clone();
                    if let Some(texture) = texture {
                        next.texture = Rc::new(texture);
                    }
                    if let Some(binding) = binding {
                        if let crate::submissions::BatchTexturing::Pair { second, .. } =
                            &mut next.texturing
                        {
                            second.binding = Rc::new(binding);
                        }
                    }
                    Cow::Owned(next)
                }
            }
        }
    }
}

fn draw_batch(
    backend: &mut dyn RendererBackend,
    services: &mut dyn ExecutionServices,
    resolve: &ImageResolverFn,
    input: &DrawBatch,
) {
    let batch = resolve_draw_textures(
        input,
        &mut |operation: &ImageResourceOperation| {
            backend.apply_image_resource(operation);
            services.image_applied(operation);
        },
        resolve,
    );
    let mut prepared = backend.prepare_geometry(&batch);
    prepared.begin();
    prepared.apply_texture(0, &batch.texture);
    if let crate::submissions::BatchTexturing::Pair { second, .. } = &batch.texturing {
        prepared.apply_texture(1, &second.binding);
    }
    prepared.draw();
    prepared.cleanup();
}

/// `RenderExecutor` in `render/execution.ts`.
///
/// Holds the backend and services as trait objects (the TS constructor
/// dependencies), swappable via `replace_backend`; `color` is the only
/// interpreter state.
pub struct RenderExecutor {
    backend: Box<dyn RendererBackend>,
    services: Box<dyn ExecutionServices>,
    resolve: Rc<ImageResolverFn>,
    color: Vec4,
}

impl RenderExecutor {
    /// `new RenderExecutor(backend, services)` in `render/execution.ts`.
    /// The resolver is staged as a parameter (TS: `source.resolve`).
    pub fn new(
        backend: Box<dyn RendererBackend>,
        services: Box<dyn ExecutionServices>,
        resolve: Rc<ImageResolverFn>,
    ) -> Self {
        Self {
            backend,
            services,
            resolve,
            color: Vec4 {
                x: 1.0,
                y: 1.0,
                z: 1.0,
                w: 1.0,
            },
        }
    }

    /// `replaceBackend` in `render/execution.ts`.
    pub fn replace_backend(&mut self, backend: Box<dyn RendererBackend>) {
        self.backend = backend;
    }

    /// Direct backend access for the worker runtime dispatch (the
    /// runtime drives the same object the executor dispatches through).
    pub fn backend_mut(&mut self) -> &mut dyn RendererBackend {
        &mut *self.backend
    }

    /// Current `color` (set-color writes; the tests read).
    pub fn color(&self) -> Vec4 {
        self.color
    }

    /// `image` in `render/execution.ts`.
    pub fn image(&mut self, operation: &ImageResourceOperation) {
        self.backend.apply_image_resource(operation);
        self.services.image_applied(operation);
    }

    fn draw(&mut self, input: &DrawBatch) {
        draw_batch(
            &mut *self.backend,
            &mut *self.services,
            self.resolve.as_ref(),
            input,
        );
    }

    fn operations(&mut self, operations: &[ExecutionOperation]) {
        let RenderExecutor {
            backend,
            services,
            resolve,
            color: _,
        } = self;
        let resolve = resolve.as_ref();
        for operation in operations {
            match operation {
                RenderOperation::Draw { batches } => {
                    for batch in batches {
                        draw_batch(&mut **backend, &mut **services, resolve, batch);
                    }
                }
                RenderOperation::ObjectOpacity { opacity, batches } => {
                    let opacity = *opacity;
                    let mut draw = |inner: &mut dyn RendererBackend| {
                        for batch in batches {
                            draw_batch(inner, &mut **services, resolve, batch);
                        }
                    };
                    backend.with_object_opacity(opacity, &mut draw);
                }
                other => backend.draw_immediate(other),
            }
        }
    }

    fn picture(
        &mut self,
        rect: &Rect,
        uv: (f64, f64, f64, f64),
        image: crate::submissions::RendererImage,
    ) {
        let (width, height) = (self.backend.width(), self.backend.height());
        self.backend.begin_view(&RenderViewState {
            viewport: Rect {
                x: 0.0,
                y: 0.0,
                width: width as f64,
                height: height as f64,
            },
            clear_depth: None,
            clear_color: None,
            clear_stencil: false,
            clip_plane: None,
            view_projection: None,
        });
        let (s1, t1, s2, t2) = uv;
        let left = (rect.x / width as f64) * 2.0 - 1.0;
        let right = ((rect.x + rect.width) / width as f64) * 2.0 - 1.0;
        let top = 1.0 - (rect.y / height as f64) * 2.0;
        let bottom = 1.0 - ((rect.y + rect.height) / height as f64) * 2.0;
        let color = self.color;
        let vertex = |x: f64, y: f64, s: f64, t: f64| RenderVertex {
            position: Vec4 {
                x: x as f32,
                y: y as f32,
                z: 0.0,
                w: 1.0,
            },
            tex_coord: Vec2 {
                x: s as f32,
                y: t as f32,
            },
            color,
        };
        let batch = DrawBatch {
            fog: None,
            texture_effect: None,
            space: crate::submissions::BatchSpace::Clip,
            primitive: Rc::new(crate::submissions::BatchPrimitive::Triangles),
            indices: vec![0, 1, 2, 0, 2, 3],
            texture: Rc::new(TextureBinding::BindImage {
                image: Rc::new(image),
            }),
            state: RenderState {
                blend_source: BlendFactor::SrcAlpha,
                blend_destination: BlendFactor::OneMinusSrcAlpha,
                depth_test: crate::submissions::DepthTest::Always,
                depth_write: false,
                alpha_test: crate::submissions::AlphaTest::None,
                cull: crate::submissions::CullMode::None,
                depth_range: [0.0, 1.0],
                polygon_offset: None,
            },
            lighting: BatchLighting::Vertex,
            texturing: crate::submissions::BatchTexturing::Single {
                vertices: vec![
                    vertex(left, top, s1, t1),
                    vertex(right, top, s2, t1),
                    vertex(right, bottom, s2, t2),
                    vertex(left, bottom, s1, t2),
                ],
            },
        };
        self.draw(&batch);
    }

    /// `execute` in `render/execution.ts`.
    pub fn execute(&mut self, command: &ExecutionCommand) {
        match command {
            ExecutionCommand::DrawBuffer { buffer, clear } => {
                self.backend.select_draw_buffer(*buffer, *clear);
            }
            ExecutionCommand::ImageResource { operation } => {
                self.image(operation);
            }
            ExecutionCommand::SetColor { color } => {
                self.color = *color;
            }
            ExecutionCommand::StretchPic { rect, uv, image } => {
                self.picture(rect, *uv, *image);
            }
            ExecutionCommand::View { view } => {
                self.operations(&view.before_view);
                self.backend.begin_view(&view.state);
                self.operations(&view.operations);
            }
            ExecutionCommand::SwapBuffers { captures } => {
                self.services.swap(&mut *self.backend, captures);
            }
        }
    }
}

#[cfg(test)]
mod tests;
