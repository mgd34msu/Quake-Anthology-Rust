// SPDX-License-Identifier: GPL-2.0-or-later
//! `CpuRenderTarget` dispatch tests with the oracle call log for the
//! mock stream (same stream shape as the executor oracle in 151z66).

use crate::cpu_commands::{CpuBackend, CpuFrame, CpuPresenter, CpuRenderTarget};
use crate::cpu_fog::CpuFramebuffer;
use crate::execution::{
    ExecutionCommand, ExecutionView, PreparedBackendDraw, RenderViewState, RendererBackend,
};
use crate::resources::{
    ImageLevel, ImageResourceOperation, RenderImage, RendererImageSource, RendererResourceOwner,
    TextureFilter, TextureSampling,
};
use crate::submissions::{DrawBatch, Rect, RenderOperation, RenderState, RendererImage};
use quake_contracts::math::Vec4;
use std::cell::RefCell;
use std::rc::Rc;

struct MockBackend {
    log: Rc<RefCell<Vec<String>>>,
    owner: Rc<RendererResourceOwner>,
    frame: Rc<CpuFramebuffer>,
}

impl CpuBackend for MockBackend {
    fn owner(&self) -> &RendererResourceOwner {
        &self.owner
    }

    fn width(&self) -> u32 {
        800
    }

    fn height(&self) -> u32 {
        600
    }

    fn draw(&mut self, batch: &DrawBatch) -> Result<(), String> {
        let vertices = match &batch.texturing {
            crate::submissions::BatchTexturing::Single { vertices } => vertices.len(),
            crate::submissions::BatchTexturing::Pair { vertices, .. } => vertices.len(),
        };
        self.log.borrow_mut().push(format!("draw v={vertices}"));
        Ok(())
    }

    fn with_object_opacity(
        &mut self,
        opacity: f64,
        draw: &mut dyn FnMut(&mut dyn CpuBackend) -> Result<(), String>,
    ) -> Result<(), String> {
        self.log
            .borrow_mut()
            .push(format!("withObjectOpacity {opacity}"));
        draw(self)
    }

    fn draw_immediate(&mut self, operation: &RenderOperation) -> Result<(), String> {
        self.log
            .borrow_mut()
            .push(format!("drawImmediate {operation:?}"));
        Ok(())
    }

    fn apply_image_resource(&mut self, operation: &ImageResourceOperation) -> Result<(), String> {
        self.log.borrow_mut().push("applyImageResource".to_string());
        let _ = operation;
        Ok(())
    }

    fn select_draw_buffer(
        &mut self,
        buffer: crate::execution::RendererDrawBuffer,
        clear: bool,
    ) -> Result<(), String> {
        self.log
            .borrow_mut()
            .push(format!("selectDrawBuffer {buffer:?} {clear}"));
        Ok(())
    }

    fn draw_stretch_pic(
        &mut self,
        _image: &RendererImage,
        _rect: &Rect,
        _uv: (f64, f64, f64, f64),
        color: Vec4,
    ) -> Result<(), String> {
        self.log.borrow_mut().push(format!(
            "stretchPic {:.2},{:.2}",
            color.x as f64, color.y as f64
        ));
        Ok(())
    }

    fn begin_view(&mut self, view: &RenderViewState) -> Result<(), String> {
        self.log.borrow_mut().push(format!(
            "beginView {},{}",
            view.viewport.width as i64, view.viewport.height as i64
        ));
        Ok(())
    }

    fn finish(&mut self) -> Result<(), String> {
        self.log.borrow_mut().push("finish".to_string());
        Ok(())
    }

    fn close(&mut self) {
        self.log.borrow_mut().push("close".to_string());
    }

    fn pixels(&self) -> &CpuFramebuffer {
        &self.frame
    }
}

struct MockPresenter {
    log: Rc<RefCell<Vec<String>>>,
    size: (u32, u32),
    name: &'static str,
}

impl CpuPresenter for MockPresenter {
    fn backend_name(&self) -> &str {
        self.name
    }

    fn drawable_size(&self) -> (u32, u32) {
        self.size
    }

    fn present(&mut self, _pixels: &CpuFramebuffer) {
        self.log.borrow_mut().push("present".to_string());
    }
}

fn owner() -> Rc<RendererResourceOwner> {
    Rc::new(RendererResourceOwner {
        session: quake_contracts::create_identity_owner("cpu-test")
            .session()
            .clone(),
        generation: 1,
    })
}

fn batch() -> DrawBatch {
    DrawBatch {
        fog: None,
        texture_effect: None,
        space: crate::submissions::BatchSpace::Clip,
        primitive: Rc::new(crate::submissions::BatchPrimitive::Triangles),
        indices: vec![0, 1, 2],
        texture: Rc::new(crate::submissions::TextureBinding::RetainCurrentTexture),
        state: RenderState {
            blend_source: crate::submissions::BlendFactor::SrcAlpha,
            blend_destination: crate::submissions::BlendFactor::OneMinusSrcAlpha,
            depth_test: crate::submissions::DepthTest::Always,
            depth_write: false,
            alpha_test: crate::submissions::AlphaTest::None,
            cull: crate::submissions::CullMode::None,
            depth_range: [0.0, 1.0],
            polygon_offset: None,
        },
        lighting: crate::submissions::BatchLighting::Vertex,
        texturing: crate::submissions::BatchTexturing::Single { vertices: vec![] },
    }
}

fn target(log: Rc<RefCell<Vec<String>>>, owner: Rc<RendererResourceOwner>) -> CpuRenderTarget {
    CpuRenderTarget::new(
        Box::new(MockBackend {
            log,
            owner,
            frame: Rc::new(CpuFramebuffer::new(800, 600, 1.0)),
        }),
        None,
    )
    .expect("target")
}

fn image_op(ordinal: u64) -> ImageResourceOperation {
    ImageResourceOperation::CreateImage {
        image: Rc::new(crate::resources::RendererImage {
            owner: owner(),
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

#[test]
fn dispatch_order_and_pic_color() {
    let log = Rc::new(RefCell::new(Vec::new()));
    let o = owner();
    let mut target = target(log.clone(), o.clone());
    let frame = CpuFrame {
        owner: o.clone(),
        commands: vec![
            ExecutionCommand::SetColor {
                color: Vec4 {
                    x: 0.5,
                    y: 0.25,
                    z: 1.0,
                    w: 1.0,
                },
            },
            ExecutionCommand::ImageResource {
                operation: Rc::new(image_op(5)),
            },
            ExecutionCommand::StretchPic {
                rect: Rect {
                    x: 10.0,
                    y: 20.0,
                    width: 100.0,
                    height: 50.0,
                },
                uv: (0.0, 0.0, 1.0, 1.0),
                image: RendererImage { ordinal: 9 },
            },
            ExecutionCommand::View {
                view: ExecutionView {
                    state: RenderViewState {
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
                    before_view: vec![RenderOperation::Draw {
                        batches: vec![batch()],
                    }],
                    operations: vec![RenderOperation::ObjectOpacity {
                        opacity: 0.5,
                        batches: vec![batch()],
                    }],
                },
            },
            ExecutionCommand::SwapBuffers { captures: vec![] },
        ],
    };
    target.execute(&frame).expect("execute");
    assert_eq!(
        *log.borrow(),
        vec![
            "applyImageResource",
            "stretchPic 0.50,0.25",
            "draw v=0",
            "beginView 800,600",
            "withObjectOpacity 0.5",
            "draw v=0",
            "finish",
        ]
    );
}

#[test]
fn foreign_owner_rejected() {
    let log = Rc::new(RefCell::new(Vec::new()));
    let o = owner();
    let other = Rc::new(RendererResourceOwner {
        session: quake_contracts::create_identity_owner("other")
            .session()
            .clone(),
        generation: 1,
    });
    let mut target = target(log, o);
    assert_eq!(
        target.execute(&CpuFrame {
            owner: other,
            commands: vec![],
        }),
        Err("CPU frame belongs to another renderer owner".to_string())
    );
}

#[test]
fn presenter_rules() {
    let log = Rc::new(RefCell::new(Vec::new()));
    let o = owner();
    // Wrong backend kind → constructor error.
    let presenter = Box::new(MockPresenter {
        log: log.clone(),
        size: (800, 600),
        name: "gl",
    });
    let backend = Box::new(MockBackend {
        log: log.clone(),
        owner: o.clone(),
        frame: Rc::new(CpuFramebuffer::new(800, 600, 1.0)),
    });
    assert!(matches!(
        CpuRenderTarget::new(backend, Some(presenter)),
        Err(next) if next == "CPU rendering requires an SDL CPU window"
    ));

    // Size mismatch on present → RangeError text.
    let backend = Box::new(MockBackend {
        log: log.clone(),
        owner: o.clone(),
        frame: Rc::new(CpuFramebuffer::new(800, 600, 1.0)),
    });
    let presenter = Box::new(MockPresenter {
        log: log.clone(),
        size: (640, 480),
        name: "cpu",
    });
    let mut target = CpuRenderTarget::new(backend, Some(presenter)).expect("target");
    assert_eq!(
        target.present(),
        Err("CPU framebuffer dimensions must match the SDL drawable".to_string())
    );

    // Matching → finish + present.
    let backend = Box::new(MockBackend {
        log: log.clone(),
        owner: o.clone(),
        frame: Rc::new(CpuFramebuffer::new(800, 600, 1.0)),
    });
    let presenter = Box::new(MockPresenter {
        log: log.clone(),
        size: (800, 600),
        name: "cpu",
    });
    let mut target = CpuRenderTarget::new(backend, Some(presenter)).expect("target");
    target.present().expect("present");
    // The mismatching present() also ran finish() before failing (TS).
    assert_eq!(*log.borrow(), vec!["finish", "finish", "present"]);
}

#[test]
fn close_runs_backend_close() {
    let log = Rc::new(RefCell::new(Vec::new()));
    let o = owner();
    let mut target = target(log.clone(), o);
    target.close();
    assert_eq!(*log.borrow(), vec!["close"]);
}
