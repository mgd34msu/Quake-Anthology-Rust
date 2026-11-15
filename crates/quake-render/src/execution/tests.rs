// SPDX-License-Identifier: GPL-2.0-or-later
//! `RenderExecutor` oracle tests: call log + stretch-pic geometry match
//! `bun` output against the real `src/render/execution.ts` (see
//! `exec_oracle.ts` in the TS tree; the log sequence below is verbatim).

use crate::execution::{
    create_texture_resolver, resolve_draw_textures, ExecutionCommand, ExecutionServices,
    ExecutionView, PreparedBackendDraw, RenderExecutor, RenderViewState, RendererBackend,
    RendererDrawBuffer,
};
use crate::resources::{
    ImageLevel, ImageResourceOperation, RenderImage, RendererImage as ContractImage,
    RendererImageSource, RendererResourceOwner, TextureFilter, TextureSampling,
};
use crate::submissions::{
    BatchLighting, BatchTexturing, BlendEnvironment, BlendFactor, DrawBatch, DynamicImageSource,
    Rect, RenderOperation, RenderState, RenderVertex, RendererImage, TextureBinding, TextureBundle,
};
use quake_contracts::math::{Vec2, Vec4};
use std::borrow::Cow;
use std::cell::RefCell;
use std::rc::Rc;

type Log = Rc<RefCell<Vec<String>>>;

fn image_op(ordinal: u64) -> ImageResourceOperation {
    let session = quake_contracts::create_identity_owner("exec-test")
        .session()
        .clone();
    ImageResourceOperation::CreateImage {
        image: Rc::new(ContractImage {
            owner: Rc::new(RendererResourceOwner {
                session,
                generation: 1,
            }),
            ordinal,
            source: RendererImageSource::Generated {
                name: "x".to_string(),
            },
            width: 4,
            height: 4,
        }),
        content: RenderImage::Rgba8 {
            levels: vec![ImageLevel {
                width: 1,
                height: 1,
                pixels: vec![0, 0, 0, 0],
            }],
            border_color: Vec4 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
                w: 0.0,
            },
        },
        sampling: TextureSampling {
            wrap_repeat: false,
            filter: TextureFilter::Nearest,
        },
    }
}

fn ordinal_of(operation: &ImageResourceOperation) -> Option<u64> {
    match operation {
        ImageResourceOperation::CreateImage { image, .. }
        | ImageResourceOperation::UpdateImage { image, .. }
        | ImageResourceOperation::ReleaseImage { image } => Some(image.ordinal),
        ImageResourceOperation::TextureMode { .. } => None,
    }
}

fn kind_of(operation: &ImageResourceOperation) -> &'static str {
    match operation {
        ImageResourceOperation::CreateImage { .. } => "create-image",
        ImageResourceOperation::UpdateImage { .. } => "update-image",
        ImageResourceOperation::ReleaseImage { .. } => "release-image",
        ImageResourceOperation::TextureMode { .. } => "texture-mode",
    }
}

struct MockPrepared {
    log: Log,
    batch: RefCell<Option<DrawBatch>>,
}

impl PreparedBackendDraw for MockPrepared {
    fn begin(&mut self) {
        self.log.borrow_mut().push("begin".to_string());
    }

    fn apply_texture(&mut self, unit: u32, binding: &TextureBinding) {
        let desc = match binding {
            TextureBinding::BindImage { image } => format!("bind-image {}", image.ordinal),
            TextureBinding::DynamicImage { source } => format!("dynamic-image {}", source.id),
            TextureBinding::RetainCurrentTexture => "retain-current-texture".to_string(),
        };
        self.log
            .borrow_mut()
            .push(format!("applyTexture {unit} {desc}"));
    }

    fn draw(&mut self) {
        self.log.borrow_mut().push("draw".to_string());
    }

    fn cleanup(&mut self) {
        self.log.borrow_mut().push("cleanup".to_string());
    }
}

struct MockBackend {
    log: Log,
    last_batch: Rc<RefCell<Option<DrawBatch>>>,
}

impl RendererBackend for MockBackend {
    fn width(&self) -> u32 {
        800
    }

    fn height(&self) -> u32 {
        600
    }

    fn stencil_bits(&self) -> u32 {
        8
    }

    fn apply_image_resource(&mut self, operation: &ImageResourceOperation) {
        let ord = ordinal_of(operation)
            .map(|n| n.to_string())
            .unwrap_or_else(|| "-".to_string());
        self.log
            .borrow_mut()
            .push(format!("apply image {} ord={ord}", kind_of(operation)));
    }

    fn prepare_geometry(&mut self, batch: &DrawBatch) -> Box<dyn PreparedBackendDraw> {
        self.log.borrow_mut().push("prepareGeometry".to_string());
        *self.last_batch.borrow_mut() = Some(batch.clone());
        Box::new(MockPrepared {
            log: self.log.clone(),
            batch: RefCell::new(Some(batch.clone())),
        })
    }

    fn with_object_opacity(
        &mut self,
        opacity: f64,
        draw: &mut dyn FnMut(&mut dyn RendererBackend),
    ) {
        self.log
            .borrow_mut()
            .push(format!("withObjectOpacity {opacity}"));
        draw(self);
        self.log.borrow_mut().push(format!("opacityEnd {opacity}"));
    }

    fn begin_view(&mut self, view: &RenderViewState) {
        let v = &view.viewport;
        self.log.borrow_mut().push(format!(
            "beginView {},{},{},{}",
            v.x as i64, v.y as i64, v.width as i64, v.height as i64
        ));
    }

    fn draw_immediate(&mut self, operation: &RenderOperation) {
        let kind = match operation {
            RenderOperation::Cull { .. } => "cull",
            RenderOperation::Q2Fog { .. } => "q2-fog",
            RenderOperation::DepthAtlas { .. } => "depth-atlas",
            RenderOperation::DepthRange { .. } => "depth-range",
            RenderOperation::PolygonOffset { .. } => "polygon-offset",
            RenderOperation::DisablePortalClip => "disable-portal-clip",
            RenderOperation::SkySide { .. } => "sky-side",
            RenderOperation::ShadowVolume(_) => "shadow-volume",
            RenderOperation::ShadowFinish { .. } => "shadow-finish",
            RenderOperation::Draw { .. } => "draw",
            RenderOperation::ObjectOpacity { .. } => "object-opacity",
        };
        self.log.borrow_mut().push(format!("drawImmediate {kind}"));
    }

    fn read_stencil_overdraw(&mut self, _destination: &mut [u8]) {}

    fn read_depth_pixel(&mut self, _x: f64, _y: f64) -> f64 {
        0.0
    }

    fn draw_show_image(
        &mut self,
        _image: &crate::submissions::RendererImage,
        _rect: &Rect,
        _proportional: bool,
    ) {
    }

    fn clear_color_buffer(&mut self) {}

    fn finish(&mut self) {}

    fn set_output_gamma(&mut self, _gamma: f64) {}

    fn set_overdraw_measurement(&mut self, _enabled: bool) {}

    fn read_rgba_pixels(&mut self) -> Vec<u8> {
        Vec::new()
    }

    fn select_draw_buffer(&mut self, buffer: RendererDrawBuffer, clear: bool) {
        let name = match buffer {
            RendererDrawBuffer::Front => "front",
            RendererDrawBuffer::Back => "back",
            RendererDrawBuffer::BackLeft => "back-left",
            RendererDrawBuffer::BackRight => "back-right",
        };
        self.log
            .borrow_mut()
            .push(format!("selectDrawBuffer {name} {clear}"));
    }
}

struct MockServices {
    log: Log,
}

impl ExecutionServices for MockServices {
    fn image_applied(&mut self, operation: &ImageResourceOperation) {
        self.log
            .borrow_mut()
            .push(format!("imageApplied {}", kind_of(operation)));
    }

    fn swap(&mut self, _backend: &mut dyn crate::execution::RendererBackend, captures: &[u64]) {
        let joined = captures
            .iter()
            .map(|c| c.to_string())
            .collect::<Vec<_>>()
            .join(",");
        self.log.borrow_mut().push(format!("swap [{joined}]"));
    }
}

fn resolve_for(ordinal: u32) -> Rc<crate::execution::ImageResolverFn> {
    Rc::new(
        move |source: &DynamicImageSource, apply: &mut dyn FnMut(&ImageResourceOperation)| {
            debug_assert_eq!(source.id, ordinal);
            apply(&image_op(ordinal as u64));
            Rc::new(RendererImage { ordinal })
        },
    )
}

fn v4(x: f64, y: f64, z: f64, w: f64) -> Vec4 {
    Vec4 {
        x: x as f32,
        y: y as f32,
        z: z as f32,
        w: w as f32,
    }
}

fn vertex(x: f64, y: f64) -> RenderVertex {
    RenderVertex {
        position: v4(x, y, 0.0, 1.0),
        tex_coord: Vec2 { x: 0.0, y: 0.0 },
        color: v4(1.0, 1.0, 1.0, 1.0),
    }
}

fn state() -> RenderState {
    RenderState {
        blend_source: BlendFactor::SrcAlpha,
        blend_destination: BlendFactor::OneMinusSrcAlpha,
        depth_test: crate::submissions::DepthTest::Always,
        depth_write: false,
        alpha_test: crate::submissions::AlphaTest::None,
        cull: crate::submissions::CullMode::None,
        depth_range: [0.0, 1.0],
        polygon_offset: None,
    }
}

fn single_batch(texture: TextureBinding) -> DrawBatch {
    DrawBatch {
        fog: None,
        texture_effect: None,
        space: crate::submissions::BatchSpace::Clip,
        primitive: Rc::new(crate::submissions::BatchPrimitive::Triangles),
        indices: vec![0, 1, 2],
        texture: Rc::new(texture),
        state: state(),
        lighting: BatchLighting::Vertex,
        texturing: BatchTexturing::Single {
            vertices: vec![vertex(0.0, 0.0), vertex(1.0, 0.0), vertex(1.0, 1.0)],
        },
    }
}

fn pair_batch(texture: TextureBinding, binding: TextureBinding) -> DrawBatch {
    DrawBatch {
        fog: None,
        texture_effect: None,
        space: crate::submissions::BatchSpace::Clip,
        primitive: Rc::new(crate::submissions::BatchPrimitive::Triangles),
        indices: vec![0, 1, 2],
        texture: Rc::new(texture),
        state: state(),
        lighting: BatchLighting::Vertex,
        texturing: BatchTexturing::Pair {
            vertices: vec![],
            second: TextureBundle {
                binding: Rc::new(binding),
                environment: BlendEnvironment::Modulate,
            },
        },
    }
}

fn dynamic(id: u32) -> TextureBinding {
    TextureBinding::DynamicImage {
        source: Rc::new(DynamicImageSource { id }),
    }
}

fn bind_image(ordinal: u32) -> TextureBinding {
    TextureBinding::BindImage {
        image: Rc::new(RendererImage { ordinal }),
    }
}

#[test]
fn executor_dispatch_matches_oracle() {
    let log: Log = Rc::new(RefCell::new(Vec::new()));
    let last_batch: Rc<RefCell<Option<DrawBatch>>> = Rc::new(RefCell::new(None));
    // The resolver hands out image ordinal 7 for the beforeView draw and
    // the pair batch needs ordinals 7 and 8; route by source id below.
    let resolve: Rc<crate::execution::ImageResolverFn> = Rc::new(
        |source: &DynamicImageSource, apply: &mut dyn FnMut(&ImageResourceOperation)| {
            apply(&image_op(source.id as u64));
            Rc::new(RendererImage { ordinal: source.id })
        },
    );
    let mut executor = RenderExecutor::new(
        Box::new(MockBackend {
            log: log.clone(),
            last_batch: last_batch.clone(),
        }),
        Box::new(MockServices { log: log.clone() }),
        resolve,
    );

    executor.execute(&ExecutionCommand::SetColor {
        color: v4(0.5, 0.25, 1.0, 1.0),
    });
    executor.execute(&ExecutionCommand::DrawBuffer {
        buffer: RendererDrawBuffer::Back,
        clear: true,
    });
    executor.execute(&ExecutionCommand::ImageResource {
        operation: Rc::new(image_op(5)),
    });
    executor.execute(&ExecutionCommand::StretchPic {
        rect: Rect {
            x: 10.0,
            y: 20.0,
            width: 100.0,
            height: 50.0,
        },
        uv: (0.0, 0.0, 1.0, 1.0),
        image: RendererImage { ordinal: 9 },
    });

    // stretch-pic geometry (oracle: left -0.975, right -0.725,
    // top 0.9333333333333333, bottom 0.7666666666666666, indices
    // [0,1,2,0,2,3], color from set-color).
    let pic = last_batch.borrow().clone().expect("pic batch");
    let BatchTexturing::Single { vertices } = &pic.texturing else {
        panic!("single texturing");
    };
    let left = ((10.0f64 / 800.0) * 2.0 - 1.0) as f32;
    let right = ((110.0f64 / 800.0) * 2.0 - 1.0) as f32;
    let top = (1.0 - (20.0f64 / 600.0) * 2.0) as f32;
    let bottom = (1.0 - (70.0f64 / 600.0) * 2.0) as f32;
    assert_eq!(vertices.len(), 4);
    assert_eq!(vertices[0].position.x, left);
    assert_eq!(vertices[1].position.x, right);
    assert_eq!(vertices[2].position.x, right);
    assert_eq!(vertices[3].position.x, left);
    assert_eq!(vertices[0].position.y, top);
    assert_eq!(vertices[2].position.y, bottom);
    assert_eq!(vertices[0].tex_coord, Vec2 { x: 0.0, y: 0.0 });
    assert_eq!(vertices[2].tex_coord, Vec2 { x: 1.0, y: 1.0 });
    assert_eq!(
        vertices[0].color,
        Vec4 {
            x: 0.5,
            y: 0.25,
            z: 1.0,
            w: 1.0
        }
    );
    assert_eq!(pic.indices, vec![0, 1, 2, 0, 2, 3]);

    let view_state = RenderViewState {
        viewport: Rect {
            x: 0.0,
            y: 0.0,
            width: 800.0,
            height: 600.0,
        },
        clear_depth: None,
        clear_color: None,
        clear_stencil: false,
        clip_plane: None,
        view_projection: None,
    };
    executor.execute(&ExecutionCommand::View {
        view: ExecutionView {
            state: view_state.clone(),
            before_view: vec![RenderOperation::Draw {
                batches: vec![single_batch(dynamic(7))],
            }],
            operations: vec![
                RenderOperation::Draw {
                    batches: vec![
                        single_batch(bind_image(3)),
                        pair_batch(dynamic(7), dynamic(8)),
                    ],
                },
                RenderOperation::ObjectOpacity {
                    opacity: 0.5,
                    batches: vec![single_batch(TextureBinding::RetainCurrentTexture)],
                },
                RenderOperation::Cull {
                    cull: crate::submissions::CullMode::Back,
                },
            ],
        },
    });
    executor.execute(&ExecutionCommand::SwapBuffers {
        captures: vec![1, 2],
    });
    executor.execute(&ExecutionCommand::View {
        view: ExecutionView {
            state: view_state,
            before_view: vec![],
            operations: vec![RenderOperation::Draw {
                batches: vec![single_batch(dynamic(7))],
            }],
        },
    });

    let expected: Vec<String> = [
        "selectDrawBuffer back true",
        "apply image create-image ord=5",
        "imageApplied create-image",
        "beginView 0,0,800,600",
        "prepareGeometry",
        "begin",
        "applyTexture 0 bind-image 9",
        "draw",
        "cleanup",
        "apply image create-image ord=7",
        "imageApplied create-image",
        "prepareGeometry",
        "begin",
        "applyTexture 0 bind-image 7",
        "draw",
        "cleanup",
        "beginView 0,0,800,600",
        "prepareGeometry",
        "begin",
        "applyTexture 0 bind-image 3",
        "draw",
        "cleanup",
        "apply image create-image ord=7",
        "imageApplied create-image",
        "apply image create-image ord=8",
        "imageApplied create-image",
        "prepareGeometry",
        "begin",
        "applyTexture 0 bind-image 7",
        "applyTexture 1 bind-image 8",
        "draw",
        "cleanup",
        "withObjectOpacity 0.5",
        "prepareGeometry",
        "begin",
        "applyTexture 0 retain-current-texture",
        "draw",
        "cleanup",
        "opacityEnd 0.5",
        "drawImmediate cull",
        "swap [1,2]",
        "beginView 0,0,800,600",
        "apply image create-image ord=7",
        "imageApplied create-image",
        "prepareGeometry",
        "begin",
        "applyTexture 0 bind-image 7",
        "draw",
        "cleanup",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    assert_eq!(*log.borrow(), expected);
}

#[test]
fn resolver_resolves_once_per_draw_and_keeps_identity() {
    let resolve = resolve_for(7);
    {
        let applied = std::cell::Cell::new(0usize);
        let mut apply = |_op: &ImageResourceOperation| {
            applied.set(applied.get() + 1);
        };
        let mut resolver = create_texture_resolver(&mut apply, resolve.as_ref());
        assert_eq!(resolver(&dynamic(7)), Some(bind_image(7)));
        assert_eq!(resolver(&dynamic(7)), Some(bind_image(7)));
        assert_eq!(applied.get(), 1, "same source resolves once per resolver");
        assert_eq!(resolver(&bind_image(3)), None);
        assert_eq!(resolver(&TextureBinding::RetainCurrentTexture), None);
    }

    // unchanged batch keeps its identity (Borrowed).
    let plain = single_batch(bind_image(3));
    let mut applied1 = 0usize;
    let mut apply1 = |_op: &ImageResourceOperation| applied1 += 1;
    let out = resolve_draw_textures(&plain, &mut apply1, resolve.as_ref());
    assert!(
        matches!(out, Cow::Borrowed(_)),
        "unchanged batch must be Borrowed"
    );

    // dynamic batch resolves once, through apply.
    let mut applied2 = 0usize;
    let mut apply2 = |_op: &ImageResourceOperation| applied2 += 1;
    let dyn_batch = single_batch(dynamic(7));
    let out = resolve_draw_textures(&dyn_batch, &mut apply2, resolve.as_ref());
    assert!(matches!(out, Cow::Owned(_)), "resolved batch must be Owned");
    assert_eq!(applied2, 1);
    if let Cow::Owned(next) = out {
        assert_eq!(&*next.texture, &bind_image(7));
    }

    // pair batch with two dynamic sources resolves both.
    let mut applied3 = 0usize;
    let mut apply3 = |_op: &ImageResourceOperation| applied3 += 1;
    let two_sources: Rc<crate::execution::ImageResolverFn> = Rc::new(
        |source: &DynamicImageSource, apply: &mut dyn FnMut(&ImageResourceOperation)| {
            apply(&image_op(source.id as u64));
            Rc::new(RendererImage { ordinal: source.id })
        },
    );
    let pair = pair_batch(dynamic(7), dynamic(8));
    let out = resolve_draw_textures(&pair, &mut apply3, two_sources.as_ref());
    assert_eq!(applied3, 2, "both sources resolved");
    if let Cow::Owned(next) = out {
        assert_eq!(&*next.texture, &bind_image(7));
        if let BatchTexturing::Pair { second, .. } = &next.texturing {
            assert_eq!(&*second.binding, &bind_image(8));
        } else {
            panic!("pair texturing");
        }
    } else {
        panic!("pair batch must be Owned");
    }
}

#[test]
fn replace_backend_swaps_dispatch_target() {
    let log_a: Log = Rc::new(RefCell::new(Vec::new()));
    let log_b: Log = Rc::new(RefCell::new(Vec::new()));
    let slot: Rc<RefCell<Option<DrawBatch>>> = Rc::new(RefCell::new(None));
    let mut executor = RenderExecutor::new(
        Box::new(MockBackend {
            log: log_a.clone(),
            last_batch: slot.clone(),
        }),
        Box::new(MockServices { log: log_a.clone() }),
        resolve_for(7),
    );
    executor.replace_backend(Box::new(MockBackend {
        log: log_b.clone(),
        last_batch: slot,
    }));
    executor.execute(&ExecutionCommand::DrawBuffer {
        buffer: RendererDrawBuffer::Front,
        clear: false,
    });
    assert!(log_a.borrow().is_empty());
    assert_eq!(*log_b.borrow(), vec!["selectDrawBuffer front false"]);
}
