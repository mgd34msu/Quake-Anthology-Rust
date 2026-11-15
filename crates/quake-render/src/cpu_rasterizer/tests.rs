use crate::cpu_rasterizer::{SoftwareRenderer, CPU_OPAQUE_STATE};
use crate::execution::{RenderViewState, RendererDrawBuffer};
use crate::resources::RendererResourceOwner;
use crate::submissions::Rect;
use crate::triangle_kernel::color_word;
use quake_contracts::math::Vec4;
use std::rc::Rc;

fn owner() -> Rc<RendererResourceOwner> {
    let session = quake_contracts::create_identity_owner("rasterizer-test")
        .session()
        .clone();
    Rc::new(RendererResourceOwner {
        session,
        generation: 1,
    })
}

fn renderer() -> SoftwareRenderer {
    SoftwareRenderer::new(4, 2, owner(), 8, 8, 8).expect("construct")
}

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
fn constructor_rejects_bad_dimensions_verbatim() {
    let err = SoftwareRenderer::new(0, 1, owner(), 8, 8, 8).unwrap_err();
    assert_eq!(
        err,
        "RangeError: Image dimensions must be positive integers with a safe storage size"
    );
    let err = SoftwareRenderer::new(1, 1, owner(), 3, 8, 8).unwrap_err();
    assert_eq!(
        err,
        "RangeError: CPU subpixel precision must be between 4 and 16 bits"
    );
    let err = SoftwareRenderer::new(1, 1, owner(), 8, 33, 8).unwrap_err();
    assert_eq!(
        err,
        "RangeError: CPU stencil precision must be between 0 and 32 bits"
    );
}

#[test]
fn defaults_match_opaque_state() {
    let r = renderer();
    assert_eq!(r.retained_state(), CPU_OPAQUE_STATE);
    assert_eq!(r.stencil_maximum, 255);
    assert!(r.framebuffer().depth.iter().all(|d| *d == 1.0));
    assert!(r
        .framebuffer()
        .stencil
        .as_ref()
        .unwrap()
        .iter()
        .all(|s| *s == 0));
    assert_eq!(r.viewport().width, 4.0);
}

#[test]
fn alpha_bits_zero_fill_is_alpha_forced_word() {
    let r = SoftwareRenderer::new(2, 2, owner(), 8, 8, 0).expect("construct");
    assert!(r
        .framebuffer()
        .color_words
        .iter()
        .all(|w| *w == color_word(0.0, 0.0, 0.0, 1.0)));
    assert_eq!(r.framebuffer().pixels[3], 255);
    assert_eq!(r.framebuffer().pixels[0], 0);
}

#[test]
fn begin_view_clears_viewport_region() {
    let mut r = renderer();
    let mut v = view(1.0, 0.0, 2.0, 1.0);
    v.clear_depth = Some(0.25);
    v.clear_color = Some(Vec4 {
        x: 0.5,
        y: 0.25,
        z: 0.125,
        w: 1.0,
    });
    v.clear_stencil = true;
    r.begin_view(&v).expect("view");
    let word = color_word(0.5, 0.25, 0.125, 1.0);
    // Row 0, x=1..3 cleared; x=0 untouched.
    assert_eq!(r.framebuffer().color_words[0], 0);
    assert_eq!(r.framebuffer().color_words[1], word);
    assert_eq!(r.framebuffer().color_words[2], word);
    assert_eq!(r.framebuffer().depth[1], 0.25);
    assert_eq!(r.framebuffer().depth[0], 1.0);
    // Row 1 untouched (viewport height 1).
    assert_eq!(r.framebuffer().color_words[4], 0);
}

#[test]
fn begin_view_rejects_bad_viewport_verbatim() {
    let mut r = renderer();
    let err = r.begin_view(&view(0.5, 0.0, 2.0, 1.0)).unwrap_err();
    assert_eq!(
        err,
        "RangeError: CPU viewport must have integer coordinates and positive dimensions"
    );
    let mut v = view(0.0, 0.0, 2.0, 1.0);
    v.clear_depth = Some(f64::NAN);
    let err = r.begin_view(&v).unwrap_err();
    assert_eq!(err, "RangeError: CPU clear values must be finite");
}

#[test]
fn opacity_composite_matches_oracle() {
    let mut r = SoftwareRenderer::new(4, 1, owner(), 8, 8, 8).expect("construct");
    r.framebuffer_mut().pixels = vec![
        10, 20, 30, 40, 50, 60, 70, 80, 90, 100, 110, 120, 130, 140, 150, 160,
    ];
    r.framebuffer_mut().sync_words_to_pixels();
    r.with_object_opacity(0.25, &mut |r: &mut SoftwareRenderer| {
        r.framebuffer_mut().pixels = vec![
            100, 200, 50, 255, 0, 0, 0, 0, 255, 255, 255, 255, 10, 10, 10, 10,
        ];
        r.framebuffer_mut().sync_words_to_pixels();
        Ok(())
    })
    .expect("opacity");
    assert_eq!(
        r.framebuffer().pixels,
        vec![33, 65, 35, 94, 38, 45, 53, 60, 131, 139, 146, 154, 100, 108, 115, 123]
    );
}

#[test]
fn opacity_zero_skips_draw_and_nesting_is_an_error() {
    let mut r = renderer();
    let mut called = false;
    r.with_object_opacity(0.0, &mut |_: &mut SoftwareRenderer| {
        called = true;
        Ok(())
    })
    .expect("zero");
    assert!(!called);
    let err = r
        .with_object_opacity(-0.1, &mut |_: &mut SoftwareRenderer| Ok(()))
        .unwrap_err();
    assert_eq!(err, "RangeError: Object opacity must be in 0..1");
    // Nesting: opacity 1 runs draw without compositing.
    let mut inner: Option<String> = None;
    r.with_object_opacity(1.0, &mut |r: &mut SoftwareRenderer| {
        inner = Some(
            r.with_object_opacity(0.5, &mut |_: &mut SoftwareRenderer| Ok(()))
                .unwrap_err(),
        );
        Ok(())
    })
    .expect("one");
    assert_eq!(inner, Some("Object opacity scopes cannot nest".to_string()));
}

#[test]
fn gamma_identity_and_remap() {
    let mut r = renderer();
    r.set_output_gamma(1.0).expect("identity");
    assert_eq!(r.pixels(), &r.framebuffer().pixels[..]);
    r.set_output_gamma(2.0).expect("remap");
    // Alpha bytes pass through untouched; rgb remapped by the table.
    assert_eq!(r.framebuffer().pixels[3], r.pixels()[3]);
    assert_eq!(r.framebuffer().pixels[7], r.pixels()[7]);
    let err = r.set_output_gamma(4.0).unwrap_err();
    assert_eq!(err, "RangeError: Output gamma must be between 0.5 and 3");
}

#[test]
fn depth_readback_flips_y_and_frounds() {
    let mut r = renderer();
    r.framebuffer_mut().depth[0] = 1.0 / 3.0;
    let value = r.read_depth_pixel(0, 1).expect("read");
    assert_eq!(value, ((1.0f64 / 3.0) as f32) as f64);
    let err = r.read_depth_pixel(4, 0).unwrap_err();
    assert_eq!(
        err,
        "RangeError: CPU depth readback coordinates must be inside the framebuffer"
    );
}

#[test]
fn closed_renderer_asserts_verbatim() {
    let mut r = renderer();
    r.close();
    r.close();
    assert_eq!(
        r.assert_open_debug(),
        Err("CPU renderer is closed".to_string())
    );
    assert_eq!(
        r.begin_view(&view(0.0, 0.0, 1.0, 1.0)).unwrap_err(),
        "CPU renderer is closed"
    );
}

#[test]
fn stereo_buffer_gate_and_magenta_clear() {
    let mut r = renderer();
    let err = r
        .select_draw_buffer(RendererDrawBuffer::BackLeft, false)
        .unwrap_err();
    assert_eq!(err, "CPU stereo draw buffers are unavailable");
    r.select_draw_buffer(RendererDrawBuffer::Back, true)
        .expect("back clear");
    let word = color_word(1.0, 0.0, 0.5, 1.0);
    assert!(r.framebuffer().color_words.iter().all(|w| *w == word));
}

#[test]
fn retained_state_setters() {
    let mut r = renderer();
    r.set_depth_range([0.1, 0.9]).expect("range");
    r.set_cull(crate::submissions::CullMode::Back)
        .expect("cull");
    r.set_polygon_offset(Some((1.0, 2.0))).expect("offset");
    let state = r.retained_state();
    assert_eq!(state.depth_range, [0.1, 0.9]);
    assert_eq!(state.cull, crate::submissions::CullMode::Back);
    assert_eq!(state.polygon_offset, Some((1.0, 2.0)));
    r.set_clip_plane(Some(Vec4 {
        x: 0.0,
        y: 0.0,
        z: 1.0,
        w: 5.0,
    }))
    .expect("clip");
    assert!(r.portal_view());
    r.set_clip_plane(None).expect("clear clip");
    assert!(!r.portal_view());
}

mod slice_b {
    use super::*;
    use crate::cpu_rasterizer::{indexed_vertex, snapshot_batch, validate_batch};
    use crate::submissions::{
        BatchLighting, BatchPrimitive, BatchSpace, BatchTexturing, BlendEnvironment, BlendFactor,
        DrawBatch, MultitextureVertex, RenderVertex, TextureBinding, TextureBundle,
    };
    use crate::triangle_kernel::{Blending, BoundTexture};
    use quake_contracts::math::{Mat4, Vec2};
    use std::rc::Rc;

    fn vertex(x: f32) -> RenderVertex {
        RenderVertex {
            position: Vec4 {
                x,
                y: 0.0,
                z: 0.0,
                w: 1.0,
            },
            tex_coord: Vec2 { x: 0.5, y: 0.25 },
            color: Vec4 {
                x: 1.0,
                y: 0.5,
                z: 0.25,
                w: 0.5,
            },
        }
    }

    fn batch(indices: Vec<u32>, vertices: Vec<RenderVertex>) -> DrawBatch {
        DrawBatch {
            fog: None,
            texture_effect: None,
            space: BatchSpace::Clip,
            primitive: Rc::new(BatchPrimitive::Triangles),
            indices,
            texture: Rc::new(TextureBinding::RetainCurrentTexture),
            state: crate::cpu_rasterizer::CPU_OPAQUE_STATE,
            lighting: BatchLighting::Vertex,
            texturing: BatchTexturing::Single { vertices },
        }
    }

    #[test]
    fn snapshot_clip_is_identity() {
        let input = batch(vec![0, 1, 2], vec![vertex(1.0), vertex(2.0), vertex(3.0)]);
        let out = snapshot_batch(&input, None).expect("snapshot");
        assert_eq!(out.indices, vec![0, 1, 2]);
        let BatchTexturing::Single { vertices } = &out.texturing else {
            panic!("single");
        };
        assert_eq!(vertices[1].position.x, 2.0);
        assert_eq!(vertices[1].position.w, 1.0);
    }

    #[test]
    fn snapshot_world_projects_with_w_one() {
        let input = DrawBatch {
            space: BatchSpace::World,
            ..batch(vec![0, 1, 2], vec![vertex(1.0), vertex(2.0), vertex(3.0)])
        };
        let identity: Mat4 = [
            1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
        ];
        let out = snapshot_batch(&input, Some(&identity)).expect("snapshot");
        let BatchTexturing::Single { vertices } = &out.texturing else {
            panic!("single");
        };
        assert_eq!(vertices[0].position.x, 1.0);
        assert_eq!(vertices[0].position.w, 1.0);
        let err = snapshot_batch(&input, None).unwrap_err();
        assert_eq!(err, "CPU world-space batch requires a view projection");
    }

    #[test]
    fn indexed_vertex_single_has_zero_second_uv() {
        let input = batch(vec![2, 0, 1], vec![vertex(1.0), vertex(2.0), vertex(3.0)]);
        let corner = indexed_vertex(&input, 0).expect("corner");
        assert_eq!(corner.position.x, 3.0);
        assert_eq!(corner.tex_coord.x, 0.5);
        assert_eq!(corner.tex_coord2.x, 0.0);
        assert_eq!(corner.world_position.x, 0.0);
    }

    #[test]
    fn indexed_vertex_pair_keeps_second_uv() {
        let input = DrawBatch {
            texturing: BatchTexturing::Pair {
                vertices: vec![
                    MultitextureVertex {
                        base: vertex(1.0),
                        tex_coord2: Vec2 { x: 0.75, y: 0.875 },
                    },
                    MultitextureVertex {
                        base: vertex(2.0),
                        tex_coord2: Vec2 { x: 0.25, y: 0.125 },
                    },
                ],
                second: TextureBundle {
                    binding: Rc::new(TextureBinding::RetainCurrentTexture),
                    environment: BlendEnvironment::Add,
                },
            },
            ..batch(vec![0, 1], vec![])
        };
        let corner = indexed_vertex(&input, 1).expect("corner");
        assert_eq!(corner.tex_coord2.x, 0.25);
        let err = indexed_vertex(
            &DrawBatch {
                indices: vec![9],
                ..input.clone()
            },
            0,
        )
        .unwrap_err();
        assert_eq!(err, "RangeError: Missing triangle vertex");
    }

    #[test]
    fn setup_constants_classify_blending() {
        let renderer = renderer();
        let classify = |source, destination| {
            renderer
                .batch_setup_constants(
                    &DrawBatch {
                        state: crate::submissions::RenderState {
                            blend_source: source,
                            blend_destination: destination,
                            ..crate::cpu_rasterizer::CPU_OPAQUE_STATE
                        },
                        ..batch(vec![], vec![])
                    },
                    &BoundTexture::Incomplete,
                    &BoundTexture::Incomplete,
                )
                .blending
        };
        assert_eq!(
            classify(BlendFactor::One, BlendFactor::Zero),
            Blending::Opaque
        );
        assert_eq!(
            classify(BlendFactor::SrcAlpha, BlendFactor::OneMinusSrcAlpha),
            Blending::Alpha
        );
        assert_eq!(classify(BlendFactor::One, BlendFactor::One), Blending::Add);
        assert_eq!(
            classify(BlendFactor::DstColor, BlendFactor::Zero),
            Blending::Multiply
        );
        assert_eq!(
            classify(BlendFactor::DstColor, BlendFactor::OneMinusDstAlpha),
            Blending::DstColorInverseDstAlpha
        );
        assert_eq!(
            classify(BlendFactor::SrcColor, BlendFactor::One),
            Blending::General
        );
    }

    #[test]
    fn validate_batch_errors_verbatim() {
        let err = validate_batch(&batch(vec![0, 1], vec![vertex(0.0), vertex(1.0)])).unwrap_err();
        assert_eq!(err, "RangeError: Incomplete CPU primitive indices");
        let err =
            validate_batch(&batch(vec![0, 1, 7], vec![vertex(0.0), vertex(1.0)])).unwrap_err();
        assert_eq!(err, "RangeError: CPU vertex index is outside its array");
        let mut bad = vertex(0.0);
        bad.position.x = f32::NAN;
        let err =
            validate_batch(&batch(vec![0, 1, 2], vec![bad, vertex(1.0), vertex(2.0)])).unwrap_err();
        assert_eq!(err, "RangeError: CPU vertex attributes must be finite");
        let err = validate_batch(&DrawBatch {
            primitive: Rc::new(BatchPrimitive::Lines {
                line_width: Some(0.0),
            }),
            ..batch(vec![0, 1], vec![vertex(0.0), vertex(1.0)])
        })
        .unwrap_err();
        assert_eq!(err, "RangeError: CPU line width must be positive");
    }

    #[test]
    fn validate_batch_accepts_vertex_light() {
        validate_batch(&batch(
            vec![0, 1, 2],
            vec![vertex(0.0), vertex(1.0), vertex(2.0)],
        ))
        .expect("valid");
    }
}

mod slice_c {
    use super::*;
    use crate::cpu_lines::CpuVertex;
    use crate::cpu_rasterizer::{clip_polygon, project, ScreenVertex, CPU_OPAQUE_STATE};
    use crate::resources::{
        ImageLevel, ImageResourceOperation, RenderImage, RendererImageSource, TextureFilter,
        TextureSampling,
    };
    use crate::submissions::{
        BatchLighting, BatchPrimitive, BatchSpace, BatchTexturing, DrawBatch, RenderVertex,
        TextureBinding,
    };
    use quake_contracts::math::{Vec2, Vec3};
    use std::rc::Rc;

    fn cpu_vertex(x: f32, y: f32, z: f32) -> CpuVertex {
        CpuVertex {
            position: Vec4 { x, y, z, w: 1.0 },
            tex_coord: Vec2 { x: 0.0, y: 0.0 },
            color: Vec4 {
                x: 1.0,
                y: 1.0,
                z: 1.0,
                w: 1.0,
            },
            tex_coord2: Vec2 { x: 0.0, y: 0.0 },
            world_position: Vec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            world_normal: Vec3 {
                x: 0.0,
                y: 0.0,
                z: 1.0,
            },
        }
    }

    #[test]
    fn project_maps_ndc_to_window() {
        let viewport = Rect {
            x: 0.0,
            y: 0.0,
            width: 4.0,
            height: 4.0,
        };
        let left = project(&cpu_vertex(-1.0, 0.0, 0.0), viewport, 1.0, 256.0, 1.0);
        assert_eq!(left.x, 0.0);
        let right = project(&cpu_vertex(1.0, 0.0, 0.0), viewport, 1.0, 256.0, 1.0);
        assert_eq!(right.x, 4.0);
        let top = project(&cpu_vertex(0.0, 1.0, 0.0), viewport, 1.0, 256.0, 1.0);
        assert_eq!(top.y, 0.0);
        let bottom = project(&cpu_vertex(0.0, -1.0, 0.0), viewport, 1.0, 256.0, 1.0);
        assert_eq!(bottom.y, 4.0);
    }

    #[test]
    fn clip_polygon_inside_outside_and_straddle() {
        let inside = [
            cpu_vertex(0.0, 0.0, 0.0),
            cpu_vertex(0.5, 0.0, 0.0),
            cpu_vertex(0.0, 0.5, 0.0),
        ];
        assert_eq!(clip_polygon(&inside, None).len(), 3);
        let outside = [
            cpu_vertex(-3.0, 0.0, 0.0),
            cpu_vertex(-3.0, 1.0, 0.0),
            cpu_vertex(-3.0, 0.0, 1.0),
        ];
        assert!(clip_polygon(&outside, None).is_empty());
        let straddle = [
            cpu_vertex(-2.0, 0.0, 0.0),
            cpu_vertex(0.5, 0.0, 0.0),
            cpu_vertex(0.0, 0.5, 0.0),
        ];
        assert!(clip_polygon(&straddle, None).len() >= 4);
    }

    fn quad_batch() -> DrawBatch {
        let vertex = |x: f32, y: f32, u: f32, v: f32| RenderVertex {
            position: Vec4 {
                x,
                y,
                z: 0.0,
                w: 1.0,
            },
            tex_coord: Vec2 { x: u, y: v },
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
            space: BatchSpace::Clip,
            primitive: Rc::new(BatchPrimitive::Triangles),
            indices: vec![0, 1, 2, 0, 2, 3],
            texture: Rc::new(TextureBinding::BindImage {
                image: Rc::new(crate::submissions::RendererImage { ordinal: 7 }),
            }),
            state: CPU_OPAQUE_STATE,
            lighting: BatchLighting::Vertex,
            texturing: BatchTexturing::Single {
                vertices: vec![
                    vertex(-1.0, 1.0, 0.0, 0.0),
                    vertex(1.0, 1.0, 1.0, 0.0),
                    vertex(1.0, -1.0, 1.0, 1.0),
                    vertex(-1.0, -1.0, 0.0, 1.0),
                ],
            },
        }
    }

    #[test]
    fn draw_full_pipeline_red_quad() {
        let shared_owner = owner();
        let mut r = SoftwareRenderer::new(2, 2, shared_owner.clone(), 8, 8, 8).expect("construct");
        let image = Rc::new(crate::resources::RendererImage {
            owner: shared_owner,
            ordinal: 7,
            source: RendererImageSource::Generated { name: "red".into() },
            width: 1,
            height: 1,
        });
        r.apply_image_resource(&ImageResourceOperation::CreateImage {
            image: image.clone(),
            content: RenderImage::Rgba8 {
                levels: vec![ImageLevel {
                    width: 1,
                    height: 1,
                    pixels: vec![255, 0, 0, 255],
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
        })
        .expect("image");
        r.draw(&quad_batch()).expect("draw");
        // Oracle (Bun, quad.ts): all four words -16776961, depth 0.5.
        // The 155 red byte comes from the kernel's edge-repeat sampling
        // of the 1x1 texture; the pipeline reproduces it exactly.
        assert_eq!(r.framebuffer().color_words[0], -16776961);
        assert!(r.framebuffer().color_words.iter().all(|w| *w == -16776961));
        assert!(r.framebuffer().depth.iter().all(|d| *d == 0.5));
    }

    #[test]
    fn draw_empty_batch_is_noop() {
        let mut r = SoftwareRenderer::new(2, 2, owner(), 8, 8, 8).expect("construct");
        r.draw(&DrawBatch {
            indices: vec![],
            texture: Rc::new(TextureBinding::RetainCurrentTexture),
            ..quad_batch()
        })
        .expect("empty");
        assert!(r.framebuffer().color_words.iter().all(|w| *w == 0));
    }

    #[test]
    fn draw_line_matches_oracle() {
        let mut r = SoftwareRenderer::new(4, 4, owner(), 8, 8, 8).expect("construct");
        let vertex = |x: f32, y: f32| RenderVertex {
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
        };
        r.draw(&DrawBatch {
            primitive: Rc::new(BatchPrimitive::Lines {
                line_width: Some(1.0),
            }),
            indices: vec![0, 1],
            texture: Rc::new(TextureBinding::RetainCurrentTexture),
            texturing: BatchTexturing::Single {
                vertices: vec![vertex(-1.0, 0.0), vertex(1.0, 0.0)],
            },
            ..quad_batch()
        })
        .expect("line");
        // Oracle (Bun, line.ts): middle row white at depth 0.5.
        assert_eq!(
            r.framebuffer().color_words,
            vec![0, 0, 0, 0, 0, 0, 0, 0, -1, -1, -1, -1, 0, 0, 0, 0]
        );
        assert_eq!(
            r.framebuffer().depth,
            vec![1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 0.5, 0.5, 0.5, 0.5, 1.0, 1.0, 1.0, 1.0]
        );
    }
}

mod slice_d {
    use super::*;
    use crate::cpu_commands::{CpuBackend, CpuFrame, CpuPresenter, CpuRenderTarget};
    use crate::execution::{ExecutionCommand, ExecutionView, RenderViewState};
    use crate::resources::{
        ImageLevel, ImageResourceOperation, RenderImage, RendererImageSource, TextureFilter,
        TextureSampling,
    };
    use crate::submissions::{
        BatchLighting, BatchPrimitive, BatchSpace, BatchTexturing, DrawBatch, RenderOperation,
        RenderVertex, TextureBinding,
    };
    use std::cell::RefCell;
    use std::rc::Rc;

    struct CapturePresenter {
        words: Rc<RefCell<Vec<i32>>>,
        size: (u32, u32),
    }

    impl CpuPresenter for CapturePresenter {
        fn backend_name(&self) -> &str {
            "cpu"
        }

        fn drawable_size(&self) -> (u32, u32) {
            self.size
        }

        fn present(&mut self, pixels: &crate::cpu_fog::CpuFramebuffer) {
            *self.words.borrow_mut() = pixels.color_words.clone();
        }
    }

    fn image_op(owner: &Rc<RendererResourceOwner>) -> Rc<ImageResourceOperation> {
        Rc::new(ImageResourceOperation::CreateImage {
            image: Rc::new(crate::resources::RendererImage {
                owner: owner.clone(),
                ordinal: 7,
                source: RendererImageSource::Generated { name: "red".into() },
                width: 1,
                height: 1,
            }),
            content: RenderImage::Rgba8 {
                levels: vec![ImageLevel {
                    width: 1,
                    height: 1,
                    pixels: vec![255, 0, 0, 255],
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
        })
    }

    fn quad_batch() -> DrawBatch {
        let vertex = |x: f32, y: f32, u: f32, v: f32| RenderVertex {
            position: Vec4 {
                x,
                y,
                z: 0.0,
                w: 1.0,
            },
            tex_coord: quake_contracts::math::Vec2 { x: u, y: v },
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
            space: BatchSpace::Clip,
            primitive: Rc::new(BatchPrimitive::Triangles),
            indices: vec![0, 1, 2, 0, 2, 3],
            texture: Rc::new(TextureBinding::BindImage {
                image: Rc::new(crate::submissions::RendererImage { ordinal: 7 }),
            }),
            state: crate::cpu_rasterizer::CPU_OPAQUE_STATE,
            lighting: BatchLighting::Vertex,
            texturing: BatchTexturing::Single {
                vertices: vec![
                    vertex(-1.0, 1.0, 0.0, 0.0),
                    vertex(1.0, 1.0, 1.0, 0.0),
                    vertex(1.0, -1.0, 1.0, 1.0),
                    vertex(-1.0, -1.0, 0.0, 1.0),
                ],
            },
        }
    }

    #[test]
    fn render_target_executes_through_software_backend() {
        let shared = owner();
        let backend = SoftwareRenderer::new(2, 2, shared.clone(), 8, 8, 8).expect("construct");
        let words = Rc::new(RefCell::new(Vec::new()));
        let presenter = CapturePresenter {
            words: words.clone(),
            size: (2, 2),
        };
        let mut target =
            CpuRenderTarget::new(Box::new(backend), Some(Box::new(presenter))).expect("target");
        let frame = CpuFrame {
            owner: shared.clone(),
            commands: vec![
                ExecutionCommand::ImageResource {
                    operation: image_op(&shared),
                },
                ExecutionCommand::View {
                    view: ExecutionView {
                        state: RenderViewState {
                            viewport: Rect {
                                x: 0.0,
                                y: 0.0,
                                width: 2.0,
                                height: 2.0,
                            },
                            clear_depth: None,
                            clear_color: None,
                            clear_stencil: false,
                            clip_plane: None,
                            view_projection: None,
                        },
                        before_view: vec![],
                        operations: vec![RenderOperation::Draw {
                            batches: vec![quad_batch()],
                        }],
                    },
                },
                ExecutionCommand::SwapBuffers { captures: vec![] },
            ],
        };
        target.execute(&frame).expect("execute");
        assert_eq!(*words.borrow(), vec![-16776961; 4]);
        target.close();
    }

    #[test]
    fn draw_immediate_retained_state_ops() {
        let mut r = SoftwareRenderer::new(2, 2, owner(), 8, 8, 8).expect("construct");
        r.draw_immediate(&RenderOperation::DepthRange { range: [0.1, 0.9] })
            .expect("range");
        assert_eq!(r.retained_state().depth_range, [0.1, 0.9]);
        r.draw_immediate(&RenderOperation::Cull {
            cull: crate::submissions::CullMode::Back,
        })
        .expect("cull");
        assert_eq!(r.retained_state().cull, crate::submissions::CullMode::Back);
        r.draw_immediate(&RenderOperation::PolygonOffset {
            value: Some((1.0, 2.0)),
        })
        .expect("offset");
        assert_eq!(r.retained_state().polygon_offset, Some((1.0, 2.0)));
        r.draw_immediate(&RenderOperation::DisablePortalClip)
            .expect("clip");
        assert!(!r.portal_view());
    }

    #[test]
    fn sky_side_rejects_odd_strips_verbatim() {
        let mut r = SoftwareRenderer::new(2, 2, owner(), 8, 8, 8).expect("construct");
        let err = r
            .draw_immediate(&RenderOperation::SkySide {
                image: crate::submissions::RendererImage { ordinal: 7 },
                color: Vec4 {
                    x: 1.0,
                    y: 1.0,
                    z: 1.0,
                    w: 1.0,
                },
                strips: vec![vec![]],
            })
            .unwrap_err();
        assert_eq!(
            err,
            "RangeError: CPU sky strips require paired row vertices"
        );
    }

    #[test]
    fn shadow_below_stencil_bits_is_noop() {
        let mut r = SoftwareRenderer::new(2, 2, owner(), 8, 2, 8).expect("construct");
        r.draw_immediate(&RenderOperation::ShadowVolume(
            crate::submissions::ShadowVolume {
                positions: vec![],
                indices: vec![],
                mirror: false,
                white_image: crate::submissions::RendererImage { ordinal: 7 },
            },
        ))
        .expect("noop");
        assert!(!r.stencil_enabled_for_test());
    }
}

mod slice_c_row_bands {
    use crate::cpu_rasterizer::SoftwareRenderer;
    use crate::triangle_kernel::{Framebuffer, Sample, TriangleSetup};

    fn row_setup() -> TriangleSetup {
        TriangleSetup {
            fog_depth_scale: 1.0,
            fog: None,
            luminance_alpha: false,
            lighting: crate::cpu_lighting::CpuTriangleLighting {
                parameters: crate::submissions::BatchLighting::Vertex,
                depth: None,
                positions: [quake_contracts::math::Vec3::default(); 3],
                normals: [quake_contracts::math::Vec3::default(); 3],
            },
            min_x: 0,
            max_x: 2,
            min_y: 0,
            max_y: 2,
            inverse_area: 1.0,
            depth_near: 0.0,
            depth_far: 1.0,
            edge_ax: -0.5,
            edge_ay: -0.5,
            edge_ac: 1.0,
            edge_bx: 0.5,
            edge_by: 0.0,
            edge_bc: 0.0,
            edge_cx: 0.0,
            edge_cy: 0.5,
            edge_cc: 0.0,
            attribute_ax: -0.5,
            attribute_ay: -0.5,
            attribute_ac: 1.0,
            attribute_bx: 0.5,
            attribute_by: 0.0,
            attribute_bc: 0.0,
            attribute_cx: 0.0,
            attribute_cy: 0.5,
            attribute_cc: 0.0,
            az: 0.0,
            bz: 0.0,
            cz: 0.0,
            polygon_depth_offset: 0.0,
            plane_depth: 0.75,
            aiw: 1.0,
            biw: 1.0,
            ciw: 1.0,
            au: 1.0,
            bu: 0.0,
            cu: 0.0,
            av: 0.0,
            bv: 0.0,
            cv: 0.0,
            au2: 0.0,
            bu2: 0.0,
            cu2: 0.0,
            av2: 0.0,
            bv2: 0.0,
            cv2: 0.0,
            ar: 1.0,
            br: 1.0,
            cr: 1.0,
            ag: 1.0,
            bg: 1.0,
            cg: 1.0,
            ab: 1.0,
            bb: 1.0,
            cb: 1.0,
            aa: 1.0,
            ba: 1.0,
            ca: 1.0,
            edge_a_inclusive: true,
            edge_b_inclusive: true,
            edge_c_inclusive: true,
            white: false,
            depth_write: true,
            stencil_enabled: false,
            color_write: true,
            texture_consumed: true,
            primary_alpha: true,
            secondary_alpha: false,
            constant_depth: true,
            width: 3,
            height: 3,
            blend_source: crate::submissions::BlendFactor::SrcAlpha,
            blend_destination: crate::submissions::BlendFactor::OneMinusSrcAlpha,
            alpha_bits: 8,
            blending: crate::triangle_kernel::Blending::Opaque,
            depth_test: crate::submissions::DepthTest::LessEqual,
            alpha_test: crate::submissions::AlphaTest::None,
            secondary_environment: None,
            texture: crate::triangle_kernel::BoundTexture::Constant(
                crate::triangle_kernel::ConstantTexture {
                    internal_format: crate::triangle_kernel::ImageInternalFormat::Rgba8,
                    sample: Sample {
                        r: 0.5,
                        g: 0.25,
                        b: 0.125,
                        a: 1.0,
                    },
                },
            ),
            secondary_texture: crate::triangle_kernel::BoundTexture::Incomplete,
            derivative: crate::triangle_kernel::TexturePlaneDerivative {
                u_anchor: 0.0,
                v_anchor: 0.0,
                u_dx: 0.0,
                v_dx: 0.0,
                q_dx: 0.0,
                u_dy: 0.0,
                v_dy: 0.0,
                q_dy: 0.0,
            },
            secondary_derivative: crate::triangle_kernel::TexturePlaneDerivative {
                u_anchor: 0.0,
                v_anchor: 0.0,
                u_dx: 0.0,
                v_dx: 0.0,
                q_dx: 0.0,
                u_dy: 0.0,
                v_dy: 0.0,
                q_dy: 0.0,
            },
            stencil_function: crate::triangle_kernel::StencilFunction::Always,
            stencil_compare_mask: 0,
            stencil_write_mask: 0,
            stencil_maximum: 0,
            stencil_depth_fail: crate::triangle_kernel::StencilOperation::Keep,
            stencil_depth_pass: crate::triangle_kernel::StencilOperation::Keep,
        }
    }

    // Oracle: row-worker.ts (`Math.ceil(height / bandRows)` with
    // `bandRows = Math.max(1, ...)`).
    #[test]
    fn band_count_matches_ts() {
        assert_eq!(SoftwareRenderer::row_band_count(5, 2), 3);
        assert_eq!(SoftwareRenderer::row_band_count(4, 2), 2);
        assert_eq!(SoftwareRenderer::row_band_count(3, 10), 1);
        assert_eq!(SoftwareRenderer::row_band_count(1, 0), 1);
    }

    // Oracle: triangle-kernel.ts `opaque_rows_match_oracle` full-range
    // run vs row-worker.ts banded dispatch (bands 0..1, 2..2 over a
    // 3-row frame); disjoint bands must reproduce serial pixels/depth.
    #[test]
    fn banded_rows_match_serial() {
        let mut serial_setup = row_setup();
        let mut serial_frame = Framebuffer::new(3, 3, 1.0);
        let mut serial_sampled = Sample {
            r: 0.0,
            g: 0.0,
            b: 0.0,
            a: 0.0,
        };
        crate::triangle_kernel::run_triangle_rows(
            &mut serial_setup,
            &mut serial_frame,
            &mut serial_sampled,
            None,
            None,
        )
        .expect("serial");
        let mut banded_setups = vec![row_setup()];
        let mut banded_frame = Framebuffer::new(3, 3, 1.0);
        let mut banded_sampled = Sample {
            r: 0.0,
            g: 0.0,
            b: 0.0,
            a: 0.0,
        };
        SoftwareRenderer::run_row_bands(
            &mut banded_setups,
            &mut banded_frame,
            &mut banded_sampled,
            3,
            2,
        )
        .expect("banded");
        assert_eq!(banded_frame.color_words, serial_frame.color_words);
        assert_eq!(banded_frame.depth, serial_frame.depth);
        assert_eq!(
            banded_frame.color_words,
            vec![-14663552, -14663552, 0, -14663552, 0, 0, 0, 0, 0]
        );
    }
}
