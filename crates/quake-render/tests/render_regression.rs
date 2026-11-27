// SPDX-License-Identifier: GPL-2.0-or-later
//! Regression and pipeline tests for CPU software rendering and OpenGL command emission.

use std::rc::Rc;

use quake_contracts::identity::create_identity_owner;
use quake_contracts::math::{Vec2, Vec4};
use quake_render::cpu_rasterizer::SoftwareRenderer;
use quake_render::execution::{RenderViewState, RendererBackend};
use quake_render::gl::GlCommand;
use quake_render::gl_renderer::{GlCapabilities, GlRenderer};
use quake_render::resources::{
    rgba_image, ImageLevel, MediaClock, RendererResourceOwner, SceneImageRegistry, TextureFilter,
    TextureSampling,
};
use quake_render::submissions::{
    AlphaTest, BatchLighting, BatchPrimitive, BatchSpace, BatchTexturing, BlendFactor, CullMode,
    DepthTest, DrawBatch, Rect, RenderState, RenderVertex, RendererImage, TextureBinding,
};

fn test_owner() -> Rc<RendererResourceOwner> {
    Rc::new(RendererResourceOwner {
        session: create_identity_owner("render-test").session().clone(),
        generation: 0,
    })
}

fn white_texture(images: &Rc<SceneImageRegistry>) -> RendererImage {
    let img = images
        .register(
            "*white",
            rgba_image(ImageLevel {
                width: 1,
                height: 1,
                pixels: vec![255, 255, 255, 255],
            }),
            TextureSampling {
                filter: TextureFilter::Nearest,
                wrap_repeat: false,
            },
            None,
        )
        .expect("register white");
    RendererImage {
        ordinal: img.ordinal as u32,
    }
}

fn clip_quad_batch(
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    color: Vec4,
    image: RendererImage,
    blend: (BlendFactor, BlendFactor),
) -> DrawBatch {
    let verts = vec![
        RenderVertex {
            position: Vec4 {
                x: x0,
                y: y0,
                z: 0.0,
                w: 1.0,
            },
            tex_coord: Vec2 { x: 0.0, y: 0.0 },
            color,
        },
        RenderVertex {
            position: Vec4 {
                x: x1,
                y: y0,
                z: 0.0,
                w: 1.0,
            },
            tex_coord: Vec2 { x: 1.0, y: 0.0 },
            color,
        },
        RenderVertex {
            position: Vec4 {
                x: x1,
                y: y1,
                z: 0.0,
                w: 1.0,
            },
            tex_coord: Vec2 { x: 1.0, y: 1.0 },
            color,
        },
        RenderVertex {
            position: Vec4 {
                x: x0,
                y: y1,
                z: 0.0,
                w: 1.0,
            },
            tex_coord: Vec2 { x: 0.0, y: 1.0 },
            color,
        },
    ];
    DrawBatch {
        fog: None,
        texture_effect: None,
        space: BatchSpace::Clip,
        primitive: Rc::new(BatchPrimitive::Triangles),
        indices: vec![0, 1, 2, 0, 2, 3],
        texture: Rc::new(TextureBinding::BindImage {
            image: Rc::new(image),
        }),
        state: RenderState {
            blend_source: blend.0,
            blend_destination: blend.1,
            depth_test: DepthTest::Always,
            depth_write: false,
            alpha_test: AlphaTest::None,
            cull: CullMode::None,
            depth_range: [0.0, 1.0],
            polygon_offset: None,
        },
        lighting: BatchLighting::Vertex,
        texturing: BatchTexturing::Single { vertices: verts },
    }
}

/// Regression test for the Phase 1 polygon-seam crack bug in `cpu_rasterizer.rs`.
/// A fullscreen quad split into two triangles (and a 2x2 grid of quads with fractional
/// NDC edges) must cover EVERY pixel without leaving a single 1-pixel clear-color seam.
#[test]
fn cpu_rasterizer_has_zero_polygon_seam_cracks() {
    let owner = test_owner();
    let images = SceneImageRegistry::new(owner.clone(), MediaClock::system());
    let white = white_texture(&images);

    let (w, h) = (64usize, 64usize);
    let mut cpu = SoftwareRenderer::new(w, h, owner, 8, 8, 8).expect("cpu renderer");
    for op in images.drain_operations().expect("drain") {
        cpu.apply_image_resource(&op).expect("upload");
    }

    let view = RenderViewState {
        viewport: Rect {
            x: 0.0,
            y: 0.0,
            width: w as f64,
            height: h as f64,
        },
        clear_depth: Some(1.0),
        clear_color: Some(Vec4 {
            x: 0.0,
            y: 0.0,
            z: 1.0,
            w: 1.0,
        }),
        clear_stencil: false,
        clip_plane: None,
        view_projection: None,
    };
    cpu.begin_view(&view).expect("begin_view");

    // 2x2 grid of quads meeting at fractional NDC seam (-0.13, +0.27) so both
    // horizontal, vertical, and diagonal shared triangle edges are stress-tested.
    let sx = -0.13f32;
    let sy = 0.27f32;
    let red = Vec4 {
        x: 1.0,
        y: 0.0,
        z: 0.0,
        w: 1.0,
    };
    for (x0, y0, x1, y1) in [
        (-1.0, -1.0, sx, sy),
        (sx, -1.0, 1.0, sy),
        (-1.0, sy, sx, 1.0),
        (sx, sy, 1.0, 1.0),
    ] {
        let batch = clip_quad_batch(
            x0,
            y0,
            x1,
            y1,
            red,
            white,
            (BlendFactor::One, BlendFactor::Zero),
        );
        cpu.draw(&batch).expect("draw quad");
    }
    cpu.finish().expect("finish");

    let pixels = cpu.pixels();
    let mut seam_cracks = 0usize;
    for chunk in pixels.as_chunks::<4>().0 {
        if chunk[0] < 250 || chunk[2] > 5 {
            seam_cracks += 1;
        }
    }
    assert_eq!(
        seam_cracks, 0,
        "found {seam_cracks} uncovered seam pixels across shared polygon edges"
    );
}

#[test]
fn cpu_rasterizer_gamma_brightens_midtones_and_validates_bounds() {
    let owner = test_owner();

    let render_midtone = |gamma: f64| -> u8 {
        let mut cpu = SoftwareRenderer::new(16, 16, owner.clone(), 8, 8, 8).expect("cpu");
        let local_images = SceneImageRegistry::new(owner.clone(), MediaClock::system());
        let local_white = white_texture(&local_images);
        for op in local_images.drain_operations().expect("drain") {
            cpu.apply_image_resource(&op).expect("upload");
        }
        cpu.set_output_gamma(gamma).expect("gamma");
        let view = RenderViewState {
            viewport: Rect {
                x: 0.0,
                y: 0.0,
                width: 16.0,
                height: 16.0,
            },
            clear_depth: Some(1.0),
            clear_color: Some(Vec4 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
                w: 1.0,
            }),
            clear_stencil: false,
            clip_plane: None,
            view_projection: None,
        };
        cpu.begin_view(&view).expect("begin");
        let mid = Vec4 {
            x: 0.5,
            y: 0.5,
            z: 0.5,
            w: 1.0,
        };
        let batch = clip_quad_batch(
            -1.0,
            -1.0,
            1.0,
            1.0,
            mid,
            local_white,
            (BlendFactor::One, BlendFactor::Zero),
        );
        cpu.draw(&batch).expect("draw");
        cpu.finish().expect("finish");
        cpu.pixels()[0]
    };

    let g1 = render_midtone(1.0);
    let g2 = render_midtone(2.0);
    assert!(
        g2 > g1 + 30,
        "gamma 2.0 ({g2}) should be significantly brighter than gamma 1.0 ({g1})"
    );
}

#[test]
fn gl_renderer_emits_expected_command_stream() {
    let owner = test_owner();
    let images = SceneImageRegistry::new(owner.clone(), MediaClock::system());
    let white = white_texture(&images);

    let mut gl = GlRenderer::new(owner, 320, 200, GlCapabilities::recording()).expect("gl");
    gl.clear_commands();
    for op in images.drain_operations().expect("drain") {
        gl.apply_image_resource(&op);
    }
    let view = RenderViewState {
        viewport: Rect {
            x: 0.0,
            y: 0.0,
            width: 320.0,
            height: 200.0,
        },
        clear_depth: Some(1.0),
        clear_color: Some(Vec4 {
            x: 0.1,
            y: 0.2,
            z: 0.3,
            w: 1.0,
        }),
        clear_stencil: true,
        clip_plane: None,
        view_projection: None,
    };
    gl.begin_view(&view);
    let batch = clip_quad_batch(
        -0.5,
        -0.5,
        0.5,
        0.5,
        Vec4 {
            x: 1.0,
            y: 1.0,
            z: 1.0,
            w: 1.0,
        },
        white,
        (BlendFactor::SrcAlpha, BlendFactor::OneMinusSrcAlpha),
    );
    gl.draw_batch(&batch).expect("gl draw_batch");
    gl.finish();
    gl.present();

    let cmds = gl.commands();
    assert!(
        cmds.iter()
            .any(|c| matches!(c, GlCommand::TexImage2d { .. })),
        "expected TexImage2d upload"
    );
    assert!(
        cmds.iter().any(|c| matches!(
            c,
            GlCommand::Viewport {
                width: 320,
                height: 200,
                ..
            }
        )),
        "expected Viewport(320, 200)"
    );
    assert!(
        cmds.iter()
            .any(|c| matches!(c, GlCommand::DrawElements { count: 6, .. })),
        "expected DrawElements(6)"
    );
    assert!(
        cmds.iter().any(|c| matches!(c, GlCommand::Finish)),
        "expected Finish"
    );
}

struct EmptyAssetReader;

impl quake_render::textures::SceneAssetReader for EmptyAssetReader {
    fn read(&self, _path: &str) -> Result<Option<quake_render::textures::SceneAsset>, String> {
        Ok(None)
    }

    fn list(&self, _prefix: &str) -> Vec<String> {
        Vec::new()
    }
}

fn empty_texture_loader(
    owner: Rc<RendererResourceOwner>,
) -> Rc<quake_render::textures::SceneTextureLoader> {
    let images = SceneImageRegistry::new(owner, MediaClock::system());
    let reader: Rc<std::cell::RefCell<dyn quake_render::textures::SceneAssetReader>> =
        Rc::new(std::cell::RefCell::new(EmptyAssetReader));
    Rc::new(quake_render::textures::SceneTextureLoader::new(
        images, reader, None, None, None, false,
    ))
}

/// Regression test: Q3 planar and triangle-mesh BSP surfaces must apply the
/// `<< 2` overbright shift with hue-preserving normalization (matching
/// `tr_bsp.c` `R_ColorShiftLightingBytes`), not just patch surfaces.
#[test]
fn q3_planar_and_triangle_vertex_colors_apply_overbright_shift() {
    use quake_contracts::math::Vec3;
    use quake_contracts::scene::{
        IndexRange, Q3BspLightmap, Q3BspShader, Q3BspSurfaceFull, Q3BspSurfaceKind,
        Q3BspVertexFull, Q3WorldGeometryFull,
    };
    use quake_render::scene_world::WorldScene;

    let make_vert = |x: f32, y: f32, color: Vec4| Q3BspVertexFull {
        position: Vec3 { x, y, z: 0.0 },
        tex_coord: Vec2 { x: 0.0, y: 0.0 },
        lightmap_coord: Vec2 { x: 0.0, y: 0.0 },
        normal: Vec3 {
            x: 0.0,
            y: 0.0,
            z: 1.0,
        },
        color,
    };

    let geom = Q3WorldGeometryFull {
        entities: String::new(),
        shaders: vec![Q3BspShader {
            name: "textures/test/wall".to_string(),
            surface_flags: 0,
            content_flags: 0,
        }],
        planes: Vec::new(),
        nodes: Vec::new(),
        leaves: Vec::new(),
        leaf_surfaces: Vec::new(),
        leaf_brushes: Vec::new(),
        models: Vec::new(),
        brushes: Vec::new(),
        brush_sides: Vec::new(),
        vertices: vec![
            // Planar surface vertices
            make_vert(
                0.0,
                0.0,
                Vec4 {
                    x: 40.0,
                    y: 20.0,
                    z: 10.0,
                    w: 255.0,
                },
            ),
            make_vert(
                64.0,
                0.0,
                Vec4 {
                    x: 100.0,
                    y: 50.0,
                    z: 25.0,
                    w: 200.0,
                },
            ),
            make_vert(
                0.0,
                64.0,
                Vec4 {
                    x: 32.0,
                    y: 32.0,
                    z: 32.0,
                    w: 255.0,
                },
            ),
            // Triangles surface vertices
            make_vert(
                0.0,
                0.0,
                Vec4 {
                    x: 50.0,
                    y: 25.0,
                    z: 0.0,
                    w: 180.0,
                },
            ),
            make_vert(
                32.0,
                0.0,
                Vec4 {
                    x: 50.0,
                    y: 25.0,
                    z: 0.0,
                    w: 180.0,
                },
            ),
            make_vert(
                0.0,
                32.0,
                Vec4 {
                    x: 50.0,
                    y: 25.0,
                    z: 0.0,
                    w: 180.0,
                },
            ),
        ],
        indices: vec![0, 1, 2, 0, 1, 2],
        fogs: Vec::new(),
        surfaces: vec![
            Q3BspSurfaceFull {
                shader: 0,
                fog: -1,
                vertices: IndexRange { first: 0, count: 3 },
                indices: IndexRange { first: 0, count: 3 },
                lightmap: Q3BspLightmap {
                    image: -3,
                    origin: Vec3::default(),
                    vectors: [Vec3::default(); 3],
                    x: 0,
                    y: 0,
                    width: 0,
                    height: 0,
                },
                kind: Q3BspSurfaceKind::Planar,
                width: 0,
                height: 0,
            },
            Q3BspSurfaceFull {
                shader: 0,
                fog: -1,
                vertices: IndexRange { first: 3, count: 3 },
                indices: IndexRange { first: 3, count: 3 },
                lightmap: Q3BspLightmap {
                    image: -3,
                    origin: Vec3::default(),
                    vectors: [Vec3::default(); 3],
                    x: 0,
                    y: 0,
                    width: 0,
                    height: 0,
                },
                kind: Q3BspSurfaceKind::Triangles,
                width: 0,
                height: 0,
            },
        ],
        lightmaps: Vec::new(),
        light_grid: Vec::new(),
        visibility: None,
    };

    let scene = WorldScene::from_decoded_q3(&geom);
    let planar = &scene.surfaces()[0].geometry.vertices;
    assert_eq!(planar[0].color.x, 160.0);
    assert_eq!(planar[0].color.y, 80.0);
    assert_eq!(planar[0].color.z, 40.0);
    assert_eq!(planar[0].color.w, 255.0);

    // Hue-preserving normalization when shifted value exceeds 255: (400, 200, 100) * 255 / 400
    assert_eq!(planar[1].color.x, 255.0);
    assert_eq!(planar[1].color.y, 127.0);
    assert_eq!(planar[1].color.z, 63.0);
    assert_eq!(planar[1].color.w, 200.0);

    let tris = &scene.surfaces()[1].geometry.vertices;
    assert_eq!(tris[0].color.x, 200.0);
    assert_eq!(tris[0].color.y, 100.0);
    assert_eq!(tris[0].color.z, 0.0);
    assert_eq!(tris[0].color.w, 180.0);
}

/// Regression test: Q3 shader runtime guards for `ExplicitKind::Defaulted`,
/// `alphaGen portal 0`, `WaveKind::Noise` in `alphaGen wave` & `tcMod stretch`,
/// `rgbGen lightingDiffuse` without entity lighting, and `autoSprite2` short indices.
#[test]
fn q3_shader_runtime_panic_guards_never_panic() {
    use quake_render::materials::color::{evaluate_stage_color, StageColorContext};
    use quake_render::materials::deform::{deform_geometry, Axis, DeformView, RendererNoise};
    use quake_render::materials::evaluate::{prepare_material_batches, MaterialDrawContext};
    use quake_render::materials::geometry::{
        MaterialDeformState, MaterialGeometry, MaterialVertex,
    };
    use quake_render::materials::material::{
        evaluate_tex_coords, AlphaGenerator, ColorGenerator, ExplicitKind, RegisteredShaderStage,
        ShaderMap, ShaderStage, TexCoordContext, TexCoordGenerator, TexCoordModifier,
        VertexDeformation, WaveKind, Waveform,
    };
    use quake_render::shader_registry::{SceneShaderBinding, SceneShaderRegistry};
    use quake_render::vmath::{Vec2f64, Vec3f64, Vec4f64};

    // 1. ExplicitKind::Defaulted (missing stage image) falls back cleanly without panicking.
    let loader = empty_texture_loader(test_owner());
    let mut registry = SceneShaderRegistry::new(loader);
    registry.add_script(
        r#"
        textures/test/missing_stage
        {
            {
                map textures/does_not_exist/missing.tga
            }
        }
        textures/common/nodraw_test
        {
            surfaceparm nodraw
        }
        "#,
    );
    let reg = registry
        .register(
            "textures/test/missing_stage",
            &SceneShaderBinding::Unlit {
                lightmap_index: -1,
                mipmap: true,
            },
        )
        .expect("register missing stage shader");
    let compiled = registry
        .compiled_material(reg.registration.id)
        .expect("compiled fallback");
    assert_eq!(compiled.registered.kind, ExplicitKind::Defaulted);
    assert!(
        compiled
            .registered
            .stages
            .iter()
            .all(|s| !matches!(s, RegisteredShaderStage::Missing)),
        "defaulted shader must never pass Missing/Unbound stages into finish_shader"
    );

    let noise = RendererNoise::new();
    let unit_vert = MaterialVertex {
        position: Vec3f64 {
            x: 10.0,
            y: 20.0,
            z: 30.0,
        },
        normal: Vec3f64 {
            x: 0.0,
            y: 0.0,
            z: 1.0,
        },
        tex_coord: Vec2f64 { x: 0.5, y: 0.5 },
        lightmap_coord: Vec2f64 { x: 0.5, y: 0.5 },
        color: Vec4f64 {
            x: 255.0,
            y: 255.0,
            z: 255.0,
            w: 255.0,
        },
    };
    let tri_geom = MaterialGeometry {
        vertices: vec![unit_vert.clone(), unit_vert.clone(), unit_vert.clone()],
        indices: vec![0, 1, 2],
    };
    let project = |p: Vec3f64| Vec4f64 {
        x: p.x,
        y: p.y,
        z: p.z,
        w: 1.0,
    };
    let draw_ctx = MaterialDrawContext {
        time: 1.25,
        time_offset: 0.0,
        refdef_time: 1250.0,
        shader_tex_coord: Vec2f64::default(),
        deform_view: DeformView {
            axis: Axis {
                forward: Vec3f64 {
                    x: 1.0,
                    y: 0.0,
                    z: 0.0,
                },
                left: Vec3f64 {
                    x: 0.0,
                    y: 1.0,
                    z: 0.0,
                },
                up: Vec3f64 {
                    x: 0.0,
                    y: 0.0,
                    z: 1.0,
                },
            },
            mirror: false,
            entity_axis: None,
            non_normalized_axis: None,
        },
        projection_shadow: None,
        render_text: Vec::new(),
        noise: &noise,
        identity_light: 1.0,
        entity_rgba: Vec4f64 {
            x: 255.0,
            y: 255.0,
            z: 255.0,
            w: 255.0,
        },
        lighting: None,
        view_origin: Vec3f64::default(),
        local_view_origin: Vec3f64::default(),
        dynamic_lights: None,
        dynamic_light_batches: None,
        model_lighting: None,
        lightmap_lighting: None,
        depth_range: [0.0, 1.0],
        polygon_offset: None,
        q1_fog: None,
        fog: None,
        project: &project,
    };
    let batches = prepare_material_batches(&compiled, &tri_geom, &draw_ctx);
    assert!(
        !batches.is_empty(),
        "defaulted fallback should emit a draw batch"
    );

    let nodraw_reg = registry
        .register(
            "textures/common/nodraw_test",
            &SceneShaderBinding::Unlit {
                lightmap_index: -1,
                mipmap: true,
            },
        )
        .expect("register nodraw");
    let nodraw_compiled = registry
        .compiled_material(nodraw_reg.registration.id)
        .expect("compiled nodraw");
    let nodraw_batches = prepare_material_batches(&nodraw_compiled, &tri_geom, &draw_ctx);
    assert!(nodraw_batches.is_empty());

    // 2. alphaGen portal with range <= 0.0 returns alpha = 1.0 cleanly.
    let base_stage = ShaderStage {
        map: ShaderMap::WhiteImage,
        blend: (BlendFactor::One, BlendFactor::Zero),
        depth_func: DepthTest::LessEqual,
        depth_write: true,
        alpha_func: AlphaTest::None,
        rgb_gen: ColorGenerator::Identity,
        alpha_gen: AlphaGenerator::Portal { range: 0.0 },
        tc_gen: TexCoordGenerator::Texture,
        tc_mods: Vec::new(),
        detail: false,
    };
    let color_ctx = StageColorContext {
        time: 1.5,
        identity_light: 1.0,
        entity_rgba: Vec4f64 {
            x: 255.0,
            y: 255.0,
            z: 255.0,
            w: 255.0,
        },
        lighting: None,
        view_origin: Vec3f64::default(),
        local_view_origin: Vec3f64::default(),
        noise: &noise,
        previous_color: Vec4f64 {
            x: 1.0,
            y: 1.0,
            z: 1.0,
            w: 1.0,
        },
    };
    let portal_col =
        evaluate_stage_color(&base_stage, &unit_vert, &color_ctx, false, None).expect("portal(0)");
    assert_eq!(portal_col.w, 1.0);

    // 3. WaveKind::Noise in alphaGen wave & tcMod stretch never panics.
    let noise_wave = Waveform {
        kind: WaveKind::Noise,
        base: 0.5,
        amplitude: 0.25,
        phase: 0.1,
        frequency: 2.0,
    };
    let noise_alpha_stage = ShaderStage {
        alpha_gen: AlphaGenerator::Wave { wave: noise_wave },
        ..base_stage.clone()
    };
    let noise_alpha = evaluate_stage_color(&noise_alpha_stage, &unit_vert, &color_ctx, false, None)
        .expect("alphaGen wave noise");
    assert!(noise_alpha.w.is_finite() && (0.0..=1.0).contains(&noise_alpha.w));

    let noise_stretch_stage = ShaderStage {
        tc_mods: vec![TexCoordModifier::Stretch { wave: noise_wave }],
        ..base_stage.clone()
    };
    let uv = evaluate_tex_coords(
        &noise_stretch_stage,
        Vec2f64 { x: 0.25, y: 0.75 },
        unit_vert.position,
        unit_vert.normal,
        1.5,
        &TexCoordContext::default(),
    )
    .expect("tcMod stretch noise");
    assert!(uv.x.is_finite() && uv.y.is_finite());

    // 4. rgbGen lightingDiffuse with lighting: None falls back cleanly to identity white.
    let diffuse_stage = ShaderStage {
        rgb_gen: ColorGenerator::LightingDiffuse,
        alpha_gen: AlphaGenerator::Identity,
        ..base_stage
    };
    let diffuse_col = evaluate_stage_color(&diffuse_stage, &unit_vert, &color_ctx, false, None)
        .expect("lightingDiffuse(None)");
    assert_eq!(diffuse_col.x, 1.0);
    assert_eq!(diffuse_col.y, 1.0);
    assert_eq!(diffuse_col.z, 1.0);
    assert_eq!(diffuse_col.w, 1.0);

    // 5. autoSprite2 bounds-checks short mesh.indices without panicking.
    let quad_short_indices = MaterialGeometry {
        vertices: vec![
            unit_vert.clone(),
            MaterialVertex {
                position: Vec3f64 {
                    x: 20.0,
                    y: 20.0,
                    z: 30.0,
                },
                ..unit_vert.clone()
            },
            MaterialVertex {
                position: Vec3f64 {
                    x: 20.0,
                    y: 40.0,
                    z: 30.0,
                },
                ..unit_vert.clone()
            },
            MaterialVertex {
                position: Vec3f64 {
                    x: 10.0,
                    y: 40.0,
                    z: 30.0,
                },
                ..unit_vert
            },
        ],
        indices: vec![0, 1, 2],
    };
    let mut deform_state = MaterialDeformState::new(quad_short_indices, 1.0, Vec::new(), None);
    let deformed = deform_geometry(
        &mut deform_state,
        &[VertexDeformation::AutoSprite2],
        &draw_ctx.deform_view,
        1.0,
        &noise,
        None,
    )
    .expect("autoSprite2 short indices");
    assert_eq!(deformed.vertices.len(), 4);
}

/// Regression test: Q1 BSPX `DECOUPLED_LM` combined with RGB8 (`.lit` / `RGBLIGHTING`)
/// must multiply the sample offset by 3 to obtain the byte offset into the RGB lightmap lump.
#[test]
fn q1_decoupled_lightmap_rgb8_multiplies_offset_by_three() {
    use quake_contracts::math::{Bounds, Plane, Vec3};
    use quake_contracts::scene::{
        BspEdge, BspFace, BspLighting, BspPlane, DecodedWorld, DecoupledLightmap, IndexRange,
        Q1MipTexture, Q1TextureInfoFull, Q1WorldFormat, Q1WorldGeometryFull, Q1WorldModelFull,
        TextureProjection,
    };
    use quake_render::materials::lighting::build_q1_lightmap;
    use quake_render::scene_world::{WorldScene, WorldSurfaceKind};
    use quake_render::shader_registry::SceneShaderRegistry;

    // Sample offset 4 -> byte offset 12 (for RGB8). Put distinct sentinel colors at
    // byte offset 4 (blue) vs byte offset 12 (bright red) so any unmultiplied offset bug fails immediately!
    let mut samples = vec![0u8; 32];
    // Wrong (unmultiplied) offset 4: blue (0, 0, 120)
    samples[4] = 0;
    samples[5] = 0;
    samples[6] = 120;
    // Correct (4 * 3 = 12) byte offset: bright red (120, 10, 0)
    samples[12] = 120;
    samples[13] = 10;
    samples[14] = 0;

    let geom = Q1WorldGeometryFull {
        format: Q1WorldFormat::Bsp29,
        entities: String::new(),
        planes: vec![BspPlane {
            plane: Plane {
                normal: Vec3 {
                    x: 0.0,
                    y: 0.0,
                    z: 1.0,
                },
                distance: 0.0,
            },
            plane_type: 2,
            signbits: 0,
        }],
        textures: vec![Some(Q1MipTexture::External {
            name: "wall".to_string(),
            width: 16,
            height: 16,
        })],
        vertices: vec![
            Vec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            Vec3 {
                x: 16.0,
                y: 0.0,
                z: 0.0,
            },
            Vec3 {
                x: 16.0,
                y: 16.0,
                z: 0.0,
            },
            Vec3 {
                x: 0.0,
                y: 16.0,
                z: 0.0,
            },
        ],
        visibility: Vec::new(),
        nodes: Vec::new(),
        texture_info: vec![Q1TextureInfoFull {
            projection: TextureProjection {
                s: Vec4 {
                    x: 1.0,
                    y: 0.0,
                    z: 0.0,
                    w: 0.0,
                },
                t: Vec4 {
                    x: 0.0,
                    y: 1.0,
                    z: 0.0,
                    w: 0.0,
                },
            },
            texture: 0,
            flags: 0,
        }],
        faces: vec![BspFace {
            plane: 0,
            back: false,
            edges: IndexRange { first: 0, count: 4 },
            texture_info: 0,
            styles: vec![0, 255, 255, 255],
            lighting_offset: Some(0),
        }],
        lighting: BspLighting::Rgb8 {
            samples,
            source: "lit".to_string(),
        },
        decoupled_lightmaps: Some(vec![DecoupledLightmap {
            width: 1,
            height: 1,
            lighting_offset: Some(4),
            axes: [
                Vec3 {
                    x: 1.0 / 16.0,
                    y: 0.0,
                    z: 0.0,
                },
                Vec3 {
                    x: 0.0,
                    y: 1.0 / 16.0,
                    z: 0.0,
                },
            ],
            offset: Vec2 { x: 0.0, y: 0.0 },
        }]),
        brush_list: None,
        extensions: Vec::new(),
        clipnodes: Vec::new(),
        leaves: Vec::new(),
        leaf_faces: Vec::new(),
        edges: vec![
            BspEdge { vertices: [0, 1] },
            BspEdge { vertices: [1, 2] },
            BspEdge { vertices: [2, 3] },
            BspEdge { vertices: [3, 0] },
        ],
        surface_edges: vec![0, 1, 2, 3],
        models: vec![Q1WorldModelFull {
            bounds: Bounds {
                min: Vec3 {
                    x: 0.0,
                    y: 0.0,
                    z: 0.0,
                },
                max: Vec3 {
                    x: 16.0,
                    y: 16.0,
                    z: 0.0,
                },
            },
            origin: Vec3::default(),
            headnodes: vec![0; 4],
            visible_leaves: 0,
            faces: IndexRange { first: 0, count: 1 },
        }],
    };

    let loader = empty_texture_loader(test_owner());
    let mut shaders = SceneShaderRegistry::new(loader.clone());
    let decoded = DecodedWorld::Q1(geom);
    let mut scene = WorldScene::from_decoded(&decoded);
    scene
        .bind_world_textures(&decoded, &loader, &mut shaders)
        .expect("bind Q1 textures");

    let WorldSurfaceKind::Legacy {
        lightmap: Some(def),
        ..
    } = &scene.surfaces()[0].kind
    else {
        panic!("expected Q1 legacy lightmap def");
    };
    assert_eq!(
        def.face.offset, 12,
        "DECOUPLED_LM sample offset 4 must become byte offset 12 for RGB8 lighting"
    );
    let built = build_q1_lightmap(&def.face, &[256.0], None, false, &[]);
    // RGB (120, 10, 0) * 256 >> 7 = (240, 20, 0)
    assert_eq!(built.image.pixels[0], 240);
    assert_eq!(built.image.pixels[1], 20);
    assert_eq!(built.image.pixels[2], 0);
}

/// Regression test: Q3 256×32 fog lookup texture (`R_CreateFogImage`), BSP `LUMP_FOGS`
/// volume preparation, and volumetric `TR_FogPass` emission on `WorldScene`.
#[test]
fn q3_fog_texture_and_volume_pass_generation() {
    use quake_contracts::math::{Axis, Plane, Vec3};
    use quake_contracts::scene::{
        BspPlane, DecodedWorld, IndexRange, Q3BspBrushFull, Q3BspBrushSideFull, Q3BspFog,
        Q3BspLightmap, Q3BspShader, Q3BspSurfaceFull, Q3BspSurfaceKind, Q3BspVertexFull,
        Q3WorldGeometryFull,
    };
    use quake_render::materials::fog::create_fog_texture;
    use quake_render::scene_world::{WorldScene, WorldViewInput};
    use quake_render::shader_registry::SceneShaderRegistry;
    use quake_render::submissions::RenderOperation;
    use quake_render::view::{perspective_projection, ClipKind, SceneCamera};
    use quake_render::vmath::Vec3f64;

    // 1. Validate 256x32 Q3 fog image generation.
    let fog_img = create_fog_texture(None);
    assert_eq!(fog_img.width, 256);
    assert_eq!(fog_img.height, 32);
    assert_eq!(fog_img.pixels.len(), 256 * 32 * 4);
    // Row 31 (fully inside fog): RGB is pure white, alpha increases from 0 at s=0 to 255 at s=255.
    let row = 31 * 256;
    assert_eq!(&fog_img.pixels[row * 4..row * 4 + 3], &[255, 255, 255]);
    let alpha_near = fog_img.pixels[row * 4 + 3];
    let alpha_mid = fog_img.pixels[(row + 16) * 4 + 3];
    let alpha_far = fog_img.pixels[(row + 255) * 4 + 3];
    assert_eq!(alpha_near, 0);
    assert!(alpha_mid > 0 && alpha_mid < 255, "mid alpha={alpha_mid}");
    assert_eq!(alpha_far, 255);

    // 2. Build a minimal Q3 world with one fog pit volume and one planar surface inside it.
    let axial_plane = |nx: f32, ny: f32, nz: f32, dist: f32| BspPlane {
        plane: Plane {
            normal: Vec3 {
                x: nx,
                y: ny,
                z: nz,
            },
            distance: dist,
        },
        plane_type: 0,
        signbits: 0,
    };
    let planes = vec![
        axial_plane(-1.0, 0.0, 0.0, 128.0), // -X -> min.x = -128
        axial_plane(1.0, 0.0, 0.0, 128.0),  // +X -> max.x = +128
        axial_plane(0.0, -1.0, 0.0, 128.0), // -Y -> min.y = -128
        axial_plane(0.0, 1.0, 0.0, 128.0),  // +Y -> max.y = +128
        axial_plane(0.0, 0.0, -1.0, 64.0),  // -Z -> min.z = -64
        axial_plane(0.0, 0.0, 1.0, 64.0),   // +Z -> max.z = +64 (visible top side)
    ];
    let brush_sides: Vec<Q3BspBrushSideFull> = (0..6)
        .map(|i| Q3BspBrushSideFull {
            plane: i,
            shader: 0,
        })
        .collect();
    let vert = |x: f32, y: f32, z: f32| Q3BspVertexFull {
        position: Vec3 { x, y, z },
        tex_coord: Vec2 { x: 0.0, y: 0.0 },
        lightmap_coord: Vec2 { x: 0.0, y: 0.0 },
        normal: Vec3 {
            x: 0.0,
            y: 0.0,
            z: 1.0,
        },
        color: Vec4 {
            x: 255.0,
            y: 255.0,
            z: 255.0,
            w: 255.0,
        },
    };
    let geom = Q3WorldGeometryFull {
        entities: String::new(),
        shaders: vec![
            Q3BspShader {
                name: "textures/sfx/testfog".to_string(),
                surface_flags: 0,
                content_flags: 0,
            },
            Q3BspShader {
                name: "textures/test/pit_floor".to_string(),
                surface_flags: 0,
                content_flags: 0,
            },
        ],
        planes,
        nodes: Vec::new(),
        leaves: Vec::new(),
        leaf_surfaces: Vec::new(),
        leaf_brushes: Vec::new(),
        models: Vec::new(),
        brushes: vec![Q3BspBrushFull {
            sides: IndexRange { first: 0, count: 6 },
            shader: 0,
        }],
        brush_sides,
        vertices: vec![
            vert(64.0, -64.0, -32.0),
            vert(64.0, 64.0, -32.0),
            vert(120.0, 0.0, -32.0),
        ],
        indices: vec![0, 1, 2],
        fogs: vec![Q3BspFog {
            shader: "textures/sfx/testfog".to_string(),
            brush: 0,
            visible_side: 5,
        }],
        surfaces: vec![Q3BspSurfaceFull {
            shader: 1,
            fog: 0,
            vertices: IndexRange { first: 0, count: 3 },
            indices: IndexRange { first: 0, count: 3 },
            lightmap: Q3BspLightmap {
                image: -3,
                origin: Vec3::default(),
                vectors: [Vec3::default(); 3],
                x: 0,
                y: 0,
                width: 0,
                height: 0,
            },
            kind: Q3BspSurfaceKind::Planar,
            width: 0,
            height: 0,
        }],
        lightmaps: Vec::new(),
        light_grid: Vec::new(),
        visibility: None,
    };

    let loader = empty_texture_loader(test_owner());
    let mut shaders = SceneShaderRegistry::new(loader.clone());
    shaders.add_script(
        r#"
        textures/sfx/testfog
        {
            surfaceparm fog
            fogparms ( 0.8 0.2 0.1 ) 256
        }
        textures/test/pit_floor
        {
            {
                map $whiteimage
            }
        }
        "#,
    );
    let decoded = DecodedWorld::Q3(geom);
    let mut scene = WorldScene::from_decoded(&decoded);
    scene
        .bind_world_textures(&decoded, &loader, &mut shaders)
        .expect("bind Q3 fog world");

    assert_ne!(scene.fog_image().ordinal, 0);
    assert_eq!(scene.fog_volumes().len(), 1);
    let vol = scene.fog_volumes()[0].expect("prepared fog volume");
    assert_eq!(
        vol.bounds_min,
        Vec3f64 {
            x: -128.0,
            y: -128.0,
            z: -64.0
        }
    );
    assert_eq!(
        vol.bounds_max,
        Vec3f64 {
            x: 128.0,
            y: 128.0,
            z: 64.0
        }
    );
    assert!(vol.surface.is_some());
    assert_eq!(scene.model_fog_entries().len(), 1);

    let camera = SceneCamera {
        origin: Vec3 {
            x: 0.0,
            y: 0.0,
            z: 120.0,
        },
        axis: Axis {
            forward: Vec3 {
                x: 1.0,
                y: 0.0,
                z: 0.0,
            },
            left: Vec3 {
                x: 0.0,
                y: 1.0,
                z: 0.0,
            },
            up: Vec3 {
                x: 0.0,
                y: 0.0,
                z: 1.0,
            },
        },
        projection: perspective_projection(90.0, 74.0, 4096.0, Some(4.0)).expect("projection"),
        clip: ClipKind::None,
    };
    let mut view_input = WorldViewInput::new(camera, vec![0]);
    view_input.surface_masks.insert(0, 0);
    let prepared = scene.prepare_view(&view_input, None).expect("prepare view");
    let fog_ordinal = scene.fog_image().ordinal;
    let has_fog_pass = prepared.operations.iter().any(|op| {
        matches!(
            op,
            RenderOperation::Draw { batches }
                if batches.iter().any(|b| matches!(
                    b.texture.as_ref(),
                    TextureBinding::BindImage { image } if image.ordinal == fog_ordinal
                ))
        )
    });
    assert!(
        has_fog_pass,
        "Q3 surface inside a fog volume must emit a volumetric TR_FogPass bound to *fog"
    );
}

/// Regression test: Q2 worldspawn `"skyrotate"` and `"skyaxis"` are parsed into `WorldScene`.
#[test]
fn q2_worldspawn_parses_skyrotate_and_skyaxis() {
    use quake_contracts::scene::{BspLighting, Q2WorldFormat, Q2WorldGeometryFull};
    use quake_render::scene_world::WorldScene;
    use quake_render::vmath::Vec3f64;

    let geom = Q2WorldGeometryFull {
        format: Q2WorldFormat::Ibsp38,
        entities: r#"{
"classname" "worldspawn"
"sky" "unit1_"
"skyrotate" "12.5"
"skyaxis" "0.0 1.0 0.5"
}"#
        .to_string(),
        planes: Vec::new(),
        vertices: Vec::new(),
        visibility: None,
        nodes: Vec::new(),
        texture_info: Vec::new(),
        faces: Vec::new(),
        lighting: BspLighting::Luminance8 {
            samples: Vec::new(),
        },
        lightgrid: None,
        decoupled_lightmaps: None,
        extensions: Vec::new(),
        leaves: Vec::new(),
        leaf_faces: Vec::new(),
        leaf_brushes: Vec::new(),
        edges: Vec::new(),
        surface_edges: Vec::new(),
        models: Vec::new(),
        brushes: Vec::new(),
        brush_sides: Vec::new(),
        areas: Vec::new(),
        area_portals: Vec::new(),
    };
    let scene = WorldScene::from_decoded_q2(&geom);
    assert_eq!(scene.q2_sky_rotation(), 12.5);
    assert_eq!(
        scene.q2_sky_axis(),
        Vec3f64 {
            x: 0.0,
            y: 1.0,
            z: 0.5
        }
    );
}

/// Regression test: Q1 `*water` and Q2 `SURF_WARP` polygons larger than 64u are
/// subdivided along 64-unit axial boundaries (`GL_SubdivideSurface`), while
/// ordinary wall faces stay unsubdivided.
#[test]
fn q1_and_q2_water_surfaces_subdivide_at_64u() {
    use quake_contracts::math::{Plane, Vec3};
    use quake_contracts::scene::{
        BspEdge, BspFace, BspLighting, BspPlane, IndexRange, Q1MipTexture, Q1TextureInfoFull,
        Q1WorldFormat, Q1WorldGeometryFull, Q2TextureInfoFull, Q2WorldFormat, Q2WorldGeometryFull,
        TextureProjection,
    };
    use quake_render::scene_world::WorldScene;

    let verts = vec![
        Vec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        },
        Vec3 {
            x: 256.0,
            y: 0.0,
            z: 0.0,
        },
        Vec3 {
            x: 256.0,
            y: 256.0,
            z: 0.0,
        },
        Vec3 {
            x: 0.0,
            y: 256.0,
            z: 0.0,
        },
    ];
    let edges = vec![
        BspEdge { vertices: [0, 0] },
        BspEdge { vertices: [0, 1] },
        BspEdge { vertices: [1, 2] },
        BspEdge { vertices: [2, 3] },
        BspEdge { vertices: [3, 0] },
    ];
    let surf_edges = vec![1, 2, 3, 4];
    let plane = BspPlane {
        plane: Plane {
            normal: Vec3 {
                x: 0.0,
                y: 0.0,
                z: 1.0,
            },
            distance: 0.0,
        },
        plane_type: 2,
        signbits: 0,
    };
    let proj = TextureProjection {
        s: Vec4 {
            x: 1.0,
            y: 0.0,
            z: 0.0,
            w: 0.0,
        },
        t: Vec4 {
            x: 0.0,
            y: 1.0,
            z: 0.0,
            w: 0.0,
        },
    };

    // Q1: face 0 = *water1 (should subdivide), face 1 = brick (stays 4 verts).
    let q1 = Q1WorldGeometryFull {
        format: Q1WorldFormat::Bsp29,
        entities: String::new(),
        planes: vec![plane],
        textures: vec![
            Some(Q1MipTexture::External {
                name: "*water1".to_string(),
                width: 64,
                height: 64,
            }),
            Some(Q1MipTexture::External {
                name: "brick01".to_string(),
                width: 64,
                height: 64,
            }),
        ],
        vertices: verts.clone(),
        visibility: Vec::new(),
        nodes: Vec::new(),
        texture_info: vec![
            Q1TextureInfoFull {
                projection: proj,
                texture: 0,
                flags: 0,
            },
            Q1TextureInfoFull {
                projection: proj,
                texture: 1,
                flags: 0,
            },
        ],
        faces: vec![
            BspFace {
                plane: 0,
                back: false,
                edges: IndexRange { first: 0, count: 4 },
                texture_info: 0,
                styles: vec![255; 4],
                lighting_offset: None,
            },
            BspFace {
                plane: 0,
                back: false,
                edges: IndexRange { first: 0, count: 4 },
                texture_info: 1,
                styles: vec![0, 255, 255, 255],
                lighting_offset: None,
            },
        ],
        lighting: BspLighting::Luminance8 {
            samples: Vec::new(),
        },
        decoupled_lightmaps: None,
        extensions: Vec::new(),
        clipnodes: Vec::new(),
        leaves: Vec::new(),
        leaf_faces: Vec::new(),
        brush_list: None,
        edges: edges.clone(),
        surface_edges: surf_edges.clone(),
        models: Vec::new(),
    };
    let q1_scene = WorldScene::from_decoded_q1(&q1);
    assert!(
        q1_scene.surfaces()[0].geometry.vertices.len() >= 16,
        "256x256 Q1 *water face should subdivide at 64u intervals, got {} verts",
        q1_scene.surfaces()[0].geometry.vertices.len()
    );
    assert_eq!(
        q1_scene.surfaces()[1].geometry.vertices.len(),
        4,
        "ordinary Q1 wall face must remain unsubdivided (4 verts)"
    );

    // Q2: face 0 = SURF_WARP (flags=8), face 1 = ordinary wall (flags=0).
    let q2 = Q2WorldGeometryFull {
        format: Q2WorldFormat::Ibsp38,
        entities: String::new(),
        planes: vec![plane],
        vertices: verts,
        visibility: None,
        nodes: Vec::new(),
        texture_info: vec![
            Q2TextureInfoFull {
                projection: proj,
                flags: 8,
                value: 0,
                name: "e1u1/water1".to_string(),
                next: None,
                material: String::new(),
            },
            Q2TextureInfoFull {
                projection: proj,
                flags: 0,
                value: 0,
                name: "e1u1/wall1".to_string(),
                next: None,
                material: String::new(),
            },
        ],
        faces: vec![
            BspFace {
                plane: 0,
                back: false,
                edges: IndexRange { first: 0, count: 4 },
                texture_info: 0,
                styles: vec![255; 4],
                lighting_offset: None,
            },
            BspFace {
                plane: 0,
                back: false,
                edges: IndexRange { first: 0, count: 4 },
                texture_info: 1,
                styles: vec![0, 255, 255, 255],
                lighting_offset: None,
            },
        ],
        lighting: BspLighting::Luminance8 {
            samples: Vec::new(),
        },
        lightgrid: None,
        decoupled_lightmaps: None,
        extensions: Vec::new(),
        leaves: Vec::new(),
        leaf_faces: Vec::new(),
        leaf_brushes: Vec::new(),
        edges,
        surface_edges: surf_edges,
        models: Vec::new(),
        brushes: Vec::new(),
        brush_sides: Vec::new(),
        areas: Vec::new(),
        area_portals: Vec::new(),
    };
    let q2_scene = WorldScene::from_decoded_q2(&q2);
    assert!(
        q2_scene.surfaces()[0].geometry.vertices.len() >= 16,
        "256x256 Q2 SURF_WARP face should subdivide at 64u intervals, got {} verts",
        q2_scene.surfaces()[0].geometry.vertices.len()
    );
    assert_eq!(
        q2_scene.surfaces()[1].geometry.vertices.len(),
        4,
        "ordinary Q2 wall face must remain unsubdivided (4 verts)"
    );
}

/// Regression test: Q3 `stitch_patch_lods` inserts matching subdivisions along
/// shared edges between adjacent Bezier patches in the same LOD group.
#[test]
fn q3_stitch_patch_lods_eliminates_t_junctions() {
    use quake_contracts::math::Vec3;
    use quake_render::patch_lod::{
        create_patch_grid, stitch_patch_lods, tessellate_patch, BspVertex,
    };

    let v = |x: f32, y: f32, z: f32| BspVertex {
        position: Vec3 { x, y, z },
        tex_coord: Vec2 {
            x: x / 128.0,
            y: y / 128.0,
        },
        lightmap_coord: Vec2 { x: 0.0, y: 0.0 },
        normal: Vec3 {
            x: 0.0,
            y: 0.0,
            z: 1.0,
        },
        color: Vec4 {
            x: 255.0,
            y: 255.0,
            z: 255.0,
            w: 255.0,
        },
    };

    // Patch A: gently curved along X (y = 0..64) so it subdivides one level
    // finer than the adjacent flat Patch B along the shared edge y = 64
    // (a classic 2:1 Q3 Bezier T-junction crack).
    let patch_a_pts = vec![
        v(0.0, 0.0, 0.0),
        v(64.0, 0.0, 6.0),
        v(128.0, 0.0, 0.0),
        v(0.0, 32.0, 0.0),
        v(64.0, 32.0, 3.0),
        v(128.0, 32.0, 0.0),
        v(0.0, 64.0, 0.0),
        v(64.0, 64.0, 0.0),
        v(128.0, 64.0, 0.0),
    ];
    // Patch B: flat patch sharing edge y = 64 (x = 0..128, z = 0) with Patch A.
    let patch_b_pts = vec![
        v(0.0, 64.0, 0.0),
        v(64.0, 64.0, 0.0),
        v(128.0, 64.0, 0.0),
        v(0.0, 96.0, 0.0),
        v(64.0, 96.0, 0.0),
        v(128.0, 96.0, 0.0),
        v(0.0, 128.0, 0.0),
        v(64.0, 128.0, 0.0),
        v(128.0, 128.0, 0.0),
    ];
    let mesh_a = tessellate_patch(&patch_a_pts, 3, 3, 4.0).expect("patch A");
    let mesh_b = tessellate_patch(&patch_b_pts, 3, 3, 4.0).expect("patch B");
    assert_eq!(mesh_a.width, 3);
    assert_eq!(mesh_b.width, 2);

    let group_min = Vec3 {
        x: 0.0,
        y: 0.0,
        z: 0.0,
    };
    let group_max = Vec3 {
        x: 128.0,
        y: 128.0,
        z: 48.0,
    };
    let stitched = stitch_patch_lods(vec![
        create_patch_grid(mesh_a, group_min, group_max),
        create_patch_grid(mesh_b, group_min, group_max),
    ]);
    let seam_verts = |mesh: &quake_render::patch_lod::PatchMesh| -> Vec<i32> {
        let mut xs: Vec<i32> = mesh
            .vertices
            .iter()
            .filter(|pt| (pt.position.y - 64.0).abs() <= 0.1)
            .map(|pt| (pt.position.x * 10.0).round() as i32)
            .collect();
        xs.sort();
        xs.dedup();
        xs
    };
    let seam_a = seam_verts(&stitched[0].mesh);
    let seam_b = seam_verts(&stitched[1].mesh);
    assert_eq!(
        seam_a, seam_b,
        "stitched adjacent Q3 patches must have identical vertices along shared edge"
    );
}

/// Regression test: visible Q2 skybox faces are accumulated once per frame and
/// emitted as ONE batched skybox group instead of per-face skybox draws.
#[test]
fn q2_skybox_batches_multiple_faces_into_single_pass() {
    use quake_contracts::math::{Axis, Plane, Vec3};
    use quake_render::materials::geometry::{MaterialGeometry, MaterialVertex};
    use quake_render::materials::legacy::{create_q2_material, LegacyMaterial, SurfaceLighting};
    use quake_render::q2_sky::Q2SkyView;
    use quake_render::scene_world::{WorldScene, WorldSurface, WorldViewInput};
    use quake_render::submissions::{SceneGroupOrder, SceneOperation, SequencePhase};
    use quake_render::view::{perspective_projection, ClipKind, SceneCamera};
    use quake_render::vmath::{Vec2f64, Vec3f64, Vec4f64};

    let make_sky_quad = |idx: usize, y0: f64, y1: f64| -> WorldSurface {
        let n = Vec3f64 {
            x: -1.0,
            y: 0.0,
            z: 0.0,
        };
        let white = Vec4f64 {
            x: 255.0,
            y: 255.0,
            z: 255.0,
            w: 255.0,
        };
        let geom = MaterialGeometry {
            vertices: vec![
                MaterialVertex {
                    position: Vec3f64 {
                        x: 256.0,
                        y: y0,
                        z: -64.0,
                    },
                    normal: n,
                    tex_coord: Vec2f64::default(),
                    lightmap_coord: Vec2f64::default(),
                    color: white,
                },
                MaterialVertex {
                    position: Vec3f64 {
                        x: 256.0,
                        y: y1,
                        z: -64.0,
                    },
                    normal: n,
                    tex_coord: Vec2f64::default(),
                    lightmap_coord: Vec2f64::default(),
                    color: white,
                },
                MaterialVertex {
                    position: Vec3f64 {
                        x: 256.0,
                        y: y1,
                        z: 64.0,
                    },
                    normal: n,
                    tex_coord: Vec2f64::default(),
                    lightmap_coord: Vec2f64::default(),
                    color: white,
                },
                MaterialVertex {
                    position: Vec3f64 {
                        x: 256.0,
                        y: y0,
                        z: 64.0,
                    },
                    normal: n,
                    tex_coord: Vec2f64::default(),
                    lightmap_coord: Vec2f64::default(),
                    color: white,
                },
            ],
            indices: vec![0, 1, 2, 0, 2, 3],
        };
        let mat = LegacyMaterial::Q2(create_q2_material(
            "sky1",
            vec![RendererImage { ordinal: 1 }],
            SurfaceLighting::Unlit,
            4.0, // SURF_SKY
            "",
        ));
        WorldSurface::legacy(
            idx,
            "sky1".to_string(),
            Some(Plane {
                normal: Vec3 {
                    x: -1.0,
                    y: 0.0,
                    z: 0.0,
                },
                distance: -256.0,
            }),
            geom,
            mat,
            None,
            None,
        )
    };

    let sky_images: Vec<RendererImage> =
        (10..16).map(|ordinal| RendererImage { ordinal }).collect();
    let scene = WorldScene::new(vec![
        make_sky_quad(0, -128.0, -64.0),
        make_sky_quad(1, -64.0, 0.0),
        make_sky_quad(2, 0.0, 64.0),
        make_sky_quad(3, 64.0, 128.0),
    ])
    .with_q2_sky_images(sky_images.clone());

    let camera = SceneCamera {
        origin: Vec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        },
        axis: Axis {
            forward: Vec3 {
                x: 1.0,
                y: 0.0,
                z: 0.0,
            },
            left: Vec3 {
                x: 0.0,
                y: 1.0,
                z: 0.0,
            },
            up: Vec3 {
                x: 0.0,
                y: 0.0,
                z: 1.0,
            },
        },
        projection: perspective_projection(90.0, 74.0, 4096.0, Some(4.0)).expect("proj"),
        clip: ClipKind::None,
    };
    let mut input = WorldViewInput::new(camera, vec![0, 1, 2, 3]);
    input.q2_sky = Some(Q2SkyView {
        images: sky_images,
        rotation: 0.0,
        auto_rotate: false,
        axis: Vec3f64 {
            x: 0.0,
            y: 0.0,
            z: 1.0,
        },
    });
    let ops = scene
        .prepare_world_operations(&input, None)
        .expect("prepare_world_operations");
    let sky_groups = ops
        .iter()
        .filter(|op| {
            matches!(
                op,
                SceneOperation::Group(g)
                    if matches!(
                        g.order,
                        SceneGroupOrder::Sequence {
                            phase: SequencePhase::Sky
                        }
                    )
            )
        })
        .count();
    assert_eq!(
        sky_groups, 1,
        "4 visible Q2 sky faces must batch into 1 Sky group, got {sky_groups}"
    );
}

/// Regression test: Q1 fullbright overlay uses additive blending `(One, One)`
/// and `AlphaTest::None` so bilinear filtering never creates dark halos.
#[test]
fn q1_fullbright_overlay_uses_additive_blend() {
    use quake_render::materials::geometry::{MaterialGeometry, MaterialVertex};
    use quake_render::materials::legacy::{
        create_q1_material, prepare_legacy_material_batches, LegacyMaterial,
        LegacyMaterialDrawContext, SurfaceLighting,
    };
    use quake_render::materials::lighting::BuiltLightmapEncoding;
    use quake_render::vmath::{Vec2f64, Vec3f64, Vec4f64};

    let mat = LegacyMaterial::Q1(create_q1_material(
        "tech01",
        RendererImage { ordinal: 1 },
        SurfaceLighting::Unlit,
        None,
        Vec::new(),
        Vec::new(),
    ));
    let geom = MaterialGeometry {
        vertices: vec![
            MaterialVertex {
                position: Vec3f64 {
                    x: 0.0,
                    y: 0.0,
                    z: 0.0,
                },
                normal: Vec3f64 {
                    x: 0.0,
                    y: 0.0,
                    z: 1.0,
                },
                tex_coord: Vec2f64 { x: 0.0, y: 0.0 },
                lightmap_coord: Vec2f64::default(),
                color: Vec4f64 {
                    x: 255.0,
                    y: 255.0,
                    z: 255.0,
                    w: 255.0,
                },
            };
            3
        ],
        indices: vec![0, 1, 2],
    };
    let project = |p: Vec3f64| Vec4f64 {
        x: p.x,
        y: p.y,
        z: p.z,
        w: 1.0,
    };
    let ctx = LegacyMaterialDrawContext {
        entity_rgba: None,
        time: 0.0,
        animation_frame: 0.0,
        alternate_animation: false,
        fullbright: Some(RendererImage { ordinal: 2 }),
        q1_fog_active: false,
        q1_lightmap_encoding: BuiltLightmapEncoding::Rgb,
        translucent_lightmap: None,
        single_pass_lightmaps: false,
        fragment_lighting: None,
        cull: CullMode::Front,
        depth_range: [0.0, 1.0],
        project: &project,
    };
    let batches = prepare_legacy_material_batches(&mat, &geom, &ctx);
    assert_eq!(batches.len(), 2);
    let fb = &batches[1];
    assert_eq!(fb.state.blend_source, BlendFactor::One);
    assert_eq!(fb.state.blend_destination, BlendFactor::One);
    assert_eq!(fb.state.alpha_test, AlphaTest::None);
}

/// Regression test: `clip_decal_polygon` clips overhanging impact quads cleanly
/// against a wall face's boundary planes (both CW and CCW face windings).
#[test]
fn clip_decal_polygon_clips_overhang_to_face_bounds() {
    use quake_contracts::math::Vec3;
    use quake_render::{clip_decal_polygon, DecalVertex};

    let decal = vec![
        DecalVertex {
            position: Vec3 {
                x: 50.0,
                y: 50.0,
                z: 0.0,
            },
            tex_coord: [0.0, 0.0],
        },
        DecalVertex {
            position: Vec3 {
                x: 70.0,
                y: 50.0,
                z: 0.0,
            },
            tex_coord: [1.0, 0.0],
        },
        DecalVertex {
            position: Vec3 {
                x: 70.0,
                y: 70.0,
                z: 0.0,
            },
            tex_coord: [1.0, 1.0],
        },
        DecalVertex {
            position: Vec3 {
                x: 50.0,
                y: 70.0,
                z: 0.0,
            },
            tex_coord: [0.0, 1.0],
        },
    ];
    let face_ccw = vec![
        Vec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        },
        Vec3 {
            x: 64.0,
            y: 0.0,
            z: 0.0,
        },
        Vec3 {
            x: 64.0,
            y: 64.0,
            z: 0.0,
        },
        Vec3 {
            x: 0.0,
            y: 64.0,
            z: 0.0,
        },
    ];
    let mut face_cw = face_ccw.clone();
    face_cw.reverse();
    let normal = Vec3 {
        x: 0.0,
        y: 0.0,
        z: 1.0,
    };

    for face in [&face_ccw, &face_cw] {
        let clipped = clip_decal_polygon(&decal, face, normal);
        assert_eq!(clipped.len(), 4, "clipped corner quad should have 4 verts");
        for v in &clipped {
            assert!(
                v.position.x >= 49.99 && v.position.x <= 64.01,
                "decal X overhang not clipped: {}",
                v.position.x
            );
            assert!(
                v.position.y >= 49.99 && v.position.y <= 64.01,
                "decal Y overhang not clipped: {}",
                v.position.y
            );
            assert!(
                v.tex_coord[0] >= -0.01 && v.tex_coord[0] <= 0.71,
                "clipped U should be <= 0.7, got {}",
                v.tex_coord[0]
            );
            assert!(
                v.tex_coord[1] >= -0.01 && v.tex_coord[1] <= 0.71,
                "clipped V should be <= 0.7, got {}",
                v.tex_coord[1]
            );
        }
    }
}

/// Regression test: `apply_underwater_warp_rgba` warps pixels cleanly without
/// NaN/OOB, is an exact no-op at strength 0.0, and integrates cleanly with
/// `SoftwareRenderer::set_underwater_warp` and `GlRenderer::set_underwater_warp`.
#[test]
fn underwater_warp_postprocess_warps_cleanly_and_is_opt_in() {
    use quake_render::apply_underwater_warp_rgba;

    let (w, h) = (32usize, 24usize);
    let mut src = vec![0u8; w * h * 4];
    for y in 0..h {
        for x in 0..w {
            let off = (y * w + x) * 4;
            let checker = ((x / 4) + (y / 4)) % 2 == 0;
            src[off] = if checker { 240 } else { 20 };
            src[off + 1] = ((x * 255) / w) as u8;
            src[off + 2] = ((y * 255) / h) as u8;
            src[off + 3] = 255;
        }
    }

    // Strength 0.0 must be 100% pixel-identical.
    let mut dst_off = vec![0u8; w * h * 4];
    apply_underwater_warp_rgba(&src, &mut dst_off, w, h, 1.5, 0.0);
    assert_eq!(src, dst_off);

    // Positive strength warps pixels without panic/OOB and preserves full alpha.
    let mut dst_on = vec![0u8; w * h * 4];
    apply_underwater_warp_rgba(&src, &mut dst_on, w, h, 1.5, 2.0);
    assert_ne!(src, dst_on, "underwater warp should displace pixels");
    assert!(
        dst_on.as_chunks::<4>().0.iter().all(|px| px[3] == 255),
        "opaque alpha channel must be preserved cleanly"
    );

    // Edge cases: NaN strength, extreme strength, 1x1 framebuffer must never panic.
    let mut tiny_dst = vec![0u8; 4];
    apply_underwater_warp_rgba(&[10, 20, 30, 255], &mut tiny_dst, 1, 1, f64::NAN, f32::NAN);
    assert_eq!(tiny_dst, [10, 20, 30, 255]);
    apply_underwater_warp_rgba(&[10, 20, 30, 255], &mut tiny_dst, 1, 1, 100.0, 999.0);
    assert_eq!(tiny_dst, [10, 20, 30, 255]);

    // SoftwareRenderer opt-in underwater warp + f32 depth buffer verification.
    let owner = test_owner();
    let mut cpu = SoftwareRenderer::new(16, 16, owner.clone(), 8, 8, 8).expect("cpu");
    assert_eq!(
        std::mem::size_of_val(cpu.framebuffer().depth.as_slice()),
        16 * 16 * std::mem::size_of::<f32>(),
        "CPU framebuffer depth buffer must store compact f32 depths"
    );
    cpu.set_underwater_warp(1.5, 0.75).expect("cpu warp on");
    cpu.finish().expect("finish warp");
    assert_eq!(cpu.pixels().len(), 16 * 16 * 4);
    cpu.set_underwater_warp(0.0, 0.0).expect("cpu warp off");

    // GlRenderer opt-in underwater warp emits uniform4f cleanly.
    let gl = GlRenderer::new(owner, 64, 64, GlCapabilities::recording()).expect("gl");
    gl.set_underwater_warp(1.5, 0.5).expect("gl warp on");
    gl.present();
    gl.set_underwater_warp(0.0, 0.0).expect("gl warp off");
}

/// Regression test: Q3 depth-tested lens flare tracker smooth fade + sun flare
/// and zero-reallocation `GeometryBuffer::pack_scratch` steady-state check.
#[test]
fn q3_flares_and_zero_alloc_gl_buffer_scratch() {
    use quake_contracts::math::{Axis, Vec3};
    use quake_render::flare::{prepare_q3_flare_billboard, prepare_q3_sun_flare, Q3FlareTracker};
    use quake_render::gl_buffers::GeometryBuffer;
    use quake_render::view::{perspective_projection, ClipKind, SceneCamera};

    let mut tracker = Q3FlareTracker::new(7.0);
    // Visible flare fades up smoothly over time.
    let i0 = tracker.test_depth(1, 0.5, 0.8, 1.0);
    let i1 = tracker.test_depth(1, 0.5, 0.8, 1.05);
    let i2 = tracker.test_depth(1, 0.5, 0.8, 1.25);
    assert!(
        i1 > i0 && i2 >= 0.99,
        "expected smooth fade-in: {i0}, {i1}, {i2}"
    );
    // Occluded flare fades back down smoothly to 0.
    let i3 = tracker.test_depth(1, 0.9, 0.2, 1.35);
    let i4 = tracker.test_depth(1, 0.9, 0.2, 1.60);
    assert!(i3 < i2 && i4 == 0.0, "expected smooth fade-out: {i3}, {i4}");

    let camera = SceneCamera {
        origin: Vec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        },
        axis: Axis {
            forward: Vec3 {
                x: 1.0,
                y: 0.0,
                z: 0.0,
            },
            left: Vec3 {
                x: 0.0,
                y: 1.0,
                z: 0.0,
            },
            up: Vec3 {
                x: 0.0,
                y: 0.0,
                z: 1.0,
            },
        },
        projection: perspective_projection(90.0, 74.0, 4096.0, Some(4.0)).expect("proj"),
        clip: ClipKind::None,
    };
    let flare_batch = prepare_q3_flare_billboard(
        Vec3 {
            x: 128.0,
            y: 0.0,
            z: 0.0,
        },
        Vec3 {
            x: 1.0,
            y: 0.9,
            z: 0.7,
        },
        None,
        0.8,
        &camera,
        RendererImage { ordinal: 5 },
        [0.0, 1.0],
        true,
    )
    .expect("flare")
    .expect("visible flare");
    assert_eq!(flare_batch.state.depth_test, DepthTest::Always);
    assert_eq!(flare_batch.state.blend_source, BlendFactor::One);
    assert_eq!(flare_batch.state.blend_destination, BlendFactor::One);

    let sun_batch = prepare_q3_sun_flare(
        Vec3 {
            x: 1.0,
            y: 0.2,
            z: 0.5,
        },
        Vec3 {
            x: 1.0,
            y: 0.95,
            z: 0.85,
        },
        0.4,
        &camera,
        RendererImage { ordinal: 6 },
    )
    .expect("sun")
    .expect("visible sun");
    assert_eq!(sun_batch.state.depth_range, [1.0, 1.0]);
    assert_eq!(sun_batch.state.blend_source, BlendFactor::One);
    assert_eq!(sun_batch.state.blend_destination, BlendFactor::One);

    // GeometryBuffer::pack_scratch reuses backing allocation pointers with zero reallocations.
    let mut pool = GeometryBuffer::new();
    let batch = clip_quad_batch(
        -0.5,
        -0.5,
        0.5,
        0.5,
        Vec4 {
            x: 1.0,
            y: 1.0,
            z: 1.0,
            w: 1.0,
        },
        RendererImage { ordinal: 1 },
        (BlendFactor::One, BlendFactor::Zero),
    );
    let ptr_first = pool
        .pack_scratch(&batch)
        .expect("pack 1")
        .positions
        .as_ptr();
    for _ in 0..8 {
        let ptr_next = pool
            .pack_scratch(&batch)
            .expect("pack N")
            .positions
            .as_ptr();
        assert_eq!(
            ptr_first, ptr_next,
            "GeometryBuffer::pack_scratch must reuse pre-allocated Vec storage across draws"
        );
    }
}

#[test]
fn camera_spline_relaxes_fov_bounds_when_fov_time_is_zero() {
    // Q3 `splines.h:707`: startFOV/endFOV may be 0 when fov time == 0.
    let valid_text = r#"camera {
        time 5
        fov { fov 90 startfov 0 endfov 0 time 0 }
        camera_fixed { pos ( 0 0 0 ) }
    }"#;
    let parsed = quake_render::camera_spline::parse_camera(valid_text)
        .expect("fov_time == 0 must allow start/end FOV == 0");
    assert_eq!(parsed.fov_value, 90.0);
    assert_eq!(parsed.fov_time, 0.0);

    // When fov_time > 0, invalid start/end FOV must still be rejected.
    let invalid_text = r#"camera {
        time 5
        fov { fov 90 startfov 0 endfov 120 time 2 }
        camera_fixed { pos ( 0 0 0 ) }
    }"#;
    assert!(
        quake_render::camera_spline::parse_camera(invalid_text).is_err(),
        "fov_time > 0 must validate startFOV/endFOV in (0, 180)"
    );
}

#[test]
fn surf_underwater_warps_vertices_and_disables_backface_cull() {
    use quake_contracts::math::{Axis, Plane, Vec3};
    use quake_render::materials::geometry::{MaterialGeometry, MaterialVertex};
    use quake_render::materials::legacy::{create_q1_material, LegacyMaterial, SurfaceLighting};
    use quake_render::scene_world::{
        warp_underwater_point, WorldScene, WorldSurface, WorldViewInput,
    };
    use quake_render::submissions::{
        BatchTexturing, CullMode, RenderOperation, RendererImage, SceneOperation,
    };
    use quake_render::view::{perspective_projection, ClipKind, SceneCamera};
    use quake_render::vmath::{Vec2f64, Vec3f64, Vec4f64};

    let p0 = Vec3f64 {
        x: 100.0,
        y: 20.0,
        z: 30.0,
    };
    let warped = warp_underwater_point(p0, 1.25);
    assert!((warped.x - p0.x).abs() > 0.1 || (warped.y - p0.y).abs() > 0.1);
    assert_eq!(warped.z, p0.z);

    let white = Vec4f64 {
        x: 255.0,
        y: 255.0,
        z: 255.0,
        w: 255.0,
    };
    let n = Vec3f64 {
        x: 0.0,
        y: 0.0,
        z: 1.0,
    };
    let geom = MaterialGeometry {
        vertices: vec![
            MaterialVertex {
                position: Vec3f64 {
                    x: 64.0,
                    y: -32.0,
                    z: 16.0,
                },
                normal: n,
                tex_coord: Vec2f64::default(),
                lightmap_coord: Vec2f64::default(),
                color: white,
            },
            MaterialVertex {
                position: Vec3f64 {
                    x: 64.0,
                    y: 32.0,
                    z: 16.0,
                },
                normal: n,
                tex_coord: Vec2f64::default(),
                lightmap_coord: Vec2f64::default(),
                color: white,
            },
            MaterialVertex {
                position: Vec3f64 {
                    x: 96.0,
                    y: 0.0,
                    z: 16.0,
                },
                normal: n,
                tex_coord: Vec2f64::default(),
                lightmap_coord: Vec2f64::default(),
                color: white,
            },
        ],
        indices: vec![0, 1, 2],
    };
    let mat = LegacyMaterial::Q1(create_q1_material(
        "metal1",
        RendererImage { ordinal: 1 },
        SurfaceLighting::Unlit,
        None,
        Vec::new(),
        Vec::new(),
    ));
    let surface = WorldSurface::legacy(
        0,
        "metal1",
        Some(Plane {
            normal: Vec3 {
                x: 0.0,
                y: 0.0,
                z: 1.0,
            },
            distance: 16.0,
        }),
        geom,
        mat,
        None,
        None,
    )
    .with_underwater(true);

    let world = WorldScene::new(vec![surface.clone()]);
    // Camera is BELOW plane (z = 0 < 16), so backface plane-culling would discard if not underwater.
    let mut input = WorldViewInput::new(
        SceneCamera {
            origin: Vec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            axis: Axis {
                forward: Vec3 {
                    x: 1.0,
                    y: 0.0,
                    z: 0.0,
                },
                left: Vec3 {
                    x: 0.0,
                    y: 1.0,
                    z: 0.0,
                },
                up: Vec3 {
                    x: 0.0,
                    y: 0.0,
                    z: 1.0,
                },
            },
            projection: perspective_projection(90.0, 90.0, 4096.0, Some(4.0)).expect("projection"),
            clip: ClipKind::None,
        },
        vec![0],
    );
    input.time = 1.5;
    let ops = world
        .surface_operations(&surface, &input, None, None, 0, None)
        .expect("underwater surface ops");
    let mut found = false;
    for op in ops {
        if let SceneOperation::Group(group) = op {
            for rop in group.operations {
                if let RenderOperation::Draw { batches } = rop {
                    for batch in batches {
                        assert_eq!(batch.state.cull, CullMode::None);
                        if let BatchTexturing::Single { vertices } = batch.texturing {
                            assert_eq!(vertices.len(), 3);
                            found = true;
                        }
                    }
                }
            }
        }
    }
    assert!(
        found,
        "underwater surface must emit double-sided warped draw batch"
    );
}

#[test]
fn cpu_lighting_vertex_overbright_applies_post_texture_scale() {
    use quake_contracts::math::{Vec3, Vec4};
    use quake_render::cpu_lighting::{shade_q2_fragment, CpuLighting};
    use quake_render::submissions::BatchLighting;
    use quake_render::triangle_kernel::Sample;

    let lighting = CpuLighting {
        parameters: BatchLighting::VertexOverbright { scale: 2.0 },
        depth: None,
    };
    let out = shade_q2_fragment(
        &lighting,
        Vec3::default(),
        Vec3::default(),
        Vec4 {
            x: 0.6,
            y: 0.4,
            z: 0.2,
            w: 1.0,
        },
        &Sample {
            r: 0.5,
            g: 0.5,
            b: 0.5,
            a: 1.0,
        },
    )
    .expect("overbright shade");
    assert!((out.r - 0.6).abs() < 1e-6);
    assert!((out.g - 0.4).abs() < 1e-6);
    assert!((out.b - 0.2).abs() < 1e-6);
}

#[test]
fn mixed_era_models_prepare_simultaneously_with_doubleeyes_iqm_and_borrowed_md5() {
    use quake_contracts::math::{Axis, Vec3, Vec4};
    use quake_formats::iqm::{DecodedIqmModel, IqmJoint, IqmJointPose, IqmMesh};
    use quake_formats::md5::{
        Md5Joint, Md5Mesh, Md5Vertex, Md5Weight, ModelWeights, SkeletonJointPose,
    };
    use quake_formats::mdl::{
        ModelVertex, Q1AliasFrame, Q1AliasFrameSet, Q1AliasModel, Q1TexCoord, Q1Triangle,
    };
    use quake_formats::q12_common::{BoundsF64, PackedAliasVertex, SyncType, TimedFrames};
    use quake_formats::q3_model_text::ModelVector;
    use quake_formats::quaternion::{Vec3f64 as FmtVec3, Vec4f64 as FmtVec4};
    use quake_render::models_pose::EntityFlags;
    use quake_render::models_prepare::{
        prepare_scene_entity, DecodedModel, EntityPose, Md5DecodedBorrowed, Md5SkinSelection,
        ModelPreparationContext, SceneEntity,
    };
    use quake_render::transform::ModelTransform;

    let identity_axis = Axis {
        forward: Vec3 {
            x: 1.0,
            y: 0.0,
            z: 0.0,
        },
        left: Vec3 {
            x: 0.0,
            y: 1.0,
            z: 0.0,
        },
        up: Vec3 {
            x: 0.0,
            y: 0.0,
            z: 1.0,
        },
    };
    let identity_transform = ModelTransform {
        origin: Vec3 {
            x: 0.0,
            y: 0.0,
            z: 100.0,
        },
        axis: identity_axis,
        scale: Vec3 {
            x: 1.0,
            y: 1.0,
            z: 1.0,
        },
    };
    let packed_zero = PackedAliasVertex {
        position: [0, 0, 0],
        normal_index: 0,
    };
    let up = Vec3 {
        x: 0.0,
        y: 0.0,
        z: 1.0,
    };

    // 1. Q1 `progs/eyes.mdl` with GLQuake `doubleeyes` (`z - 30.0`, `2.0x` scale).
    let mdl = Q1AliasModel {
        skin_width: 2,
        skin_height: 2,
        scale: Vec3 {
            x: 1.0,
            y: 1.0,
            z: 1.0,
        },
        scale_origin: Vec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        },
        bounding_radius: 16.0,
        eye_position: Vec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        },
        sync: SyncType::Synchronized,
        flags: 0,
        size: 1.0,
        bounds: BoundsF64 {
            min: FmtVec3 {
                x: -10.0,
                y: -10.0,
                z: -10.0,
            },
            max: FmtVec3 {
                x: 10.0,
                y: 10.0,
                z: 10.0,
            },
        },
        skins: vec![TimedFrames::Single {
            frame: vec![1, 2, 3, 4],
        }],
        texture_coordinates: vec![
            Q1TexCoord {
                on_seam: false,
                s: 0,
                t: 0,
            },
            Q1TexCoord {
                on_seam: false,
                s: 1,
                t: 0,
            },
            Q1TexCoord {
                on_seam: false,
                s: 0,
                t: 1,
            },
        ],
        triangles: vec![Q1Triangle {
            front: true,
            vertices: [0, 1, 2],
        }],
        frames: vec![Q1AliasFrameSet::Single {
            frame: Q1AliasFrame {
                name: "idle".to_string(),
                bounds: BoundsF64 {
                    min: FmtVec3 {
                        x: 0.0,
                        y: 0.0,
                        z: 0.0,
                    },
                    max: FmtVec3 {
                        x: 10.0,
                        y: 10.0,
                        z: 10.0,
                    },
                },
                origin: Vec3 {
                    x: 0.0,
                    y: 0.0,
                    z: 0.0,
                },
                vertices: vec![
                    ModelVertex {
                        position: Vec3 {
                            x: 0.0,
                            y: 0.0,
                            z: 0.0,
                        },
                        normal: up,
                    },
                    ModelVertex {
                        position: Vec3 {
                            x: 10.0,
                            y: 0.0,
                            z: 0.0,
                        },
                        normal: up,
                    },
                    ModelVertex {
                        position: Vec3 {
                            x: 0.0,
                            y: 10.0,
                            z: 5.0,
                        },
                        normal: up,
                    },
                ],
                compressed_bounds: [packed_zero, packed_zero],
                compressed_vertices: vec![packed_zero; 3],
            },
        }],
    };
    let eyes_entity = SceneEntity {
        opacity: 1.0,
        actor_slot: None,
        resource_id: "progs/eyes.mdl".to_string(),
        model: DecodedModel::Q1Mdl {
            model: &mdl,
            replacement: None,
        },
        transform: identity_transform.clone(),
        previous_origin: identity_transform.origin,
        pose: EntityPose::Frame {
            frame: 0,
            previous_frame: 0,
            back_lerp: 0.0,
        },
        skin: 0,
        color: Vec4 {
            x: 1.0,
            y: 1.0,
            z: 1.0,
            w: 1.0,
        },
        shader_time: 0.0,
        flags: EntityFlags::Q1 { bits: 0 },
        lighting_origin: identity_transform.origin,
        attachments: Vec::new(),
    };
    let ctx = ModelPreparationContext {
        no_cull: true,
        ..ModelPreparationContext::default()
    };
    let eyes_doubled = prepare_scene_entity(&eyes_entity, &ctx).expect("eyes doubled");
    assert_eq!(eyes_doubled.surfaces.len(), 1);
    assert!((eyes_doubled.surfaces[0].geometry.vertices[0].position.z - 70.0).abs() < 1e-4);
    assert!((eyes_doubled.surfaces[0].geometry.vertices[1].position.x - 20.0).abs() < 1e-4);
    assert!((eyes_doubled.surfaces[0].geometry.vertices[2].position.z - 80.0).abs() < 1e-4);

    let mut ctx_no_double = ctx.clone();
    ctx_no_double.options.double_eyes = Some(false);
    let eyes_normal = prepare_scene_entity(&eyes_entity, &ctx_no_double).expect("eyes normal");
    assert!((eyes_normal.surfaces[0].geometry.vertices[0].position.z - 100.0).abs() < 1e-4);
    assert!((eyes_normal.surfaces[0].geometry.vertices[1].position.x - 10.0).abs() < 1e-4);
    assert!((eyes_normal.surfaces[0].geometry.vertices[2].position.z - 105.0).abs() < 1e-4);

    // 2. Borrowed MD5 (`Md5DecodedBorrowed`) zero-clone slice in the same frame.
    let md5_joints = vec![Md5Joint {
        name: "root".to_string(),
        parent: -1,
        scale_positions: false,
    }];
    let md5_frames = vec![vec![SkeletonJointPose {
        position: FmtVec3 {
            x: 5.0,
            y: 0.0,
            z: 0.0,
        },
        orientation: FmtVec4 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
            w: 1.0,
        },
        scale: 1.0,
    }]];
    let md5_normal = FmtVec3 {
        x: 0.0,
        y: 0.0,
        z: 1.0,
    };
    let md5_meshes = vec![Md5Mesh {
        shader: "models/test/skin".to_string(),
        vertices: vec![
            Md5Vertex {
                tex_coord: ModelVector {
                    x: 0.0,
                    y: 0.0,
                    z: 0.0,
                },
                weights: ModelWeights { first: 0, count: 1 },
                normal: md5_normal,
            },
            Md5Vertex {
                tex_coord: ModelVector {
                    x: 1.0,
                    y: 0.0,
                    z: 0.0,
                },
                weights: ModelWeights { first: 1, count: 1 },
                normal: md5_normal,
            },
            Md5Vertex {
                tex_coord: ModelVector {
                    x: 0.0,
                    y: 1.0,
                    z: 0.0,
                },
                weights: ModelWeights { first: 2, count: 1 },
                normal: md5_normal,
            },
        ],
        indices: vec![0, 1, 2],
        weights: vec![
            Md5Weight {
                joint: 0,
                bias: 1.0,
                position: FmtVec3 {
                    x: 0.0,
                    y: 0.0,
                    z: 0.0,
                },
            },
            Md5Weight {
                joint: 0,
                bias: 1.0,
                position: FmtVec3 {
                    x: 4.0,
                    y: 0.0,
                    z: 0.0,
                },
            },
            Md5Weight {
                joint: 0,
                bias: 1.0,
                position: FmtVec3 {
                    x: 0.0,
                    y: 4.0,
                    z: 0.0,
                },
            },
        ],
    }];
    let md5_borrowed = Md5DecodedBorrowed::borrowed(
        &md5_joints,
        24,
        &md5_frames,
        &md5_meshes,
        Md5SkinSelection::MeshShaders,
    );
    let md5_entity = SceneEntity {
        opacity: 1.0,
        actor_slot: None,
        resource_id: "models/test/actor.md5mesh".to_string(),
        model: DecodedModel::Md5Borrowed(&md5_borrowed),
        transform: identity_transform.clone(),
        previous_origin: identity_transform.origin,
        pose: EntityPose::Frame {
            frame: 0,
            previous_frame: 0,
            back_lerp: 0.0,
        },
        skin: 0,
        color: Vec4 {
            x: 1.0,
            y: 1.0,
            z: 1.0,
            w: 1.0,
        },
        shader_time: 0.0,
        flags: EntityFlags::Q2 { bits: 0 },
        lighting_origin: identity_transform.origin,
        attachments: Vec::new(),
    };
    let prepared_md5 = prepare_scene_entity(&md5_entity, &ctx).expect("borrowed md5");
    assert_eq!(prepared_md5.surfaces.len(), 1);
    assert!(
        (prepared_md5.surfaces[0].local_geometry.vertices[0]
            .position
            .x
            - 5.0)
            .abs()
            < 1e-4
    );

    // 3. IQM skeletal model in the same frame.
    let ident_m34 = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0];
    let iqm = DecodedIqmModel {
        source: "models/player/hero.iqm".to_string(),
        version: 2,
        flags: 0,
        meshes: vec![IqmMesh {
            name: "body".to_string(),
            material: "models/player/hero_skin".to_string(),
            first_vertex: 0,
            num_vertexes: 3,
            first_triangle: 0,
            num_triangles: 1,
        }],
        positions: vec![
            FmtVec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            FmtVec3 {
                x: 8.0,
                y: 0.0,
                z: 0.0,
            },
            FmtVec3 {
                x: 0.0,
                y: 8.0,
                z: 0.0,
            },
        ],
        tex_coords: vec![[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]],
        normals: vec![
            FmtVec3 {
                x: 0.0,
                y: 0.0,
                z: 1.0
            };
            3
        ],
        tangents: Vec::new(),
        blend_indexes: vec![[0, 0, 0, 0]; 3],
        blend_weights: vec![[1.0, 0.0, 0.0, 0.0]; 3],
        colors: Vec::new(),
        triangles: vec![[0, 1, 2]],
        joints: vec![IqmJoint {
            name: "root".to_string(),
            parent: -1,
            translate: FmtVec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            rotate: FmtVec4 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
                w: 1.0,
            },
            scale: FmtVec3 {
                x: 1.0,
                y: 1.0,
                z: 1.0,
            },
            bind_matrix: ident_m34,
            inverse_bind_matrix: ident_m34,
        }],
        frame_poses: vec![vec![IqmJointPose {
            translate: FmtVec3 {
                x: 0.0,
                y: 12.0,
                z: 0.0,
            },
            rotate: FmtVec4 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
                w: 1.0,
            },
            scale: FmtVec3 {
                x: 1.0,
                y: 1.0,
                z: 1.0,
            },
        }]],
        animations: Vec::new(),
        bounds: Vec::new(),
        comment: String::new(),
    };
    let iqm_entity = SceneEntity {
        opacity: 1.0,
        actor_slot: None,
        resource_id: "models/player/hero.iqm".to_string(),
        model: DecodedModel::Iqm(&iqm),
        transform: identity_transform,
        previous_origin: Vec3 {
            x: 0.0,
            y: 0.0,
            z: 100.0,
        },
        pose: EntityPose::Frame {
            frame: 0,
            previous_frame: 0,
            back_lerp: 0.0,
        },
        skin: 0,
        color: Vec4 {
            x: 1.0,
            y: 1.0,
            z: 1.0,
            w: 1.0,
        },
        shader_time: 0.0,
        flags: EntityFlags::Q3 { bits: 0 },
        lighting_origin: Vec3 {
            x: 0.0,
            y: 0.0,
            z: 100.0,
        },
        attachments: Vec::new(),
    };
    let prepared_iqm = prepare_scene_entity(&iqm_entity, &ctx).expect("iqm");
    assert_eq!(prepared_iqm.surfaces.len(), 1);
    assert!(
        (prepared_iqm.surfaces[0].local_geometry.vertices[0]
            .position
            .y
            - 12.0)
            .abs()
            < 1e-4
    );
}

#[test]
fn scene_model_renderer_shadows_overbright_and_q2_occlusion() {
    use quake_contracts::content::GameFamily;
    use quake_contracts::identity::create_identity_owner;
    use quake_contracts::math::{Axis, Bounds, Vec2, Vec3, Vec4};
    use quake_formats::iqm::{DecodedIqmModel, IqmJoint, IqmJointPose, IqmMesh};
    use quake_formats::md3::{
        DecodedMd3Model, Md3Frame, Md3Shader, Md3Surface, Md3Triangle, Md3Vertex,
    };
    use quake_formats::mdl::{
        ModelVertex, Q1AliasFrame, Q1AliasFrameSet, Q1AliasModel, Q1TexCoord, Q1Triangle,
    };
    use quake_formats::q12_common::{BoundsF64, PackedAliasVertex, SyncType, TimedFrames};
    use quake_formats::quaternion::{Vec3f64 as FmtVec3, Vec4f64 as FmtVec4};
    use quake_render::materials::compile::{
        compile_implicit_material, compile_shader_script, default_shader_profile, CompiledMaterial,
    };
    use quake_render::materials::lighting::{BspLighting, Rgb8Source, TextureProjection};
    use quake_render::materials::material::{
        FinishedImagePlayback, FinishedStageBinding, FinishedStageImage, RegisteredImage,
        RegisteredShaderStage, RegisteredShaderVideo, RegisteredSun, ShaderRegistrationHost,
        SourceImageRequest,
    };
    use quake_render::materials::material_finish::{FinishImplicitShaderInput, ImplicitShaderKind};
    use quake_render::models_light_sampler::{
        BspChild, BspEdge, BspFace, BspNode, BspPlane, IndexRange, LegacyBspMap, LegacyTextureInfo,
        ModelLightSampler, SamplerMap, SamplerSurface, SamplerSurfaceMaterial, SamplerWorld,
    };
    use quake_render::models_pose::EntityFlags;
    use quake_render::models_prepare::{DecodedModel, EntityPose, ModelSourceOptions, SceneEntity};
    use quake_render::models_renderer::{
        ModelRenderProvider, ModelViewInput, RendererWorld, SceneModelRenderer, ShaderRegistry,
        StagedCompiled,
    };
    use quake_render::resources::{
        MediaClock, Palette, RendererResourceOwner, ResolvedResourceReference, ResourceProvenance,
        ResourceResolution, SceneImageRegistry,
    };
    use quake_render::submissions::{
        scene_model_batches, BatchLighting, BatchTexturing, BlendFactor, CullMode, Q2FragmentLight,
        Q2ShadowAtlas, Q2ShadowProjection, RenderOperation, RendererImage, TextureBinding,
    };
    use quake_render::textures::{SceneAsset, SceneAssetReader, SceneTextureLoader};
    use quake_render::transform::ModelTransform;
    use quake_render::view::{perspective_projection, ClipKind, SceneCamera};
    use quake_render::vmath::{Vec3f64, Vec4f64};
    use std::cell::RefCell;
    use std::collections::HashMap;
    use std::rc::Rc;
    use std::sync::Arc;

    struct NullReader;
    impl SceneAssetReader for NullReader {
        fn read(&self, _path: &str) -> Result<Option<SceneAsset>, String> {
            Ok(None)
        }
    }

    struct TestShaderHost {
        white_ordinal: u64,
    }
    impl TestShaderHost {
        fn white_reg(&self) -> RegisteredImage {
            RegisteredImage {
                frame: FinishedStageImage {
                    ordinal: self.white_ordinal,
                },
                tmu: 0,
            }
        }
    }
    impl ShaderRegistrationHost for TestShaderHost {
        fn white_image(&self) -> RegisteredImage {
            self.white_reg()
        }
        fn default_image(&self) -> RegisteredImage {
            self.white_reg()
        }
        fn lightmap_image(&self) -> RegisteredImage {
            self.white_reg()
        }
        fn find_image(&mut self, _request: &SourceImageRequest) -> Option<RegisteredImage> {
            Some(self.white_reg())
        }
        fn play_shader_cinematic(&mut self, _name: &str) -> Option<RegisteredShaderVideo> {
            None
        }
        fn apply_sun(&mut self, _sun: &RegisteredSun) {}
        fn initialize_sky_tex_coords(&mut self, _height: f64) {}
        fn print_warning(&mut self, _message: &str) {}
    }

    struct TestShaders {
        materials: HashMap<u64, CompiledMaterial>,
        stencil_id: u64,
        projection_id: u64,
        opaque_id: u64,
    }
    impl TestShaders {
        fn new(white_ordinal: u64) -> Self {
            let mut host = TestShaderHost { white_ordinal };
            let white_stage = RegisteredShaderStage::Loaded {
                tmu: 0,
                binding: FinishedStageBinding::Images {
                    playback: FinishedImagePlayback::Single {
                        image: FinishedStageImage {
                            ordinal: white_ordinal,
                        },
                    },
                },
            };
            let mut opaque = compile_implicit_material(&FinishImplicitShaderInput {
                kind: ImplicitShaderKind::Default,
                name: "models/test/body".to_string(),
                base_image: white_stage.clone(),
                profile: default_shader_profile(),
                white_image: Some(white_stage),
                lightmap_index: None,
                lightmap_image: None,
            });
            opaque.finished.sort = 3;
            let script = r#"
                stencilShadow {
                    sort opaque
                    {
                        map *white
                    }
                }
                projectionShadow {
                    deformVertexes projectionShadow
                    sort decal
                    {
                        map *white
                        blendFunc GL_SRC_ALPHA GL_ONE_MINUS_SRC_ALPHA
                    }
                }
            "#;
            let compiled_list =
                compile_shader_script(script, &mut host, Some("test.shader"), -1, None)
                    .expect("compile test shaders");
            let mut materials = HashMap::new();
            materials.insert(1, opaque);
            materials.insert(2, compiled_list[0].clone());
            materials.insert(3, compiled_list[1].clone());
            Self {
                materials,
                opaque_id: 1,
                stencil_id: 2,
                projection_id: 3,
            }
        }
    }
    impl ShaderRegistry for TestShaders {
        fn register(&mut self, _name: &str) -> Result<StagedCompiled, String> {
            Ok(StagedCompiled { id: self.opaque_id })
        }
        fn has_cinematic(&self, _name: &str) -> bool {
            false
        }
        fn source_material(&self, role: &str) -> Option<StagedCompiled> {
            match role {
                "stencilShadow" => Some(StagedCompiled {
                    id: self.stencil_id,
                }),
                "projectionShadow" => Some(StagedCompiled {
                    id: self.projection_id,
                }),
                _ => None,
            }
        }
        fn compiled_material(&self, id: u64) -> Option<CompiledMaterial> {
            self.materials.get(&id).cloned()
        }
    }

    // Minimal legacy BSP with a horizontal lit floor at z = 0 spanning [-256, 256] in XY.
    let floor_bsp = LegacyBspMap {
        kind: 0,
        planes: vec![BspPlane {
            normal: Vec3f64 {
                x: 0.0,
                y: 0.0,
                z: 1.0,
            },
            distance: 0.0,
        }],
        vertices: vec![
            Vec3f64 {
                x: -256.0,
                y: -256.0,
                z: 0.0,
            },
            Vec3f64 {
                x: 256.0,
                y: -256.0,
                z: 0.0,
            },
            Vec3f64 {
                x: 256.0,
                y: 256.0,
                z: 0.0,
            },
            Vec3f64 {
                x: -256.0,
                y: 256.0,
                z: 0.0,
            },
        ],
        edges: vec![
            BspEdge { vertices: [0, 1] },
            BspEdge { vertices: [1, 2] },
            BspEdge { vertices: [2, 3] },
            BspEdge { vertices: [3, 0] },
        ],
        surface_edges: vec![0, 1, 2, 3],
        nodes: vec![BspNode {
            plane: 0,
            children: [BspChild::Leaf { index: 0 }, BspChild::Leaf { index: 1 }],
            faces: IndexRange { first: 0, count: 1 },
        }],
        faces: vec![BspFace {
            plane: 0,
            back: false,
            edges: IndexRange { first: 0, count: 4 },
            texture_info: 0,
            styles: vec![0],
            lighting_offset: Some(0),
        }],
        texture_info: vec![LegacyTextureInfo::Q1 {
            projection: TextureProjection {
                s: Vec4f64 {
                    x: 1.0,
                    y: 0.0,
                    z: 0.0,
                    w: 0.0,
                },
                t: Vec4f64 {
                    x: 0.0,
                    y: 1.0,
                    z: 0.0,
                    w: 0.0,
                },
            },
            texture: 0,
            flags: 0,
        }],
        lighting: BspLighting::Rgb8 {
            samples: Arc::new(vec![180u8; 34 * 34 * 3]),
            source: Rgb8Source::Bsp,
        },
        lightgrid: None,
        decoupled_lightmaps: vec![None],
    };

    let make_sampler = || {
        ModelLightSampler::new(SamplerWorld {
            map: SamplerMap::Legacy(floor_bsp.clone()),
            surfaces: vec![SamplerSurface::Legacy {
                index: 0,
                material: SamplerSurfaceMaterial::Q1 {
                    surface: "ordinary".to_string(),
                },
                lightmap: None,
            }],
            q3_lightmap_overbright: None,
            q2_light_modulate: Some(1.0),
            sun_direction: None,
        })
        .expect("floor sampler")
    };

    let id_owner = create_identity_owner("test-session");
    let owner = Rc::new(RendererResourceOwner {
        session: id_owner.session().clone(),
        generation: 1,
    });
    let images = SceneImageRegistry::new(owner, MediaClock::system());
    let palette = Rc::new(Palette {
        colors: vec![200u8; 256 * 3],
        source: ResolvedResourceReference {
            id: "gfx/palette.lmp".to_string(),
            requested_path: "gfx/palette.lmp".to_string(),
            provenance: ResourceProvenance::Loose {
                mount: "test".to_string(),
                member_path: "gfx/palette.lmp".to_string(),
            },
            digest: "test".to_string(),
            byte_length: 768,
            resolution: ResourceResolution::DefaultOrder {
                plan: "test".to_string(),
                rank: 0,
            },
        },
    });
    let textures = Rc::new(SceneTextureLoader::new(
        images,
        Rc::new(RefCell::new(NullReader)),
        Some(palette.clone()),
        None,
        Some(224),
        false,
    ));
    let white_image = RendererImage { ordinal: 42 };
    let fog_image = RendererImage { ordinal: 43 };

    let identity_axis = Axis {
        forward: Vec3 {
            x: 1.0,
            y: 0.0,
            z: 0.0,
        },
        left: Vec3 {
            x: 0.0,
            y: 1.0,
            z: 0.0,
        },
        up: Vec3 {
            x: 0.0,
            y: 0.0,
            z: 1.0,
        },
    };
    let camera = SceneCamera {
        origin: Vec3 {
            x: -64.0,
            y: 0.0,
            z: 32.0,
        },
        axis: identity_axis.clone(),
        projection: perspective_projection(90.0, 90.0, 4096.0, Some(4.0)).expect("projection"),
        clip: ClipKind::None,
    };

    // (a) + (b): Q1 MDL over floor -> planar_shadow_batch + overbright_models default (1.0x) vs Some(true) (2.0x)
    let packed_zero = PackedAliasVertex {
        position: [0, 0, 0],
        normal_index: 0,
    };
    let up = Vec3 {
        x: 0.0,
        y: 0.0,
        z: 1.0,
    };
    let mdl = Q1AliasModel {
        skin_width: 2,
        skin_height: 2,
        scale: Vec3 {
            x: 1.0,
            y: 1.0,
            z: 1.0,
        },
        scale_origin: Vec3::default(),
        bounding_radius: 16.0,
        eye_position: Vec3::default(),
        sync: SyncType::Synchronized,
        flags: 0,
        size: 1.0,
        bounds: BoundsF64 {
            min: FmtVec3 {
                x: -10.0,
                y: -10.0,
                z: 0.0,
            },
            max: FmtVec3 {
                x: 10.0,
                y: 10.0,
                z: 20.0,
            },
        },
        skins: vec![TimedFrames::Single {
            frame: vec![1, 2, 3, 4],
        }],
        texture_coordinates: vec![
            Q1TexCoord {
                on_seam: false,
                s: 0,
                t: 0,
            },
            Q1TexCoord {
                on_seam: false,
                s: 1,
                t: 0,
            },
            Q1TexCoord {
                on_seam: false,
                s: 0,
                t: 1,
            },
        ],
        triangles: vec![Q1Triangle {
            front: true,
            vertices: [0, 1, 2],
        }],
        frames: vec![Q1AliasFrameSet::Single {
            frame: Q1AliasFrame {
                name: "idle".to_string(),
                bounds: BoundsF64 {
                    min: FmtVec3 {
                        x: -10.0,
                        y: -10.0,
                        z: 0.0,
                    },
                    max: FmtVec3 {
                        x: 10.0,
                        y: 10.0,
                        z: 20.0,
                    },
                },
                origin: Vec3::default(),
                vertices: vec![
                    ModelVertex {
                        position: Vec3 {
                            x: 0.0,
                            y: -8.0,
                            z: 4.0,
                        },
                        normal: up,
                    },
                    ModelVertex {
                        position: Vec3 {
                            x: 0.0,
                            y: 8.0,
                            z: 4.0,
                        },
                        normal: up,
                    },
                    ModelVertex {
                        position: Vec3 {
                            x: 0.0,
                            y: 0.0,
                            z: 18.0,
                        },
                        normal: up,
                    },
                ],
                compressed_bounds: [packed_zero, packed_zero],
                compressed_vertices: vec![packed_zero; 3],
            },
        }],
    };
    let q1_entity = SceneEntity {
        opacity: 1.0,
        actor_slot: None,
        resource_id: "progs/soldier.mdl".to_string(),
        model: DecodedModel::Q1Mdl {
            model: &mdl,
            replacement: None,
        },
        transform: ModelTransform {
            origin: Vec3 {
                x: 0.0,
                y: 0.0,
                z: 24.0,
            },
            axis: identity_axis.clone(),
            scale: Vec3 {
                x: 1.0,
                y: 1.0,
                z: 1.0,
            },
        },
        previous_origin: Vec3 {
            x: 0.0,
            y: 0.0,
            z: 24.0,
        },
        pose: EntityPose::Frame {
            frame: 0,
            previous_frame: 0,
            back_lerp: 0.0,
        },
        skin: 0,
        color: Vec4 {
            x: 1.0,
            y: 1.0,
            z: 1.0,
            w: 1.0,
        },
        shader_time: 0.0,
        flags: EntityFlags::Q1 { bits: 0 },
        lighting_origin: Vec3 {
            x: 0.0,
            y: 0.0,
            z: 24.0,
        },
        attachments: Vec::new(),
    };

    let mut q1_renderer = SceneModelRenderer::new(
        ModelRenderProvider {
            family: GameFamily::Q1,
            model_policy: None,
            palette: Some(palette.clone()),
            textures: textures.clone(),
            shaders: Box::new(TestShaders::new(textures.white.image.ordinal)),
        },
        RendererWorld {
            sampler: make_sampler(),
            map_kind: 3,
            fog_entries: Vec::new(),
            white_image,
            fog_image,
        },
    );
    let q1_opts_default = ModelSourceOptions {
        planar_shadow: true,
        ..ModelSourceOptions::default()
    };
    q1_renderer
        .preload(std::slice::from_ref(&q1_entity), &q1_opts_default)
        .expect("preload q1");
    let q1_input = ModelViewInput {
        camera: camera.clone(),
        time: 0.0,
        q1_styles: None,
        q2_styles: None,
        lights: &[],
        q3_lights: &[],
        q2_fragment_lights: None,
        q2_shadow_atlas: None,
        world_space_batches: false,
        identity_light: Some(1.0),
        model_shadows: None,
        no_world_model: false,
    };
    let prepared_q1 = q1_renderer
        .prepare(&q1_entity, &q1_input, &q1_opts_default)
        .expect("prepare q1");
    let groups_default = q1_renderer
        .draw_groups(&prepared_q1, &q1_input, &q1_opts_default)
        .expect("draw q1 default");
    let batches_default = scene_model_batches(&groups_default);
    assert!(
        batches_default.len() >= 2,
        "planar_shadow must emit model batch + planar shadow batch"
    );
    // (b) default overbright_models is 1.0x (`BatchLighting::Vertex`)
    assert_eq!(batches_default[0].lighting, BatchLighting::Vertex);
    // (a) planar shadow batch properties
    let shadow_batch = batches_default.last().expect("shadow batch");
    assert_eq!(shadow_batch.state.polygon_offset, Some((-1.0, -2.0)));
    assert!(!shadow_batch.state.depth_write);
    assert_eq!(shadow_batch.state.cull, CullMode::Front);
    assert_eq!(shadow_batch.state.blend_source, BlendFactor::SrcAlpha);
    assert_eq!(
        shadow_batch.state.blend_destination,
        BlendFactor::OneMinusSrcAlpha
    );
    match &*shadow_batch.texture {
        TextureBinding::BindImage { image } => assert_eq!(image.ordinal, white_image.ordinal),
        other => panic!("expected white_image binding on planar shadow, got {other:?}"),
    }
    match &shadow_batch.texturing {
        BatchTexturing::Single { vertices } => {
            assert_eq!(vertices.len(), 3);
            for v in vertices {
                assert_eq!(v.color.x, 0.0);
                assert_eq!(v.color.y, 0.0);
                assert_eq!(v.color.z, 0.0);
                assert!((v.color.w - 0.5).abs() < 1e-6);
            }
        }
        other => panic!("expected Single texturing on planar shadow, got {other:?}"),
    }

    // (b) opt-in overbright_models: Some(true) -> BatchLighting::VertexOverbright { scale: 2.0 }
    let q1_opts_overbright = ModelSourceOptions {
        overbright_models: Some(true),
        ..ModelSourceOptions::default()
    };
    let groups_overbright = q1_renderer
        .draw_groups(&prepared_q1, &q1_input, &q1_opts_overbright)
        .expect("draw q1 overbright");
    let batches_overbright = scene_model_batches(&groups_overbright);
    assert_eq!(
        batches_overbright[0].lighting,
        BatchLighting::VertexOverbright { scale: 2.0 }
    );

    // (c) BatchLighting::Q2ModelShadow occlusion attachment when Q2 fragment lights + atlas provided
    let ident_m34 = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0];
    let q2_iqm = DecodedIqmModel {
        source: "models/monsters/soldier/tris.iqm".to_string(),
        version: 2,
        flags: 0,
        meshes: vec![IqmMesh {
            name: "body".to_string(),
            material: "models/monsters/soldier/skin".to_string(),
            first_vertex: 0,
            num_vertexes: 3,
            first_triangle: 0,
            num_triangles: 1,
        }],
        positions: vec![
            FmtVec3 {
                x: 0.0,
                y: -8.0,
                z: 0.0,
            },
            FmtVec3 {
                x: 0.0,
                y: 8.0,
                z: 0.0,
            },
            FmtVec3 {
                x: 0.0,
                y: 0.0,
                z: 16.0,
            },
        ],
        tex_coords: vec![[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]],
        normals: vec![
            FmtVec3 {
                x: -1.0,
                y: 0.0,
                z: 0.0,
            };
            3
        ],
        tangents: Vec::new(),
        blend_indexes: vec![[0, 0, 0, 0]; 3],
        blend_weights: vec![[1.0, 0.0, 0.0, 0.0]; 3],
        colors: Vec::new(),
        triangles: vec![[0, 1, 2]],
        joints: vec![IqmJoint {
            name: "root".to_string(),
            parent: -1,
            translate: FmtVec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            rotate: FmtVec4 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
                w: 1.0,
            },
            scale: FmtVec3 {
                x: 1.0,
                y: 1.0,
                z: 1.0,
            },
            bind_matrix: ident_m34,
            inverse_bind_matrix: ident_m34,
        }],
        frame_poses: vec![vec![IqmJointPose {
            translate: FmtVec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            rotate: FmtVec4 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
                w: 1.0,
            },
            scale: FmtVec3 {
                x: 1.0,
                y: 1.0,
                z: 1.0,
            },
        }]],
        animations: Vec::new(),
        bounds: Vec::new(),
        comment: String::new(),
    };
    let q2_entity = SceneEntity {
        opacity: 1.0,
        actor_slot: None,
        resource_id: "models/monsters/soldier/tris.iqm".to_string(),
        model: DecodedModel::Iqm(&q2_iqm),
        transform: ModelTransform {
            origin: Vec3 {
                x: 0.0,
                y: 0.0,
                z: 24.0,
            },
            axis: identity_axis.clone(),
            scale: Vec3 {
                x: 1.0,
                y: 1.0,
                z: 1.0,
            },
        },
        previous_origin: Vec3 {
            x: 0.0,
            y: 0.0,
            z: 24.0,
        },
        pose: EntityPose::Frame {
            frame: 0,
            previous_frame: 0,
            back_lerp: 0.0,
        },
        skin: 0,
        color: Vec4 {
            x: 1.0,
            y: 1.0,
            z: 1.0,
            w: 1.0,
        },
        shader_time: 0.0,
        flags: EntityFlags::Q2 { bits: 0 },
        lighting_origin: Vec3 {
            x: 0.0,
            y: 0.0,
            z: 24.0,
        },
        attachments: Vec::new(),
    };
    let q2_opts = ModelSourceOptions::default();
    q1_renderer
        .preload(std::slice::from_ref(&q2_entity), &q2_opts)
        .expect("preload q2 in same renderer");
    let frag_lights = [Q2FragmentLight {
        origin: Vec3 {
            x: -24.0,
            y: 0.0,
            z: 48.0,
        },
        radius: 256.0,
        color: Vec3 {
            x: 1.0,
            y: 0.9,
            z: 0.8,
        },
        scale: 1.0,
        cone: None,
        fraction: Some(Vec3 {
            x: 0.5,
            y: 0.5,
            z: 0.5,
        }),
        shadow: Q2ShadowProjection::Point {
            atlas_rect: Vec4 {
                x: 0.0,
                y: 0.0,
                z: 0.5,
                w: 0.5,
            },
        },
    }];
    let atlas = Q2ShadowAtlas {
        id: 99,
        texel_size: 1.0 / 512.0,
        near_plane: 1.0,
    };
    let q2_input = ModelViewInput {
        q2_fragment_lights: Some(&frag_lights),
        q2_shadow_atlas: Some(atlas),
        ..q1_input
    };
    let prepared_q2 = q1_renderer
        .prepare(&q2_entity, &q2_input, &q2_opts)
        .expect("prepare q2");
    let groups_q2 = q1_renderer
        .draw_groups(&prepared_q2, &q2_input, &q2_opts)
        .expect("draw q2");
    let batches_q2 = scene_model_batches(&groups_q2);
    match &batches_q2[0].lighting {
        BatchLighting::Q2ModelShadow {
            world_positions,
            lights,
            shade_scale,
            atlas: bound_atlas,
        } => {
            assert_eq!(world_positions.len(), 3);
            assert!(!lights.is_empty());
            assert!(*shade_scale > 0.0);
            assert_eq!(bound_atlas.id, 99);
        }
        other => panic!("expected BatchLighting::Q2ModelShadow, got {other:?}"),
    }

    // (d) Q3 model_shadow_groups (stencil mode 2 & projection mode 3) + prepare_shadow_casters
    let md3 = DecodedMd3Model {
        source: "models/players/sarge/lower.md3".to_string(),
        byte_length: 0,
        name: "lower".to_string(),
        flags: 0,
        skin_count: 1,
        frames: vec![Md3Frame {
            bounds: Bounds {
                min: Vec3 {
                    x: -16.0,
                    y: -16.0,
                    z: 0.0,
                },
                max: Vec3 {
                    x: 16.0,
                    y: 16.0,
                    z: 32.0,
                },
            },
            origin: Vec3::default(),
            radius: 32.0,
            name: "idle".to_string(),
        }],
        tags: vec![Vec::new()],
        surfaces: vec![Md3Surface {
            name: "body".to_string(),
            flags: 0,
            shaders: vec![Md3Shader {
                name: "models/test/body".to_string(),
                index: 0,
            }],
            triangles: vec![
                Md3Triangle { indices: [0, 1, 2] },
                Md3Triangle { indices: [0, 2, 3] },
                Md3Triangle { indices: [0, 3, 1] },
                Md3Triangle { indices: [1, 3, 2] },
            ],
            tex_coords: vec![
                Vec2 { x: 0.0, y: 0.0 },
                Vec2 { x: 1.0, y: 0.0 },
                Vec2 { x: 0.5, y: 1.0 },
                Vec2 { x: 0.5, y: 0.5 },
            ],
            frames: vec![vec![
                Md3Vertex {
                    position: Vec3 {
                        x: -8.0,
                        y: -8.0,
                        z: 0.0,
                    },
                    normal: Vec3 {
                        x: 0.0,
                        y: 0.0,
                        z: -1.0,
                    },
                },
                Md3Vertex {
                    position: Vec3 {
                        x: 8.0,
                        y: -8.0,
                        z: 0.0,
                    },
                    normal: Vec3 {
                        x: 1.0,
                        y: 0.0,
                        z: 0.0,
                    },
                },
                Md3Vertex {
                    position: Vec3 {
                        x: 0.0,
                        y: 8.0,
                        z: 0.0,
                    },
                    normal: Vec3 {
                        x: 0.0,
                        y: 1.0,
                        z: 0.0,
                    },
                },
                Md3Vertex {
                    position: Vec3 {
                        x: 0.0,
                        y: 0.0,
                        z: 16.0,
                    },
                    normal: Vec3 {
                        x: 0.0,
                        y: 0.0,
                        z: 1.0,
                    },
                },
            ]],
        }],
    };
    let q3_entity = SceneEntity {
        opacity: 1.0,
        actor_slot: None,
        resource_id: "models/players/sarge/lower.md3".to_string(),
        model: DecodedModel::Q3Md3(&md3),
        transform: ModelTransform {
            origin: Vec3 {
                x: 40.0,
                y: 12.0,
                z: 24.0,
            },
            axis: identity_axis,
            scale: Vec3 {
                x: 1.0,
                y: 1.0,
                z: 1.0,
            },
        },
        previous_origin: Vec3 {
            x: 40.0,
            y: 12.0,
            z: 24.0,
        },
        pose: EntityPose::Frame {
            frame: 0,
            previous_frame: 0,
            back_lerp: 0.0,
        },
        skin: 0,
        color: Vec4 {
            x: 1.0,
            y: 1.0,
            z: 1.0,
            w: 1.0,
        },
        shader_time: 0.0,
        flags: EntityFlags::Q3 { bits: 256 },
        lighting_origin: Vec3 {
            x: 40.0,
            y: 12.0,
            z: 24.0,
        },
        attachments: Vec::new(),
    };
    let mut q3_renderer = SceneModelRenderer::new(
        ModelRenderProvider {
            family: GameFamily::Q3,
            model_policy: None,
            palette: Some(palette),
            textures: textures.clone(),
            shaders: Box::new(TestShaders::new(textures.white.image.ordinal)),
        },
        RendererWorld {
            sampler: make_sampler(),
            map_kind: 2,
            fog_entries: Vec::new(),
            white_image,
            fog_image,
        },
    );
    let q3_opts = ModelSourceOptions::default();
    q3_renderer
        .preload(std::slice::from_ref(&q3_entity), &q3_opts)
        .expect("preload q3");
    let q3_stencil_input = ModelViewInput {
        camera: camera.clone(),
        time: 0.0,
        q1_styles: None,
        q2_styles: None,
        lights: &[],
        q3_lights: &[],
        q2_fragment_lights: None,
        q2_shadow_atlas: None,
        world_space_batches: false,
        identity_light: Some(1.0),
        model_shadows: Some(2),
        no_world_model: false,
    };
    let prepared_q3 = q3_renderer
        .prepare(&q3_entity, &q3_stencil_input, &q3_opts)
        .expect("prepare q3");
    let groups_stencil = q3_renderer
        .draw_groups(&prepared_q3, &q3_stencil_input, &q3_opts)
        .expect("draw q3 stencil");
    let stencil_vol = groups_stencil
        .iter()
        .flat_map(|g| g.operations.iter())
        .find_map(|op| match op {
            RenderOperation::ShadowVolume(vol) => Some(vol),
            _ => None,
        })
        .expect("r_shadows 2 must emit a ShadowVolume group");
    assert_eq!(stencil_vol.white_image.ordinal, white_image.ordinal);
    assert!(!stencil_vol.positions.is_empty());
    assert!(!stencil_vol.indices.is_empty());

    let q3_proj_input = ModelViewInput {
        model_shadows: Some(3),
        ..q3_stencil_input
    };
    let groups_proj = q3_renderer
        .draw_groups(&prepared_q3, &q3_proj_input, &q3_opts)
        .expect("draw q3 projection shadow");
    assert!(
        groups_proj.len() >= 2,
        "r_shadows 3 with RF_SHADOW_PLANE must emit model + projectionShadow group"
    );

    let casters = q3_renderer
        .prepare_shadow_casters(std::slice::from_ref(&q3_entity), &q3_proj_input, &q3_opts)
        .expect("prepare_shadow_casters");
    assert_eq!(casters.len(), 1);
    assert!(!casters[0].meshes.is_empty());
    // Vertices in shadow caster must be world-transformed around origin (40, 12, 24).
    let avg_x: f32 = casters[0].meshes[0]
        .positions
        .iter()
        .map(|v| v.x)
        .sum::<f32>()
        / casters[0].meshes[0].positions.len() as f32;
    assert!(
        (avg_x - 40.0).abs() < 4.0,
        "shadow caster vertices must be world-transformed around entity origin x=40, got avg_x={avg_x}"
    );
}
