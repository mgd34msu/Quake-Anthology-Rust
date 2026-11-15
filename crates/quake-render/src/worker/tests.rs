// SPDX-License-Identifier: GPL-2.0-or-later
//! Frontend facade tests: description decode, byte accounting, packet
//! splitting, host-request dispatch.

use crate::resources::{
    ImageLevel, ImageResourceOperation, RenderImage, RendererImage, RendererImageSource,
    RendererResourceOwner, TextureFilter, TextureSampling,
};
use crate::submissions::{
    BatchLighting, BatchTexturing, BlendFactor, DrawBatch, RenderState, RenderVertex,
    TextureBinding,
};
use crate::worker::{
    decode_description, wire_bytes, WorkerRenderer, WorkerTransportPeer, PACKET_BYTES,
};
use crate::worker_protocol::{WireError, WireValue};
use quake_contracts::math::{Vec2, Vec4};
use std::cell::RefCell;
use std::rc::Rc;

struct MockPeer {
    issued: Rc<RefCell<Vec<String>>>,
    calls: Vec<String>,
    closed: Rc<RefCell<bool>>,
}

impl WorkerTransportPeer for MockPeer {
    fn issue(&mut self, payload: &WireValue) {
        let commands = payload.get("commands");
        let final_packet = payload.get("final");
        let count = match commands {
            Some(WireValue::List(items)) => items.len(),
            _ => 0,
        };
        let final_packet = match final_packet {
            Some(WireValue::Bool(next)) => *next,
            _ => false,
        };
        self.issued
            .borrow_mut()
            .push(format!("issue execute {final_packet} n={count}"));
    }

    fn call(&mut self, payload: &WireValue) -> WireValue {
        let kind = match payload.get("kind") {
            Some(WireValue::Text(kind)) => kind.clone(),
            _ => "unknown".to_string(),
        };
        self.calls.push(format!("call {kind}"));
        WireValue::Null
    }

    fn synchronize(&mut self) {
        self.issued.borrow_mut().push("sync".to_string());
    }

    fn close(&mut self) {
        *self.closed.borrow_mut() = true;
    }

    fn is_closed(&self) -> bool {
        *self.closed.borrow()
    }
}

fn owner() -> Rc<RendererResourceOwner> {
    Rc::new(RendererResourceOwner {
        session: quake_contracts::create_identity_owner("worker-test")
            .session()
            .clone(),
        generation: 1,
    })
}

fn description_value() -> WireValue {
    WireValue::record(vec![
        ("backend", WireValue::text("gl")),
        ("width", WireValue::Number(800.0)),
        ("height", WireValue::Number(600.0)),
        ("stencilBits", WireValue::Number(8.0)),
        ("swapInterval", WireValue::Number(0.0)),
        ("driver", WireValue::Null),
        ("glConfig", WireValue::Null),
    ])
}

fn renderer(issued: Rc<RefCell<Vec<String>>>) -> WorkerRenderer {
    let closed = Rc::new(RefCell::new(false));
    WorkerRenderer::new(
        owner(),
        Box::new(MockPeer {
            issued,
            calls: Vec::new(),
            closed,
        }),
        crate::image_journal::RenderImageJournal::new(),
        Box::new(|_image, _captures| {}),
    )
}

#[test]
fn description_round_trip() {
    let description = decode_description(&description_value()).expect("decode description");
    assert_eq!(description.backend, "gl");
    assert_eq!(description.width, 800);
    assert_eq!(description.height, 600);
    assert_eq!(description.stencil_bits, 8);
    assert_eq!(description.swap_interval, 0);
    assert_eq!(description.driver, None);
    assert_eq!(description.gl_config, None);
}

#[test]
fn description_rejects_bad_backend() {
    let bad = WireValue::record(vec![
        ("backend", WireValue::text("vulkan")),
        ("width", WireValue::Number(800.0)),
        ("height", WireValue::Number(600.0)),
        ("stencilBits", WireValue::Number(8.0)),
        ("swapInterval", WireValue::Number(0.0)),
        ("driver", WireValue::Null),
        ("glConfig", WireValue::Null),
    ]);
    assert_eq!(
        decode_description(&bad),
        Err(WireError("Invalid render worker backend".to_string()))
    );
}

#[test]
fn wire_bytes_accounting() {
    assert_eq!(wire_bytes(&WireValue::Null), 8);
    assert_eq!(wire_bytes(&WireValue::Number(1.0)), 8);
    assert_eq!(wire_bytes(&WireValue::Text("ab".to_string())), 4);
    assert_eq!(wire_bytes(&WireValue::U8(vec![1, 2, 3])), 3);
    assert_eq!(
        wire_bytes(&WireValue::List(vec![WireValue::Null, WireValue::Null])),
        16 + 8 + 8
    );
    assert_eq!(
        wire_bytes(&WireValue::record(vec![
            ("a", WireValue::Text("xy".to_string())),
            ("b", WireValue::Number(2.0)),
        ])),
        16 + 4 + 8
    );
}

fn big_batch(vertices: usize) -> DrawBatch {
    let vertex = RenderVertex {
        position: Vec4 {
            x: 0.0,
            y: 0.0,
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
        texture: Rc::new(TextureBinding::RetainCurrentTexture),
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
            vertices: vec![vertex; vertices],
        },
    }
}

fn big_command(vertices: usize) -> crate::execution::ExecutionCommand {
    crate::execution::ExecutionCommand::View {
        view: crate::execution::ExecutionView {
            state: crate::execution::RenderViewState {
                viewport: crate::submissions::Rect {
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
            operations: vec![crate::submissions::RenderOperation::Draw {
                batches: vec![big_batch(vertices)],
            }],
        },
    }
}

#[test]
fn execute_splits_packets_at_ceiling() {
    let issued = Rc::new(RefCell::new(Vec::new()));
    let mut renderer = renderer(issued.clone());
    renderer.seed_description(description_value()).unwrap();
    renderer
        .execute(&[big_command(200_000), big_command(100)], &[], &[])
        .expect("execute");
    // sync (open), oversized non-final barrier + sync, final n=1.
    assert_eq!(
        *issued.borrow(),
        vec![
            "sync".to_string(),
            "issue execute false n=1".to_string(),
            "sync".to_string(),
            "issue execute true n=1".to_string(),
        ]
    );
    let _ = PACKET_BYTES;
}

#[test]
fn host_request_image_applied_journals() {
    let issued = Rc::new(RefCell::new(Vec::new()));
    let mut renderer = renderer(issued.clone());
    renderer.seed_description(description_value()).unwrap();
    let image = Rc::new(RendererImage {
        owner: renderer.owner().clone(),
        ordinal: 5,
        source: RendererImageSource::Generated {
            name: "x".to_string(),
        },
        width: 4,
        height: 4,
    });
    let operation = ImageResourceOperation::CreateImage {
        image: image.clone(),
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
    };
    let _wire = renderer.encoder_mut().image_operation(&operation);
    let payload = WireValue::record(vec![
        ("kind", WireValue::text("image-applied")),
        ("token", WireValue::Number(1.0)),
    ]);
    assert_eq!(renderer.host_request(&payload), WireValue::Null);
    let bad = WireValue::record(vec![
        ("kind", WireValue::text("image-applied")),
        ("token", WireValue::Number(9.0)),
    ]);
    let failure = renderer.host_request(&bad);
    assert_eq!(
        failure.get("workerFailure"),
        Some(&WireValue::text("Unknown renderer image acknowledgment"))
    );
}
