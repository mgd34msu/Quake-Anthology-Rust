// SPDX-License-Identifier: GPL-2.0-or-later
//! Texture animation, liquids, classic sky and lightmap passes.
//! Port of `src/materials/legacy.ts` (gl_rsurf.c/gl_warp.c).

use crate::materials::geometry::MaterialGeometry;
use crate::materials::lighting::BuiltLightmapEncoding;
use crate::materials::turbulence::source_turbulence;
use crate::resources::ImageLevel;
use crate::submissions::{
    AlphaTest, BatchLighting, BlendFactor, CullMode, DepthTest, RenderState, RendererImage,
    TextureBinding,
};
use crate::vmath::{Vec2f64, Vec3f64, Vec4f64};
use std::collections::HashMap;
use std::rc::Rc;

fn fround(value: f64) -> f64 {
    value as f32 as f64
}

/// JS `ToInt32` (modulo 2^32).
fn to_int32(value: f64) -> i32 {
    if !value.is_finite() {
        return 0;
    }
    let mut remainder = value.trunc() % 4294967296.0;
    if remainder < 0.0 {
        remainder += 4294967296.0;
    }
    (remainder as i64) as i32
}

/// `Q1Material["surface"]` in `materials/legacy.ts`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Q1SurfaceKind {
    Ordinary,
    Sky,
    Water,
    Slime,
    Lava,
    Teleport,
    Fence,
}

/// One animation frame (`Q1Material["animation"]` item).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Q1AnimationFrame {
    pub image: RendererImage,
    pub start_tenths: i64,
    pub end_tenths: i64,
}

/// `SurfaceLighting` in `contracts/render.ts` (staged; only the Q1/Q2
/// facets `legacy.ts` reads).
#[derive(Clone, Debug, PartialEq)]
pub enum SurfaceLighting {
    Unlit,
    Vertex,
    Lightmap {
        image: RendererImage,
        styles: Vec<f64>,
    },
    DecoupledLightmap {
        image: RendererImage,
        styles: Vec<f64>,
    },
}

/// `Q1Material` in `materials/legacy.ts` (via `contracts/render.ts`).
#[derive(Clone, Debug, PartialEq)]
pub struct Q1Material {
    pub name: String,
    pub texture: RendererImage,
    pub lighting: SurfaceLighting,
    pub surface: Q1SurfaceKind,
    pub alpha: f64,
    pub animation: Vec<Q1AnimationFrame>,
    pub alternate_animation: Vec<Q1AnimationFrame>,
}

/// `Q2Material` in `materials/legacy.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2Material {
    pub name: String,
    pub frames: Vec<RendererImage>,
    pub lighting: SurfaceLighting,
    pub surface_flags: f64,
    pub material: String,
    pub flowing: bool,
    pub warp: bool,
    pub alpha: f64,
}

pub fn q1_surface_kind(name: &str) -> Q1SurfaceKind {
    if name.starts_with("sky") {
        return Q1SurfaceKind::Sky;
    }
    if name.starts_with('{') {
        return Q1SurfaceKind::Fence;
    }
    if !name.starts_with('*') {
        return Q1SurfaceKind::Ordinary;
    }
    if name.starts_with("*lava") {
        return Q1SurfaceKind::Lava;
    }
    if name.starts_with("*slime") {
        return Q1SurfaceKind::Slime;
    }
    if name.starts_with("*tele") {
        return Q1SurfaceKind::Teleport;
    }
    Q1SurfaceKind::Water
}

pub fn create_q1_material(
    name: &str,
    texture: RendererImage,
    lighting: SurfaceLighting,
    alpha: Option<f64>,
    animation: Vec<Q1AnimationFrame>,
    alternate_animation: Vec<Q1AnimationFrame>,
) -> Q1Material {
    Q1Material {
        name: name.to_string(),
        texture,
        lighting,
        surface: q1_surface_kind(name),
        alpha: alpha.unwrap_or(1.0),
        animation,
        alternate_animation,
    }
}

/// Second UTF-16 code unit of `name`, uppercased (`charCodeAt(1)` after
/// `toUpperCase`); `NaN` when absent.
fn second_code_unit(name: &str) -> f64 {
    let upper: Vec<u16> = name.to_uppercase().encode_utf16().collect();
    match upper.get(1) {
        Some(code) => *code as f64,
        None => f64::NAN,
    }
}

/** Q1 names +0..+9 and +A..+J form independent two-tenth-second loops. */
pub fn q1_texture_animations(
    name: &str,
    textures: &[(String, RendererImage)],
) -> (Vec<Q1AnimationFrame>, Vec<Q1AnimationFrame>) {
    if !name.starts_with('+') {
        return (Vec::new(), Vec::new());
    }
    let mut primary: HashMap<i64, RendererImage> = HashMap::new();
    let mut alternate: HashMap<i64, RendererImage> = HashMap::new();
    // JS `slice(2)` (skips `+` plus the frame code unit) never throws;
    // `&name[2..]` would panic on short names or non-char-boundaries.
    // Texture names are ASCII in practice; skip two chars to mirror the
    // JS tail comparison.
    fn tail_after_code(name: &str) -> String {
        name.chars().skip(2).collect()
    }
    let name_tail = tail_after_code(name);
    for (texture_name, image) in textures {
        if !texture_name.starts_with('+') || tail_after_code(texture_name) != name_tail {
            continue;
        }
        let code = second_code_unit(texture_name);
        if (48.0..=57.0).contains(&code) {
            primary.insert(code as i64 - 48, *image);
        } else if (65.0..=74.0).contains(&code) {
            alternate.insert(code as i64 - 65, *image);
        } else {
            panic!("Bad Q1 animated texture frame {texture_name}");
        }
    }
    fn sequence(frames: &HashMap<i64, RendererImage>, name: &str) -> Vec<Q1AnimationFrame> {
        let mut result: Vec<Q1AnimationFrame> = Vec::new();
        let count = match frames.keys().max() {
            Some(max) => max + 1,
            None => 0,
        };
        for frame in 0..count {
            let image = match frames.get(&frame) {
                Some(image) => image,
                None => panic!("Missing Q1 animation frame {frame} in {name}"),
            };
            result.push(Q1AnimationFrame {
                image: *image,
                start_tenths: frame * 2,
                end_tenths: (frame + 1) * 2,
            });
        }
        result
    }
    let animation = sequence(&primary, name);
    let alternate_animation = sequence(&alternate, name);
    let code = second_code_unit(name);
    if code >= 65.0 {
        (alternate_animation, animation)
    } else {
        (animation, alternate_animation)
    }
}

pub fn q1_animated_texture(material: &Q1Material, time: f64, alternate: bool) -> RendererImage {
    let frames = if alternate && !material.alternate_animation.is_empty() {
        &material.alternate_animation
    } else {
        &material.animation
    };
    let last = match frames.last() {
        Some(frame) => *frame,
        None => return material.texture,
    };
    let span = last.end_tenths as f64;
    let phase = (((time * 10.0).trunc() % span) + span) % span;
    for frame in frames {
        if phase >= frame.start_tenths as f64 && phase < frame.end_tenths as f64 {
            return frame.image;
        }
    }
    panic!("Broken animation cycle in {}", material.name);
}

pub fn create_q2_material(
    name: &str,
    frames: Vec<RendererImage>,
    lighting: SurfaceLighting,
    surface_flags: f64,
    material: &str,
) -> Q2Material {
    if frames.is_empty() {
        panic!("Q2 material requires at least one texture frame");
    }
    let flags = to_int32(surface_flags);
    Q2Material {
        name: name.to_string(),
        frames,
        lighting,
        surface_flags,
        material: material.to_string(),
        flowing: flags & 64 != 0,
        warp: flags & 8 != 0,
        alpha: if flags & 16 != 0 {
            0.33
        } else if flags & 32 != 0 {
            0.66
        } else {
            1.0
        },
    }
}

pub fn q2_animated_texture(material: &Q2Material, frame: f64) -> RendererImage {
    let len = material.frames.len() as f64;
    let index = ((frame.trunc() % len) + len) % len;
    // JS `frames[NaN]` is `undefined` (NaN/Infinity frame, or empty
    // frames) and throws; Rust `NaN as usize` is 0, so guard explicitly.
    if !index.is_finite() {
        panic!("Broken Q2 animation cycle in {}", material.name);
    }
    match material.frames.get(index as usize) {
        Some(image) => *image,
        None => panic!("Broken Q2 animation cycle in {}", material.name),
    }
}

/// Input UVs are texture-space distances, before dividing by the 64-unit tile.
pub fn liquid_tex_coords(uv: Vec2f64, time: f64, q2: bool, flowing: bool) -> Vec2f64 {
    let scroll = if q2 && flowing {
        -64.0 * (time * 0.5 - (time * 0.5).trunc())
    } else {
        0.0
    };
    Vec2f64 {
        x: fround((uv.x + source_turbulence(uv.y * 0.125 + time, q2) + scroll) / 64.0),
        y: fround((uv.y + source_turbulence(uv.x * 0.125 + time, q2)) / 64.0),
    }
}

pub fn q2_flowing_tex_coords(uv: Vec2f64, time: f64) -> Vec2f64 {
    let scroll = -64.0 * (time / 40.0 - (time / 40.0).trunc());
    Vec2f64 {
        x: uv.x + if scroll == 0.0 { -64.0 } else { scroll },
        y: uv.y,
    }
}

pub fn q1_sky_tex_coords(
    position: Vec3f64,
    view_origin: Vec3f64,
    time: f64,
    overlay: bool,
) -> Vec2f64 {
    let x = position.x - view_origin.x;
    let y = position.y - view_origin.y;
    let z = (position.z - view_origin.z) * 3.0;
    let scale = 378.0 / (x * x + y * y + z * z).sqrt();
    let mut scroll = time * if overlay { 16.0 } else { 8.0 };
    scroll -= (to_int32(scroll) & !127) as f64;
    Vec2f64 {
        x: (scroll + x * scale) / 128.0,
        y: (scroll + y * scale) / 128.0,
    }
}

// --- prepareLegacyMaterialBatches ---

/// `RenderVertex` in `contracts/render.ts`, expanded to f64 (staged;
/// submissions.rs carries the f32 form until contracts land).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LegacyRenderVertex {
    pub position: Vec4f64,
    pub tex_coord: Vec2f64,
    pub color: Vec4f64,
}

/// `MultitextureVertex` in `contracts/render.ts` (staged).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LegacyMultitextureVertex {
    pub base: LegacyRenderVertex,
    pub tex_coord2: Vec2f64,
}

/// `DrawBatch` texturing in `contracts/render.ts` (staged, f64 vertices).
#[derive(Clone, Debug, PartialEq)]
pub enum LegacyBatchTexturing {
    Single {
        vertices: Vec<LegacyRenderVertex>,
    },
    Pair {
        vertices: Vec<LegacyMultitextureVertex>,
        second: Rc<SubmissionTextureBundle>,
    },
}

/// `TextureBundle` in `contracts/render.ts` (staged spelling for the
/// `secondTexture` slot).
#[derive(Clone, Debug, PartialEq)]
pub struct SubmissionTextureBundle {
    pub binding: Rc<TextureBinding>,
    pub environment: crate::submissions::BlendEnvironment,
}

/// `DrawBatch` in `contracts/render.ts`, staged to the facets
/// `prepareLegacyMaterialBatches` emits (triangles, batch fog/space
/// never set by this module).
#[derive(Clone, Debug, PartialEq)]
pub struct LegacyDrawBatch {
    pub fog: Option<crate::submissions::BatchFog>,
    pub indices: Vec<u32>,
    pub texture: Rc<TextureBinding>,
    pub state: RenderState,
    pub lighting: BatchLighting,
    pub texturing: LegacyBatchTexturing,
}

/// `LegacyMaterialDrawContext` in `materials/legacy.ts`.
pub struct LegacyMaterialDrawContext<'a> {
    pub entity_rgba: Option<Vec4f64>,
    pub time: f64,
    pub animation_frame: f64,
    pub alternate_animation: bool,
    pub fullbright: Option<RendererImage>,
    pub q1_fog_active: bool,
    pub q1_lightmap_encoding: BuiltLightmapEncoding,
    /// Uploaded directLightmapPixels result for translucent or fragment-lit lightmaps.
    pub translucent_lightmap: Option<RendererImage>,
    /// Combine opaque diffuse + lightmap into a single multitexture pass when
    /// `translucent_lightmap` (direct RGB lightmap) is provided. Defaults to
    /// `false` so existing two-pass material contracts remain unchanged.
    pub single_pass_lightmaps: bool,
    pub fragment_lighting: Option<BatchLighting>,
    pub cull: CullMode,
    pub depth_range: [f64; 2],
    pub project: &'a dyn Fn(Vec3f64) -> Vec4f64,
}

fn lightmap_image(lighting: &SurfaceLighting) -> Option<RendererImage> {
    match lighting {
        SurfaceLighting::Lightmap { image, .. }
        | SurfaceLighting::DecoupledLightmap { image, .. } => Some(*image),
        _ => None,
    }
}

fn bind_image(image: RendererImage) -> Rc<TextureBinding> {
    Rc::new(TextureBinding::BindImage {
        image: Rc::new(image),
    })
}

fn with_texture_pass(lighting: &BatchLighting) -> BatchLighting {
    match lighting {
        BatchLighting::Q2World { .. } => {
            let mut next = lighting.clone();
            if let BatchLighting::Q2World { pass, .. } = &mut next {
                *pass = crate::submissions::Q2WorldPass::Texture;
            }
            next
        }
        other => other.clone(),
    }
}

fn with_lightmap_pass(lighting: &BatchLighting) -> BatchLighting {
    match lighting {
        BatchLighting::Q2World { .. } => {
            let mut next = lighting.clone();
            if let BatchLighting::Q2World { pass, .. } = &mut next {
                *pass = crate::submissions::Q2WorldPass::Lightmap;
            }
            next
        }
        other => other.clone(),
    }
}

/** Fullbright palette pixels are an unlit alpha-masked pass after lightmaps. */
pub fn prepare_legacy_material_batches(
    material: &LegacyMaterial,
    geometry: &MaterialGeometry,
    context: &LegacyMaterialDrawContext,
) -> Vec<LegacyDrawBatch> {
    if (material.is_q1() && material.q1_surface() == Some(Q1SurfaceKind::Sky))
        || (material.is_q2() && to_int32(material.q2_flags()) & 4 != 0)
    {
        panic!("Sky surfaces require the sky geometry and layer path");
    }
    let image = material.animated_texture(context);
    let tint = context.entity_rgba.unwrap_or(Vec4f64 {
        x: 255.0,
        y: 255.0,
        z: 255.0,
        w: 255.0,
    });
    let alpha = (material.alpha() * tint.w) / 255.0;
    let blended = alpha < 1.0;
    let fence = material.is_q1() && material.q1_surface() == Some(Q1SurfaceKind::Fence);
    let lightmap = lightmap_image(material.lighting());
    let state = RenderState {
        blend_source: if blended {
            BlendFactor::SrcAlpha
        } else {
            BlendFactor::One
        },
        blend_destination: if blended {
            BlendFactor::OneMinusSrcAlpha
        } else {
            BlendFactor::Zero
        },
        depth_test: DepthTest::LessEqual,
        depth_write: !blended,
        alpha_test: if fence {
            AlphaTest::Gt0
        } else {
            AlphaTest::None
        },
        cull: context.cull,
        depth_range: context.depth_range,
        polygon_offset: None,
    };
    // Material-constant terms hoisted out of the per-vertex map.
    let q1_liquid = material.is_q1()
        && matches!(
            material.q1_surface(),
            Some(
                Q1SurfaceKind::Water
                    | Q1SurfaceKind::Slime
                    | Q1SurfaceKind::Lava
                    | Q1SurfaceKind::Teleport
            )
        );
    let q2_warp = material.is_q2() && material.q2_warp();
    let q2_flowing = material.is_q2() && !material.q2_warp() && material.q2_flowing();
    let q2_flow = material.is_q2() && material.q2_flowing();
    // Q2 R_RenderBrushPoly/R_DrawAlphaSurfaces undo texture intensity on unlit brush passes.
    let intensity = if material.is_q2()
        && !matches!(material.lighting(), SurfaceLighting::Vertex)
        && (material.q2_warp() || blended)
    {
        0.5
    } else {
        1.0
    };
    let vertex_lit = matches!(material.lighting(), SurfaceLighting::Vertex);
    let vertices: Vec<LegacyRenderVertex> = geometry
        .vertices
        .iter()
        .map(|vertex| {
            let mut uv = vertex.tex_coord;
            if q1_liquid {
                uv = liquid_tex_coords(uv, context.time, false, false);
            } else if q2_warp {
                uv = liquid_tex_coords(uv, context.time, true, q2_flow);
            } else if q2_flowing {
                uv = q2_flowing_tex_coords(uv, context.time);
            }
            // One color object per vertex, with the same arithmetic order as the
            // previous two-object form.
            let color = if vertex_lit {
                Vec4f64 {
                    x: ((vertex.color.x / 255.0) * tint.x) / 255.0,
                    y: ((vertex.color.y / 255.0) * tint.y) / 255.0,
                    z: ((vertex.color.z / 255.0) * tint.z) / 255.0,
                    w: alpha,
                }
            } else {
                Vec4f64 {
                    x: (intensity * tint.x) / 255.0,
                    y: (intensity * tint.y) / 255.0,
                    z: (intensity * tint.z) / 255.0,
                    w: alpha,
                }
            };
            LegacyRenderVertex {
                position: (context.project)(vertex.position),
                tex_coord: uv,
                color,
            }
        })
        .collect();
    let texture_lighting: BatchLighting = match (&context.fragment_lighting, lightmap) {
        (Some(fragment), None) => with_texture_pass(fragment),
        _ => BatchLighting::Vertex,
    };
    let indices: Vec<u32> = geometry.indices.iter().map(|index| *index as u32).collect();
    let single_pass_lm = lightmap.is_some()
        && (blended
            || context.q1_fog_active
            || (context.single_pass_lightmaps && context.translucent_lightmap.is_some()));
    let mut batches: Vec<LegacyDrawBatch> = Vec::with_capacity(
        1 + usize::from(lightmap.is_some() && !single_pass_lm)
            + usize::from(context.fullbright.is_some()),
    );
    let mut vertices_opt = Some(vertices);
    let mut indices_opt = Some(indices);
    if single_pass_lm {
        let combined_lightmap = match context.translucent_lightmap {
            Some(image) => image,
            None => panic!(
                "Translucent lightmapped surfaces require an uploaded directLightmapPixels image"
            ),
        };
        let batch_indices = if context.fullbright.is_some() {
            indices_opt.as_ref().expect("indices").clone()
        } else {
            indices_opt.take().expect("indices")
        };
        let verts_ref = vertices_opt.as_ref().expect("vertices");
        match &context.fragment_lighting {
            None => {
                let paired: Vec<LegacyMultitextureVertex> = verts_ref
                    .iter()
                    .zip(geometry.vertices.iter())
                    .map(|(vertex, source)| LegacyMultitextureVertex {
                        base: *vertex,
                        tex_coord2: source.lightmap_coord,
                    })
                    .collect();
                batches.push(LegacyDrawBatch {
                    fog: None,
                    indices: batch_indices,
                    texture: bind_image(image),
                    state,
                    lighting: BatchLighting::Vertex,
                    texturing: LegacyBatchTexturing::Pair {
                        vertices: paired,
                        second: Rc::new(SubmissionTextureBundle {
                            binding: bind_image(combined_lightmap),
                            environment: crate::submissions::BlendEnvironment::Modulate,
                        }),
                    },
                });
            }
            Some(fragment) => {
                // Evaluate dynamic lighting on the lightmap before multiplying by base RGB.
                let swapped: Vec<LegacyMultitextureVertex> = verts_ref
                    .iter()
                    .zip(geometry.vertices.iter())
                    .map(|(vertex, source)| LegacyMultitextureVertex {
                        base: LegacyRenderVertex {
                            position: vertex.position,
                            tex_coord: source.lightmap_coord,
                            color: vertex.color,
                        },
                        tex_coord2: vertex.tex_coord,
                    })
                    .collect();
                batches.push(LegacyDrawBatch {
                    fog: None,
                    indices: batch_indices,
                    texture: bind_image(combined_lightmap),
                    state,
                    lighting: with_texture_pass(fragment),
                    texturing: LegacyBatchTexturing::Pair {
                        vertices: swapped,
                        second: Rc::new(SubmissionTextureBundle {
                            binding: bind_image(image),
                            environment: crate::submissions::BlendEnvironment::Modulate,
                        }),
                    },
                });
            }
        }
    } else {
        let need_more_passes = lightmap.is_some() || context.fullbright.is_some();
        let first_indices = if need_more_passes {
            indices_opt.as_ref().expect("indices").clone()
        } else {
            indices_opt.take().expect("indices")
        };
        let first_vertices = if need_more_passes {
            vertices_opt.as_ref().expect("vertices").clone()
        } else {
            vertices_opt.take().expect("vertices")
        };
        batches.push(LegacyDrawBatch {
            fog: None,
            indices: first_indices,
            texture: bind_image(image),
            state,
            lighting: texture_lighting,
            texturing: LegacyBatchTexturing::Single {
                vertices: first_vertices,
            },
        });
        if let Some(lm_img) = lightmap {
            let blend = if material.is_q1()
                && context.q1_lightmap_encoding != BuiltLightmapEncoding::Rgb
                && context.fragment_lighting.is_none()
            {
                (
                    BlendFactor::Zero,
                    if context.q1_lightmap_encoding == BuiltLightmapEncoding::InvertedAlpha {
                        BlendFactor::OneMinusSrcAlpha
                    } else {
                        BlendFactor::OneMinusSrcColor
                    },
                )
            } else {
                (BlendFactor::DstColor, BlendFactor::Zero)
            };
            let lighting = match &context.fragment_lighting {
                None => BatchLighting::Vertex,
                Some(fragment) => with_lightmap_pass(fragment),
            };
            let direct = if material.is_q1() && context.fragment_lighting.is_some() {
                match context.translucent_lightmap {
                    Some(image) => image,
                    None => panic!("Fragment-lit lightmap requires uploaded direct RGB pixels"),
                }
            } else {
                lm_img
            };
            let lm_indices = if context.fullbright.is_some() {
                indices_opt.as_ref().expect("indices").clone()
            } else {
                indices_opt.take().expect("indices")
            };
            let verts_ref = vertices_opt.as_ref().expect("vertices");
            batches.push(LegacyDrawBatch {
                fog: None,
                indices: lm_indices,
                texture: bind_image(direct),
                state: RenderState {
                    blend_source: blend.0,
                    blend_destination: blend.1,
                    depth_test: DepthTest::Equal,
                    depth_write: false,
                    alpha_test: AlphaTest::None,
                    ..state
                },
                lighting,
                texturing: LegacyBatchTexturing::Single {
                    vertices: verts_ref
                        .iter()
                        .zip(geometry.vertices.iter())
                        .map(|(vertex, source)| LegacyRenderVertex {
                            position: vertex.position,
                            tex_coord: source.lightmap_coord,
                            color: Vec4f64 {
                                x: 1.0,
                                y: 1.0,
                                z: 1.0,
                                w: 1.0,
                            },
                        })
                        .collect(),
                },
            });
        }
    }
    if let Some(fullbright) = context.fullbright {
        // Additive blending (One, One) with AlphaTest::None matches QuakeSpasm
        // `r_world.c` `R_DrawTextureChains_Glow` so bilinear filtering against
        // transparent black (0,0,0,0) fullbright mask texels never bleeds a
        // dark halo around glowing pixels.
        let fb_r = (tint.x / 255.0) * alpha;
        let fb_g = (tint.y / 255.0) * alpha;
        let fb_b = (tint.z / 255.0) * alpha;
        let fb_indices = indices_opt
            .take()
            .unwrap_or_else(|| geometry.indices.iter().map(|index| *index as u32).collect());
        let fb_vertices = vertices_opt.take().expect("vertices");
        batches.push(LegacyDrawBatch {
            fog: None,
            indices: fb_indices,
            texture: bind_image(fullbright),
            state: RenderState {
                blend_source: BlendFactor::One,
                blend_destination: BlendFactor::One,
                depth_test: if blended {
                    DepthTest::LessEqual
                } else {
                    DepthTest::Equal
                },
                depth_write: false,
                alpha_test: AlphaTest::None,
                ..state
            },
            lighting: BatchLighting::Vertex,
            texturing: LegacyBatchTexturing::Single {
                vertices: fb_vertices
                    .into_iter()
                    .map(|vertex| LegacyRenderVertex {
                        color: Vec4f64 {
                            x: fb_r,
                            y: fb_g,
                            z: fb_b,
                            w: alpha,
                        },
                        ..vertex
                    })
                    .collect(),
            },
        });
    }
    batches
}

/// `Q1Material | Q2Material` as one enum (TS `Extract` union).
#[derive(Clone, Debug, PartialEq)]
pub enum LegacyMaterial {
    Q1(Q1Material),
    Q2(Q2Material),
}

impl LegacyMaterial {
    pub fn is_q1(&self) -> bool {
        matches!(self, LegacyMaterial::Q1(_))
    }
    pub fn is_q2(&self) -> bool {
        matches!(self, LegacyMaterial::Q2(_))
    }
    pub fn lighting(&self) -> &SurfaceLighting {
        match self {
            LegacyMaterial::Q1(material) => &material.lighting,
            LegacyMaterial::Q2(material) => &material.lighting,
        }
    }
    pub fn alpha(&self) -> f64 {
        match self {
            LegacyMaterial::Q1(material) => material.alpha,
            LegacyMaterial::Q2(material) => material.alpha,
        }
    }
    pub fn q1_surface(&self) -> Option<Q1SurfaceKind> {
        match self {
            LegacyMaterial::Q1(material) => Some(material.surface),
            LegacyMaterial::Q2(_) => None,
        }
    }
    pub fn q2_flags(&self) -> f64 {
        match self {
            LegacyMaterial::Q2(material) => material.surface_flags,
            LegacyMaterial::Q1(_) => 0.0,
        }
    }
    pub fn q2_warp(&self) -> bool {
        match self {
            LegacyMaterial::Q2(material) => material.warp,
            LegacyMaterial::Q1(_) => false,
        }
    }
    pub fn q2_flowing(&self) -> bool {
        match self {
            LegacyMaterial::Q2(material) => material.flowing,
            LegacyMaterial::Q1(_) => false,
        }
    }
    pub fn animated_texture(&self, context: &LegacyMaterialDrawContext) -> RendererImage {
        match self {
            LegacyMaterial::Q1(material) => {
                q1_animated_texture(material, context.time, context.alternate_animation)
            }
            LegacyMaterial::Q2(material) => q2_animated_texture(material, context.animation_frame),
        }
    }
}

// --- splitQ1SkyTexture / splitQ64SkyTexture ---

/// `RenderImage` in `contracts/render.ts` (staged; only the facets
/// `splitQ1SkyTexture`/`splitQ64SkyTexture` read).
#[derive(Clone, Debug, PartialEq)]
pub enum RenderImage {
    Indexed8 {
        levels: Vec<ImageLevel>,
        palette_colors: Vec<u8>,
    },
    Rgba8 {
        levels: Vec<ImageLevel>,
    },
    Depth32f,
}

/// `SkyGeometry` halves from `lite` split helpers.
#[derive(Clone, Debug, PartialEq)]
pub struct SplitSkyTexture {
    pub solid: ImageLevel,
    pub overlay: ImageLevel,
}

fn level_or_panic(levels: &[ImageLevel]) -> &ImageLevel {
    match levels.first() {
        Some(level) => level,
        None => panic!("Q1 sky texture is incomplete"),
    }
}

fn sky_palette_color(colors: &[u8], index: usize) -> (i64, i64, i64) {
    let r = colors.get(index * 3);
    let g = colors.get(index * 3 + 1);
    let b = colors.get(index * 3 + 2);
    match (r, g, b) {
        (Some(r), Some(g), Some(b)) => (*r as i64, *g as i64, *b as i64),
        _ => panic!("Q1 sky palette is incomplete"),
    }
}

/** R_InitSky: the right half is solid; index zero on the left is transparent. */
pub fn split_q1_sky_texture(image: &RenderImage) -> SplitSkyTexture {
    match image {
        RenderImage::Rgba8 { levels } => {
            let level = level_or_panic(levels);
            if level.width != 256 || level.height != 128 {
                panic!("Classic Q1 sky requires a 256x128 texture");
            }
            // Truecolor replacement skies (qdoom) keep the same side-by-side
            // halves; their overlay transparency comes from the image alpha.
            let mut solid = vec![0u8; 128 * 128 * 4];
            let mut overlay = vec![0u8; 128 * 128 * 4];
            for y in 0..128 {
                for x in 0..128 {
                    let src_left = (y * 256 + x) * 4;
                    let src_right = (y * 256 + x + 128) * 4;
                    let dst = (y * 128 + x) * 4;
                    overlay[dst..dst + 4].copy_from_slice(&level.pixels[src_left..src_left + 4]);
                    solid[dst..dst + 4].copy_from_slice(&level.pixels[src_right..src_right + 4]);
                }
            }
            SplitSkyTexture {
                solid: ImageLevel {
                    width: 128,
                    height: 128,
                    pixels: solid,
                },
                overlay: ImageLevel {
                    width: 128,
                    height: 128,
                    pixels: overlay,
                },
            }
        }
        RenderImage::Indexed8 {
            levels,
            palette_colors,
        } => {
            let level = level_or_panic(levels);
            if level.width != 256 || level.height != 128 {
                panic!("Classic Q1 sky requires a 256x128 texture");
            }
            let mut solid = vec![0u8; 128 * 128 * 4];
            let mut overlay = vec![0u8; 128 * 128 * 4];
            let (mut red, mut green, mut blue) = (0i64, 0i64, 0i64);
            for y in 0..128 {
                for x in 0..128 {
                    let index = match level.pixels.get(y * 256 + x + 128) {
                        Some(index) => *index as usize,
                        None => panic!("Q1 sky texture is incomplete"),
                    };
                    let (r, g, b) = sky_palette_color(palette_colors, index);
                    let dst = (y * 128 + x) * 4;
                    solid[dst] = r as u8;
                    solid[dst + 1] = g as u8;
                    solid[dst + 2] = b as u8;
                    solid[dst + 3] = 255;
                    red += r;
                    green += g;
                    blue += b;
                }
            }
            let average = [red / 16384, green / 16384, blue / 16384, 0];
            for y in 0..128 {
                for x in 0..128 {
                    let index = match level.pixels.get(y * 256 + x) {
                        Some(index) => *index as usize,
                        None => panic!("Q1 sky texture is incomplete"),
                    };
                    let dst = (y * 128 + x) * 4;
                    if index == 0 {
                        overlay[dst] = average[0] as u8;
                        overlay[dst + 1] = average[1] as u8;
                        overlay[dst + 2] = average[2] as u8;
                        overlay[dst + 3] = 0;
                    } else {
                        let (r, g, b) = sky_palette_color(palette_colors, index);
                        overlay[dst] = r as u8;
                        overlay[dst + 1] = g as u8;
                        overlay[dst + 2] = b as u8;
                        overlay[dst + 3] = 255;
                    }
                }
            }
            SplitSkyTexture {
                solid: ImageLevel {
                    width: 128,
                    height: 128,
                    pixels: solid,
                },
                overlay: ImageLevel {
                    width: 128,
                    height: 128,
                    pixels: overlay,
                },
            }
        }
        RenderImage::Depth32f => panic!("Classic Q1 sky requires an indexed or RGBA texture"),
    }
}

/** Ironwail Sky_LoadTextureQ64: upper translucent foreground and lower indexed background. */
pub fn split_q64_sky_texture(image: &RenderImage) -> SplitSkyTexture {
    let (level, palette_colors) = match image {
        RenderImage::Indexed8 {
            levels,
            palette_colors,
        } => (
            match levels.first() {
                Some(level) => level,
                None => panic!("Quake64 sky requires two vertically stacked layers"),
            },
            palette_colors,
        ),
        RenderImage::Rgba8 { .. } => panic!("Quake64 sky requires an indexed source image"),
        RenderImage::Depth32f => panic!("Quake64 sky requires an indexed source image"),
    };
    if level.height < 2 || level.height % 2 != 0 {
        panic!("Quake64 sky requires two vertically stacked layers");
    }
    let width = level.width;
    let height = level.height / 2;
    let count = width * height;
    let mut solid = vec![0u8; count * 4];
    let mut overlay = vec![0u8; count * 4];
    for index in 0..count {
        let front = level.pixels.get(index);
        let back = level.pixels.get(count + index);
        let (front, back) = match (front, back) {
            (Some(front), Some(back)) => (*front as usize, *back as usize),
            _ => panic!("Quake64 sky texture is incomplete"),
        };
        for channel in 0..3 {
            let (a, b) = match (
                palette_colors.get(front * 3 + channel),
                palette_colors.get(back * 3 + channel),
            ) {
                (Some(a), Some(b)) => (*a, *b),
                _ => panic!("Quake64 sky palette is incomplete"),
            };
            overlay[index * 4 + channel] = a;
            solid[index * 4 + channel] = b;
        }
        overlay[index * 4 + 3] = 128;
        solid[index * 4 + 3] = 255;
    }
    SplitSkyTexture {
        solid: ImageLevel {
            width,
            height,
            pixels: solid,
        },
        overlay: ImageLevel {
            width,
            height,
            pixels: overlay,
        },
    }
}
