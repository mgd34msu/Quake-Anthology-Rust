// SPDX-License-Identifier: GPL-2.0-or-later
//! Worker-runtime dispatch tests: execute routing through the executor,
//! journal replay on CPU resize, prepared-draw lifecycle, closed guard.

use crate::execution::{
    ExecutionCommand, ExecutionServices, PreparedBackendDraw, RenderExecutor, RendererBackend,
};
use crate::resources::{
    ImageLevel, ImageResourceOperation, RenderImage, RendererImage, RendererImageSource,
    RendererResourceOwner, TextureFilter, TextureSampling,
};
use crate::submissions::{
    BatchLighting, BatchTexturing, BlendFactor, DrawBatch, Rect, RenderOperation, RenderState,
    RenderVertex, TextureBinding,
};
use crate::worker_protocol::{WireEncoder, WireError, WireValue};
use crate::worker_runtime::{RuntimeRequest, WorkerRuntime};
use quake_contracts::math::{Vec2, Vec4};
use std::cell::RefCell;
use std::rc::Rc;

struct MockPrepared {
    log: Rc<RefCell<Vec<String>>>,
}

impl PreparedBackendDraw for MockPrepared {
    fn begin(&mut self) {
        self.log.borrow_mut().push("begin".to_string());
    }

    fn apply_texture(&mut self, unit: u32, binding: &TextureBinding) {
        let desc = match binding {
            TextureBinding::BindImage { image } => format!("bind-image {}", image.ordinal),
            _ => "other".to_string(),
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
    log: Rc<RefCell<Vec<String>>>,
    width: u32,
    height: u32,
}

impl RendererBackend for MockBackend {
    fn width(&self) -> u32 {
        self.width
    }

    fn height(&self) -> u32 {
        self.height
    }

    fn stencil_bits(&self) -> u32 {
        8
    }

    fn apply_image_resource(&mut self, operation: &ImageResourceOperation) {
        let ordinal = match operation {
            ImageResourceOperation::CreateImage { image, .. }
            | ImageResourceOperation::UpdateImage { image, .. }
            | ImageResourceOperation::ReleaseImage { image } => Some(format!("{}", image.ordinal)),
            ImageResourceOperation::TextureMode { .. } => None,
        };
        self.log.borrow_mut().push(format!(
            "apply image ord={}",
            ordinal.as_deref().unwrap_or("-")
        ));
    }

    fn prepare_geometry(&mut self, _batch: &DrawBatch) -> Box<dyn PreparedBackendDraw> {
        self.log.borrow_mut().push("prepareGeometry".to_string());
        Box::new(MockPrepared {
            log: self.log.clone(),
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
    }

    fn begin_view(&mut self, view: &crate::execution::RenderViewState) {
        self.log.borrow_mut().push(format!(
            "beginView {},{},{},{}",
            view.viewport.width as i64,
            view.viewport.height as i64,
            view.viewport.x as i64,
            view.viewport.y as i64
        ));
    }

    fn draw_immediate(&mut self, operation: &RenderOperation) {
        self.log
            .borrow_mut()
            .push(format!("drawImmediate {operation:?}"));
    }

    fn select_draw_buffer(&mut self, _buffer: crate::execution::RendererDrawBuffer, _clear: bool) {}

    fn read_stencil_overdraw(&mut self, _destination: &mut [u8]) {}

    fn read_depth_pixel(&mut self, _x: f64, _y: f64) -> f64 {
        0.5
    }

    fn draw_show_image(
        &mut self,
        _image: &crate::submissions::RendererImage,
        _rect: &Rect,
        _proportional: bool,
    ) {
    }

    fn clear_color_buffer(&mut self) {}

    fn finish(&mut self) {
        self.log.borrow_mut().push("finish".to_string());
    }

    fn set_output_gamma(&mut self, _gamma: f64) {}

    fn set_overdraw_measurement(&mut self, _enabled: bool) {}

    fn read_rgba_pixels(&mut self) -> Vec<u8> {
        vec![0; (self.width * self.height * 4) as usize]
    }
}

fn owner() -> Rc<RendererResourceOwner> {
    Rc::new(RendererResourceOwner {
        session: quake_contracts::create_identity_owner("runtime-test")
            .session()
            .clone(),
        generation: 1,
    })
}

fn create_op(image: Rc<RendererImage>) -> ImageResourceOperation {
    ImageResourceOperation::CreateImage {
        image,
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

fn single_batch(texture: TextureBinding) -> DrawBatch {
    let vertex = |x: f64, y: f64| RenderVertex {
        position: Vec4 {
            x: x as f32,
            y: y as f32,
            z: 0.0,
            w: 1.0,
        },
        tex_coord: Vec2 { x: 0.0, y: 0.0 },
        color: Vec4 {
            x: 1.0,
            y: 1.0,
            z: 1.0,
            w: 1.0,
        },
    };
    DrawBatch {
        fog: None,
        texture_effect: None,
        space: crate::submissions::BatchSpace::Clip,
        primitive: Rc::new(crate::submissions::BatchPrimitive::Triangles),
        indices: vec![0, 1, 2],
        texture: Rc::new(texture),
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
        texturing: BatchTexturing::Single {
            vertices: vec![vertex(0.0, 0.0), vertex(1.0, 0.0), vertex(1.0, 1.0)],
        },
    }
}

struct BackendFactory {
    next_width: Rc<RefCell<Vec<u64>>>,
    log: Rc<RefCell<Vec<String>>>,
}

fn factory(
    next_width: Rc<RefCell<Vec<u64>>>,
    log: Rc<RefCell<Vec<String>>>,
) -> Rc<dyn Fn(u64, u64) -> Box<dyn RendererBackend>> {
    Rc::new(move |width, height| {
        next_width.borrow_mut().push(width);
        Box::new(MockBackend {
            log: log.clone(),
            width: width as u32,
            height: height as u32,
        })
    })
}

fn request_mock() -> RuntimeRequest {
    Rc::new(RefCell::new(|payload: &WireValue| {
        let _ = payload;
        WireValue::List(vec![])
    }))
}

fn init_payload(width: f64, height: f64) -> WireValue {
    WireValue::record(vec![
        ("backend", WireValue::text("cpu")),
        ("width", WireValue::Number(width)),
        ("height", WireValue::Number(height)),
        ("gamma", WireValue::Number(2.2)),
    ])
}

#[test]
fn execute_view_dispatches_through_executor() {
    let log = Rc::new(RefCell::new(Vec::new()));
    let o = owner();
    let mut encoder = WireEncoder::new(o.clone());
    let image = Rc::new(RendererImage {
        owner: o.clone(),
        ordinal: 3,
        source: RendererImageSource::Generated {
            name: "x".to_string(),
        },
        width: 4,
        height: 4,
    });
    let op = create_op(image.clone());
    let op_wire = encoder.image_operation(&op);
    let bind = TextureBinding::BindImage {
        image: Rc::new(crate::submissions::RendererImage { ordinal: 3 }),
    };
    let batch = single_batch(bind);
    let view = ExecutionCommand::View {
        view: crate::execution::ExecutionView {
            state: crate::execution::RenderViewState {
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
            },
            before_view: vec![],
            operations: vec![RenderOperation::Draw {
                batches: vec![batch],
            }],
        },
    };
    let command = encoder.command(&view, &[]);
    assert!(command.get("workerFailure").is_none(), "wire must not fail");

    let next_width = Rc::new(RefCell::new(Vec::new()));
    let mut runtime = WorkerRuntime::new(
        &init_payload(800.0, 600.0),
        request_mock(),
        factory(next_width, log.clone()),
    )
    .expect("runtime");
    let payload = WireValue::record(vec![
        ("kind", WireValue::text("execute")),
        ("commands", WireValue::List(vec![command])),
        ("final", WireValue::Bool(true)),
    ]);
    let result = runtime.dispatch(&payload).expect("dispatch");
    assert!(result.get("backend").is_some());
    let entries = log.borrow().clone();
    assert!(
        entries.contains(&"beginView 800,600,0,0".to_string()),
        "got {entries:?}"
    );
    assert!(entries.contains(&"prepareGeometry".to_string()));
    assert!(entries.contains(&"applyTexture 0 bind-image 3".to_string()));
    assert!(entries.contains(&"draw".to_string()));
    assert!(entries.contains(&"cleanup".to_string()));
    let _ = op_wire;
}

#[test]
fn cpu_resize_replays_the_journal() {
    let log = Rc::new(RefCell::new(Vec::new()));
    let next_width = Rc::new(RefCell::new(Vec::new()));
    let mut runtime = WorkerRuntime::new(
        &init_payload(800.0, 600.0),
        request_mock(),
        factory(next_width.clone(), log.clone()),
    )
    .expect("runtime");
    // Create an image, then resize: the new backend must see the op.
    let mut encoder = WireEncoder::new(runtime.owner().clone());
    let image = Rc::new(RendererImage {
        owner: runtime.owner().clone(),
        ordinal: 5,
        source: RendererImageSource::Generated {
            name: "x".to_string(),
        },
        width: 4,
        height: 4,
    });
    let wire = encoder.image_operation(&create_op(image));
    let payload = WireValue::record(vec![
        ("kind", WireValue::text("image")),
        ("operation", wire),
    ]);
    runtime.dispatch(&payload).expect("image");
    runtime
        .dispatch(&WireValue::record(vec![
            ("kind", WireValue::text("resize")),
            ("width", WireValue::Number(1024.0)),
            ("height", WireValue::Number(768.0)),
        ]))
        .expect("resize");
    assert_eq!(*next_width.borrow(), vec![800, 1024]);
    // Once for the original dispatch, once for the resize replay.
    let replayed = log
        .borrow()
        .iter()
        .filter(|entry| entry.as_str() == "apply image ord=5")
        .count();
    assert_eq!(
        replayed, 2,
        "original apply + journal replay onto the new backend"
    );
}

#[test]
fn prepared_unknown_draw_rejected() {
    let log = Rc::new(RefCell::new(Vec::new()));
    let next_width = Rc::new(RefCell::new(Vec::new()));
    let mut runtime = WorkerRuntime::new(
        &init_payload(800.0, 600.0),
        request_mock(),
        factory(next_width, log),
    )
    .expect("runtime");
    let payload = WireValue::record(vec![
        ("kind", WireValue::text("prepared")),
        ("id", WireValue::Number(9.0)),
        ("phase", WireValue::text("begin")),
    ]);
    assert_eq!(
        runtime.dispatch(&payload),
        Err(WireError("Unknown prepared worker draw".to_string()))
    );
}

#[test]
fn closed_runtime_rejects_dispatch() {
    let log = Rc::new(RefCell::new(Vec::new()));
    let next_width = Rc::new(RefCell::new(Vec::new()));
    let mut runtime = WorkerRuntime::new(
        &init_payload(800.0, 600.0),
        request_mock(),
        factory(next_width, log),
    )
    .expect("runtime");
    runtime.close().expect("close");
    assert_eq!(
        runtime.dispatch(&WireValue::record(vec![(
            "kind",
            WireValue::text("finish")
        )])),
        Err(WireError("Render worker is closed".to_string()))
    );
}
