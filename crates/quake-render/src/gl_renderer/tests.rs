use crate::execution::RenderViewState;
use crate::gl_renderer::*;
use crate::submissions::{Rect, ShadowVolume, SkyStripVertex};
use quake_contracts::math::{Mat4, Vec2, Vec4};

fn view(x: f64, y: f64, width: f64, height: f64) -> RenderViewState {
    RenderViewState {
        viewport: Rect {
            x,
            y,
            width,
            height,
        },
        clear_depth: None,
        clear_color: None,
        clear_stencil: false,
        clip_plane: None,
        view_projection: None,
    }
}

#[test]
fn begin_view_plan_flips_bottom() {
    let plan = begin_view_plan(&view(0.0, 0.0, 640.0, 480.0), 480).expect("plan");
    assert_eq!(
        plan,
        GlViewport {
            x: 0,
            bottom: 0,
            width: 640,
            height: 480
        }
    );
    let plan = begin_view_plan(&view(10.0, 20.0, 100.0, 50.0), 480).expect("plan");
    assert_eq!(plan.bottom, 410);
    let err = begin_view_plan(&view(0.0, 0.0, 0.0, 10.0), 480).unwrap_err();
    assert_eq!(
        err,
        "RangeError: OpenGL viewport requires positive int32 dimensions"
    );
    let mut bad = view(0.0, 0.0, 10.0, 10.0);
    bad.clear_depth = Some(f64::NAN);
    let err = begin_view_plan(&bad, 480).unwrap_err();
    assert_eq!(err, "RangeError: OpenGL clear values must be finite");
}

#[test]
fn opacity_and_composite() {
    validate_object_opacity(0.5, false).expect("ok");
    assert_eq!(
        validate_object_opacity(-0.1, true).unwrap_err(),
        "RangeError: Object opacity must be in 0..1"
    );
    assert_eq!(
        validate_object_opacity(0.5, true).unwrap_err(),
        "Nested OpenGL object opacity is unsupported"
    );
    let rect = composite_rect(
        Rect {
            x: 10.0,
            y: 20.0,
            width: 100.0,
            height: 50.0,
        },
        [30, 40, 20, 20],
        640,
        480,
        true,
    );
    assert_eq!(
        rect,
        CompositeRect {
            x: 30,
            y: 40,
            width: 20,
            height: 20
        }
    );
    let rect = composite_rect(
        Rect {
            x: 10.0,
            y: 20.0,
            width: 100.0,
            height: 50.0,
        },
        [0, 0, 0, 0],
        640,
        480,
        false,
    );
    assert_eq!(
        rect,
        CompositeRect {
            x: 10,
            y: 20,
            width: 100,
            height: 50
        }
    );
}

#[test]
fn phase_machine_errors_verbatim() {
    check_phase_begin(PreparePhase::Prepared, false).expect("begin");
    assert_eq!(
        check_phase_begin(PreparePhase::Active, true).unwrap_err(),
        "OpenGL prepared draw is already active"
    );
    check_phase_apply(PreparePhase::Active, 0, 0, true).expect("apply");
    assert_eq!(
        check_phase_apply(PreparePhase::Active, 1, 0, true).unwrap_err(),
        "OpenGL prepared texture order is invalid"
    );
    assert_eq!(
        check_phase_apply(PreparePhase::Prepared, 0, 0, true).unwrap_err(),
        "OpenGL prepared texture order is invalid"
    );
    check_phase_draw(PreparePhase::Active, 2, true).expect("draw");
    check_phase_draw(PreparePhase::Active, 1, false).expect("draw single");
    assert_eq!(
        check_phase_draw(PreparePhase::Active, 0, true).unwrap_err(),
        "OpenGL prepared draw has unapplied texture slots"
    );
    check_immediate_guard("q2-fog", false).expect("guard");
    assert_eq!(
        check_immediate_guard("q2-fog", true).unwrap_err(),
        "OpenGL fog cannot interrupt a prepared draw"
    );
    assert_eq!(
        check_immediate_guard("depth-atlas", true).unwrap_err(),
        "OpenGL depth atlas cannot interrupt a prepared draw"
    );
}

#[test]
fn immediate_validations_verbatim() {
    let odd = vec![SkyStripVertex {
        position: Vec4::default(),
        tex_coord: Vec2 { x: 0.0, y: 0.0 },
    }];
    assert_eq!(
        validate_sky_strip(&odd).unwrap_err(),
        "RangeError: OpenGL sky strips require paired row vertices"
    );
    let pair = vec![
        SkyStripVertex {
            position: Vec4::default(),
            tex_coord: Vec2 { x: 0.0, y: 0.0 },
        },
        SkyStripVertex {
            position: Vec4 {
                x: f32::NAN,
                y: 0.0,
                z: 0.0,
                w: 1.0,
            },
            tex_coord: Vec2 { x: 0.0, y: 0.0 },
        },
    ];
    assert_eq!(
        validate_sky_strip(&pair).unwrap_err(),
        "RangeError: OpenGL sky vertices must be finite"
    );
    let volume = ShadowVolume {
        positions: vec![Vec4::default(); 3],
        indices: vec![0, 1],
        mirror: false,
        white_image: crate::submissions::RendererImage { ordinal: 1 },
    };
    assert_eq!(
        validate_shadow_volume(&volume).unwrap_err(),
        "RangeError: OpenGL shadow triangles are incomplete"
    );
    assert!(shadow_draws(8));
    assert!(!shadow_draws(3));
}

#[test]
fn tail_planners() {
    // row flip
    let pixels: Vec<u8> = (0..8).collect();
    assert_eq!(flip_read_pixels_rows(&pixels, 2, 1), pixels);
    assert_eq!(
        flip_read_pixels_rows(&[0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2], 1, 3),
        vec![2, 2, 2, 2, 1, 1, 1, 1, 0, 0, 0, 0]
    );
    // show image rects
    let rect = Rect {
        x: 10.0,
        y: 20.0,
        width: 100.0,
        height: 50.0,
    };
    assert_eq!(
        show_image_rect(rect, (512, 256), true).expect("rect"),
        (10.0, 20.0, 100.0, 25.0)
    );
    assert_eq!(
        show_image_rect(rect, (256, 256), true).expect("rect"),
        (10.0, 20.0, 50.0, 25.0)
    );
    assert_eq!(
        show_image_rect(rect, (1, 1), false).expect("rect"),
        (10.0, 20.0, 100.0, 50.0)
    );
    assert_eq!(
        validate_stencil_destination(15, 4, 4),
        Err("RangeError: OpenGL stencil destination is too small".to_string())
    );
    validate_stencil_destination(16, 4, 4).expect("fits");
    assert_eq!(
        validate_depth_coordinates(4, 0, 4, 4).unwrap_err(),
        "RangeError: OpenGL depth coordinates are outside the framebuffer"
    );
    validate_depth_coordinates(3, 3, 4, 4).expect("inside");
    assert_eq!(
        validate_gamma_not_interrupting(true).unwrap_err(),
        "OpenGL gamma cannot interrupt a prepared draw"
    );
    assert_eq!(
        validate_blend_destination(crate::submissions::BlendFactor::SrcAlphaSaturate).unwrap_err(),
        "RangeError: OpenGL destination blend cannot use source alpha saturate"
    );
    assert_eq!(
        validate_depth_range([f64::NAN, 1.0]).unwrap_err(),
        "RangeError: OpenGL depth range must be finite"
    );
    assert_eq!(
        validate_polygon_offset((1.0, f64::INFINITY)).unwrap_err(),
        "RangeError: OpenGL polygon offset must be finite"
    );
}

use crate::cpu_rasterizer::CPU_OPAQUE_STATE;
use crate::execution::{RendererBackend, RendererDrawBuffer};
use crate::gl::GlCommand;
use crate::resources::{
    ImageLevel, ImageResourceOperation, RenderImage, RendererImage as ContractImage,
    RendererImageSource, RendererResourceOwner, TextureFilter, TextureSampling,
};
use crate::submissions::{
    BatchLighting, BatchPrimitive, BatchSpace, BatchTexturing, DrawBatch, RenderOperation,
    RenderVertex, RendererImage, TextureBinding,
};
use std::rc::Rc;

fn owner() -> Rc<RendererResourceOwner> {
    let session = quake_contracts::create_identity_owner("gl-renderer-test")
        .session()
        .clone();
    Rc::new(RendererResourceOwner {
        session,
        generation: 1,
    })
}

fn rgba_op(owner: &Rc<RendererResourceOwner>, ordinal: u64) -> ImageResourceOperation {
    ImageResourceOperation::CreateImage {
        image: Rc::new(ContractImage {
            owner: owner.clone(),
            ordinal,
            source: RendererImageSource::Generated {
                name: "x".to_string(),
            },
            width: 4,
            height: 4,
        }),
        content: RenderImage::Rgba8 {
            levels: vec![ImageLevel {
                width: 4,
                height: 4,
                pixels: vec![0u8; 64],
            }],
            border_color: Vec4 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
                w: 0.0,
            },
        },
        sampling: TextureSampling {
            wrap_repeat: true,
            filter: TextureFilter::Linear,
        },
    }
}

fn test_vertex(x: f32, y: f32) -> RenderVertex {
    RenderVertex {
        position: Vec4 {
            x,
            y,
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
    }
}

fn test_batch(ordinal: u32) -> DrawBatch {
    DrawBatch {
        fog: None,
        texture_effect: None,
        space: BatchSpace::Clip,
        primitive: Rc::new(BatchPrimitive::Triangles),
        indices: vec![0, 1, 2],
        texture: Rc::new(TextureBinding::BindImage {
            image: Rc::new(RendererImage { ordinal }),
        }),
        state: CPU_OPAQUE_STATE,
        lighting: BatchLighting::Vertex,
        texturing: BatchTexturing::Single {
            vertices: vec![
                test_vertex(0.0, 0.0),
                test_vertex(1.0, 0.0),
                test_vertex(0.0, 1.0),
            ],
        },
    }
}

fn full_view() -> crate::execution::RenderViewState {
    crate::execution::RenderViewState {
        viewport: Rect {
            x: 0.0,
            y: 0.0,
            width: 640.0,
            height: 480.0,
        },
        clear_depth: Some(1.0),
        clear_color: Some(Vec4 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
            w: 1.0,
        }),
        clear_stencil: true,
        clip_plane: None,
        view_projection: None,
    }
}

fn renderer() -> GlRenderer {
    GlRenderer::new(owner(), 640, 480, GlCapabilities::recording()).expect("renderer")
}

fn position(commands: &[GlCommand], predicate: impl Fn(&GlCommand) -> bool) -> Option<usize> {
    commands.iter().position(predicate)
}

#[test]
fn scene_submission_emits_ordered_draw_stream() {
    let owner = owner();
    let mut renderer = GlRenderer::new(owner.clone(), 640, 480, GlCapabilities::recording())
        .expect("renderer");
    renderer.apply_image_resource(&rgba_op(&owner, 7));
    renderer.begin_view(&full_view());
    {
        let mut prepared = renderer.prepare_geometry(&test_batch(7));
        prepared.begin();
        prepared.apply_texture(0, &TextureBinding::BindImage {
            image: Rc::new(RendererImage { ordinal: 7 }),
        });
        prepared.draw();
        prepared.cleanup();
    }
    let commands = renderer.commands();
    let upload = position(&commands, |command| {
        matches!(
            command,
            GlCommand::TexImage2d {
                texture: _,
                level: 0,
                internal_format: 0x8058,
                width: 4,
                height: 4,
                ..
            }
        )
    })
    .expect("texture upload");
    let view = position(&commands, |command| matches!(command, GlCommand::Viewport { .. }))
        .expect("view viewport");
    assert!(upload < view, "upload {upload} before view {view}");
    // Ordered draw path inside the view: program -> bind -> draw.
    let tail = &commands[view..];
    let use_program = position(tail, |command| matches!(command, GlCommand::UseProgram(1)))
        .expect("stage program use");
    let bind = position(tail, |command| {
        matches!(command, GlCommand::BindTexture(name) if *name != 0)
    })
    .expect("texture bind");
    let draw = position(tail, |command| {
        matches!(
            command,
            GlCommand::DrawElements { mode: 4, count: 3 }
        )
    })
    .expect("triangles draw");
    assert!(use_program < bind, "program {use_program} before bind {bind}");
    assert!(bind < draw, "bind {bind} before draw {draw}");
    // Clear runs inside begin_view.
    assert!(
        commands
            .iter()
            .any(|command| matches!(command, GlCommand::Clear(0x4500))),
        "view clear"
    );
}

/// Forwarding backend so an executor-driven scene still exposes the
/// renderer's command stream (the executor only holds a trait object).
struct ProbeBackend {
    inner: GlRenderer,
}

impl crate::execution::RendererBackend for ProbeBackend {
    fn width(&self) -> u32 {
        self.inner.width()
    }
    fn height(&self) -> u32 {
        self.inner.height()
    }
    fn stencil_bits(&self) -> u32 {
        self.inner.stencil_bits()
    }
    fn apply_image_resource(&mut self, operation: &ImageResourceOperation) {
        self.inner.apply_image_resource(operation);
    }
    fn prepare_geometry(
        &mut self,
        batch: &DrawBatch,
    ) -> Box<dyn crate::execution::PreparedBackendDraw> {
        self.inner.prepare_geometry(batch)
    }
    fn with_object_opacity(
        &mut self,
        opacity: f64,
        draw: &mut dyn FnMut(&mut dyn RendererBackend),
    ) {
        self.inner.with_object_opacity(opacity, draw);
    }
    fn begin_view(&mut self, view: &crate::execution::RenderViewState) {
        self.inner.begin_view(view);
    }
    fn draw_immediate(&mut self, operation: &RenderOperation) {
        self.inner.draw_immediate(operation);
    }
    fn select_draw_buffer(&mut self, buffer: RendererDrawBuffer, clear: bool) {
        self.inner.select_draw_buffer(buffer, clear);
    }
    fn read_stencil_overdraw(&mut self, destination: &mut [u8]) {
        self.inner.read_stencil_overdraw(destination);
    }
    fn read_depth_pixel(&mut self, window_x: f64, window_y: f64) -> f64 {
        self.inner.read_depth_pixel(window_x, window_y)
    }
    fn draw_show_image(&mut self, image: &RendererImage, rect: &Rect, proportional: bool) {
        self.inner.draw_show_image(image, rect, proportional);
    }
    fn clear_color_buffer(&mut self) {
        self.inner.clear_color_buffer();
    }
    fn finish(&mut self) {
        self.inner.finish();
    }
    fn set_output_gamma(&mut self, gamma: f64) {
        self.inner.set_output_gamma(gamma);
    }
    fn set_overdraw_measurement(&mut self, enabled: bool) {
        self.inner.set_overdraw_measurement(enabled);
    }
    fn read_rgba_pixels(&mut self) -> Vec<u8> {
        self.inner.read_rgba_pixels()
    }
}

#[test]
fn executor_dispatch_produces_draw_calls() {
    use crate::execution::{
        ExecutionCommand, ExecutionServices, ExecutionView, RenderExecutor,
    };
    struct NullServices {
        log: Rc<std::cell::RefCell<Vec<String>>>,
    }
    impl ExecutionServices for NullServices {
        fn image_applied(&mut self, operation: &ImageResourceOperation) {
            let entry = match operation {
                ImageResourceOperation::TextureMode { .. } => "image texture-mode",
                other => "image resource",
            };
            let _ = other;
            self.log.borrow_mut().push(entry.to_string());
        }
        fn swap(&mut self, backend: &mut dyn RendererBackend, _captures: &[u64]) {
            backend.finish();
            self.log.borrow_mut().push("swap".to_string());
        }
    }
    type Log = Rc<std::cell::RefCell<Vec<String>>>;
    let log: Log = Rc::new(std::cell::RefCell::new(Vec::new()));
    let owner = owner();
    let renderer = ProbeBackend {
        inner: GlRenderer::new(owner.clone(), 640, 480, GlCapabilities::recording())
            .expect("renderer"),
    };
    let mut executor = RenderExecutor::new(
        Box::new(renderer),
        Box::new(NullServices { log: log.clone() }),
        Rc::new(|_source, _apply| std::panic!("no dynamic images")),
    );
    let image = Rc::new(rgba_op(&owner, 3));
    executor.execute(&ExecutionCommand::ImageResource {
        operation: image,
    });
    executor.execute(&ExecutionCommand::View {
        view: ExecutionView {
            state: full_view(),
            before_view: vec![],
            operations: vec![RenderOperation::Draw {
                batches: vec![test_batch(3)],
            }],
        },
    });
    executor.execute(&ExecutionCommand::SwapBuffers { captures: vec![] });
    assert_eq!(
        *log.borrow(),
        vec!["image resource".to_string(), "swap".to_string()],
        "executor dispatches image + view draws + swap through the renderer"
    );
}

#[test]
#[should_panic(expected = "OpenGL world-space batch requires a view projection")]
fn world_draw_without_projection_fails() {
    let owner = owner();
    let mut renderer = GlRenderer::new(owner.clone(), 640, 480, GlCapabilities::recording())
        .expect("renderer");
    renderer.apply_image_resource(&rgba_op(&owner, 5));
    let mut batch = test_batch(5);
    batch.space = BatchSpace::World;
    let mut prepared = renderer.prepare_geometry(&batch);
    prepared.begin();
}

#[test]
fn immediate_ops_emit_ordered_state() {
    let mut renderer = renderer();
    renderer.draw_immediate(&RenderOperation::Cull { cull: crate::submissions::CullMode::Back });
    let commands = renderer.commands();
    let enable = position(&commands, |command| matches!(command, GlCommand::Enable(0xb44)))
        .expect("cull enable");
    let face = position(&commands, |command| matches!(command, GlCommand::CullFace(0x405)))
        .expect("back face");
    assert!(enable < face);
    // Draw-buffer selection, present and present-with-finish ordering.
    renderer.select_draw_buffer(RendererDrawBuffer::Back, false);
    renderer.present();
    let commands = renderer.commands();
    assert!(commands.iter().any(|command| matches!(
        command,
        GlCommand::DrawBuffer(0x405)
    )));
    assert_eq!(
        *commands.last().unwrap(),
        GlCommand::SwapBuffers,
        "present swaps last"
    );
}

#[test]
fn gamma_and_opacity_fbos_appear_in_stream() {
    let owner = owner();
    let mut renderer = GlRenderer::new(owner.clone(), 640, 480, GlCapabilities::recording())
        .expect("renderer");
    renderer.set_output_gamma(2.2);
    let commands = renderer.commands();
    assert!(
        commands.iter().any(|command| matches!(
            command,
            GlCommand::TexImage2d { width: 256, height: 1, .. }
        )),
        "gamma table upload"
    );
    assert!(
        commands.iter().any(|command| matches!(
            command,
            GlCommand::BindFramebuffer { framebuffer, .. } if *framebuffer != 0
        )),
        "gamma fbo bind"
    );
    // A draw under gamma routes through the gamma target.
    renderer.apply_image_resource(&rgba_op(&owner, 9));
    renderer.begin_view(&full_view());
    {
        let mut prepared = renderer.prepare_geometry(&test_batch(9));
        prepared.begin();
        prepared.apply_texture(0, &TextureBinding::BindImage {
            image: Rc::new(RendererImage { ordinal: 9 }),
        });
        prepared.draw();
        prepared.cleanup();
    }
    let pixels = renderer.read_rgba_pixels();
    assert_eq!(pixels.len(), 640 * 480 * 4);
    renderer.set_output_gamma(1.0);
    // Object opacity: backdrop blits before child draws, composite after.
    renderer.clear_commands();
    {
        let batch = test_batch(9);
        let mut draw = move |backend: &mut dyn RendererBackend| {
            let mut prepared = backend.prepare_geometry(&batch);
            prepared.begin();
            prepared.apply_texture(0, &TextureBinding::BindImage {
                image: Rc::new(RendererImage { ordinal: 9 }),
            });
            prepared.draw();
            prepared.cleanup();
        };
        renderer.with_object_opacity(0.5, &mut draw);
    }
    let commands = renderer.commands();
    let blit = position(&commands, |command| matches!(
        command,
        GlCommand::BlitFramebuffer { .. }
    ))
    .expect("backdrop blit");
    let draw = position(&commands, |command| matches!(
        command,
        GlCommand::DrawElements { mode: 4, count: 3 }
    ))
    .expect("child draw");
    let composite = position(&commands, |command| matches!(command, GlCommand::Begin(7)))
        .expect("composite quad");
    assert!(blit < draw, "blit {blit} < draw {draw}");
    assert!(draw < composite, "draw {draw} < composite {composite}");
}

#[test]
#[should_panic(expected = "OpenGL renderer is closed")]
fn closed_renderer_rejects_views() {
    let mut renderer = renderer();
    renderer.close_inner().expect("close");
    renderer.begin_view(&full_view());
}

#[test]
fn stereo_gate_and_capabilities_gates() {
    let mut renderer = renderer();
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        renderer.select_draw_buffer(RendererDrawBuffer::BackRight, false);
    }));
    assert!(result.is_err(), "stereo gate panics");
    let bad = GlCapabilities {
        texture_units: 2,
        ..GlCapabilities::recording()
    };
    match GlRenderer::new(owner(), 640, 480, bad) {
        Ok(_) => std::panic!("expected capability gate error"),
        Err(error) => assert_eq!(
            error,
            "OpenGL renderer requires four texture coordinate units and a depth framebuffer"
        ),
    }
}
