// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 rerelease flare fan (port of `src/render/scene/flare.ts`, adapted
//! from q2repro tess.c). All math is f32 with per-operation rounding.

use crate::submissions::{
    AlphaTest, BatchLighting, BatchPrimitive, BatchSpace, BatchTexturing, BlendFactor, CullMode,
    DepthTest, DrawBatch, RenderState, RenderVertex, RendererImage, TextureBinding,
};
use crate::view::{create_view_projector, SceneCamera};
use quake_contracts::math::{Vec2, Vec3, Vec4};
use quake_core::math::{add3, cross3, dot3, length3, normalize3, scale3, sub3, vec3};
use std::collections::HashMap;
use std::rc::Rc;

/// `SceneFlare` in `contracts/flare.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct SceneFlare {
    pub fade_start: f32,
    pub fade_end: f32,
    pub scale: f32,
    pub color: Vec3,
    pub rim_color: Option<Vec3>,
    pub lock_angle: bool,
}

/// `MaterialVertex` in `materials/geometry.ts` (flare-relevant subset).
#[derive(Clone, Debug, PartialEq)]
pub struct FlareVertex {
    pub position: Vec3,
    pub normal: Vec3,
    pub tex_coord: [f32; 2],
    pub lightmap_coord: [f32; 2],
    pub color: Vec4,
}

/// `MaterialGeometry` in `materials/geometry.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct FlareGeometry {
    pub vertices: Vec<FlareVertex>,
    pub indices: Vec<usize>,
}

/// `defaultFlareImage` in `render/scene/flare.ts`.
pub fn default_flare_image(path: &str) -> bool {
    let name = path.to_lowercase().replace('\\', "/");
    name == "misc/flare.tga" || name.starts_with("sprites/psx_flare")
}

/// `flareGeometry` in `render/scene/flare.ts`.
pub fn flare_geometry(
    flare: &SceneFlare,
    origin: Vec3,
    camera: &SceneCamera,
    image_path: &str,
) -> FlareGeometry {
    let empty = || FlareGeometry {
        vertices: Vec::new(),
        indices: Vec::new(),
    };
    let delta = sub3(origin, camera.origin);
    let distance = length3(delta);
    if distance < flare.fade_start {
        return empty();
    }
    let fraction = if distance >= flare.fade_end {
        1.0
    } else {
        (distance - flare.fade_start) / (flare.fade_end - flare.fade_start)
    };
    let standard = default_flare_image(image_path);
    let size = (if standard { 50.0 } else { 25.0 }) * flare.scale;
    let direction = normalize3(delta);
    let rotated = vec3(direction.z, -direction.x, direction.y);
    let right = if flare.lock_angle {
        scale3(camera.axis.left, -1.0)
    } else {
        normalize3(sub3(rotated, scale3(direction, dot3(rotated, direction))))
    };
    let up = if flare.lock_angle {
        camera.axis.up
    } else {
        cross3(right, direction)
    };
    let alpha = ((if standard { 160.0 } else { 128.0 }) * fraction) as i64 as f32;
    let vertex = |horizontal: f32, vertical: f32, s: f32, t: f32, color: Vec3| FlareVertex {
        position: add3(
            origin,
            add3(
                scale3(right, horizontal * size),
                scale3(up, vertical * size),
            ),
        ),
        normal: scale3(direction, -1.0),
        tex_coord: [s, t],
        lightmap_coord: [0.0, 0.0],
        color: Vec4 {
            x: color.x,
            y: color.y,
            z: color.z,
            w: alpha,
        },
    };
    let rim = flare.rim_color.unwrap_or(flare.color);
    FlareGeometry {
        vertices: vec![
            vertex(0.0, 0.0, 0.5, 0.5, flare.color),
            vertex(-1.0, -1.0, 0.0, 1.0, rim),
            vertex(-1.0, 1.0, 0.0, 0.0, rim),
            vertex(1.0, 1.0, 1.0, 0.0, rim),
            vertex(1.0, -1.0, 1.0, 1.0, rim),
        ],
        indices: vec![0, 2, 3, 0, 3, 4, 0, 4, 1, 0, 1, 2],
    }
}

/// `prepareFlare` in `render/scene/flare.ts`.
pub fn prepare_flare(
    flare: &SceneFlare,
    origin: Vec3,
    camera: &SceneCamera,
    image: RendererImage,
    image_path: &str,
) -> Result<DrawBatch, String> {
    let geometry = flare_geometry(flare, origin, camera, image_path);
    let project = create_view_projector(camera, None)?;
    Ok(DrawBatch {
        fog: None,
        texture_effect: if default_flare_image(image_path) {
            Some(())
        } else {
            None
        },
        space: BatchSpace::Clip,
        primitive: Rc::new(BatchPrimitive::Triangles),
        indices: geometry.indices.iter().map(|&index| index as u32).collect(),
        texture: Rc::new(TextureBinding::BindImage {
            image: Rc::new(image),
        }),
        state: RenderState {
            blend_source: BlendFactor::SrcAlpha,
            blend_destination: BlendFactor::One,
            depth_test: DepthTest::LessEqual,
            depth_write: false,
            alpha_test: AlphaTest::None,
            cull: CullMode::None,
            depth_range: [0.0, 1.0],
            polygon_offset: None,
        },
        lighting: BatchLighting::Vertex,
        texturing: BatchTexturing::Single {
            vertices: geometry
                .vertices
                .iter()
                .map(|vertex| RenderVertex {
                    position: project.point(vertex.position),
                    tex_coord: Vec2 {
                        x: vertex.tex_coord[0],
                        y: vertex.tex_coord[1],
                    },
                    color: Vec4 {
                        x: vertex.color.x / 255.0,
                        y: vertex.color.y / 255.0,
                        z: vertex.color.z / 255.0,
                        w: vertex.color.w / 255.0,
                    },
                })
                .collect(),
        },
    })
}

/// Per-flare temporal visibility/fade state matching Q3 `tr_flares.c` (`flare_t`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Q3FlareState {
    pub visible: bool,
    pub fade_time: f64,
    pub draw_intensity: f32,
}

impl Default for Q3FlareState {
    fn default() -> Self {
        Self {
            visible: false,
            fade_time: -2.0,
            draw_intensity: 0.0,
        }
    }
}

/// Tracks depth-tested Q3 lens flare visibility and smooth `r_flareFade`
/// intensity transitions across frames (`tr_flares.c` `RB_TestFlare`).
#[derive(Clone, Debug, Default)]
pub struct Q3FlareTracker {
    states: HashMap<usize, Q3FlareState>,
    /// Fade rate in intensity-per-second (`r_flareFade`, Q3 default = 7.0).
    pub flare_fade_rate: f64,
}

impl Q3FlareTracker {
    pub fn new(flare_fade_rate: f64) -> Self {
        Self {
            states: HashMap::new(),
            flare_fade_rate: if flare_fade_rate.is_finite() && flare_fade_rate > 0.0 {
                flare_fade_rate
            } else {
                7.0
            },
        }
    }

    /// Test a flare's projected window depth `[0, 1]` against the depth buffer
    /// sample at its screen pixel (`depth_sample`), updating smooth fade
    /// intensity and returning the resulting `draw_intensity` in `[0.0, 1.0]`.
    pub fn test_depth(
        &mut self,
        flare_id: usize,
        flare_window_depth: f32,
        buffer_depth_sample: f32,
        time_seconds: f64,
    ) -> f32 {
        // Small bias so flares sitting directly on a light brush aren't self-occluded.
        let visible = flare_window_depth.is_finite()
            && buffer_depth_sample.is_finite()
            && (flare_window_depth - buffer_depth_sample) <= 0.002;
        self.update_visibility(flare_id, visible, time_seconds)
    }

    /// Update fade state for a flare whose visibility has already been tested
    /// (e.g. via eye-space Z comparison `(-eye_z - -screen_z) < 24.0` or ray trace).
    pub fn update_visibility(&mut self, flare_id: usize, visible: bool, time_seconds: f64) -> f32 {
        let state = self.states.entry(flare_id).or_insert(Q3FlareState {
            visible: false,
            fade_time: time_seconds - 2.0,
            draw_intensity: 0.0,
        });
        let rate = self.flare_fade_rate;
        let fade = if visible {
            if !state.visible {
                state.visible = true;
                state.fade_time = time_seconds - 0.001;
            }
            ((time_seconds - state.fade_time) * rate).clamp(0.0, 1.0)
        } else {
            if state.visible {
                state.visible = false;
                state.fade_time = time_seconds - 0.001;
            }
            (1.0 - (time_seconds - state.fade_time) * rate).clamp(0.0, 1.0)
        };
        state.draw_intensity = fade as f32;
        state.draw_intensity
    }

    pub fn intensity(&self, flare_id: usize) -> f32 {
        self.states
            .get(&flare_id)
            .map_or(0.0, |state| state.draw_intensity)
    }

    pub fn clear(&mut self) {
        self.states.clear();
    }
}

/// Build an additive Q3 lens-flare billboard batch (`tr_flares.c` `RB_RenderFlare`).
///
/// When `depth_tested` is `true` (visibility already verified against the depth
/// buffer via [`Q3FlareTracker`]), the flare renders with `DepthTest::Always`
/// so its glow blooms cleanly over adjacent wall corners without clipping.
pub fn prepare_q3_flare_billboard(
    origin: Vec3,
    color: Vec3,
    normal: Option<Vec3>,
    draw_intensity: f32,
    camera: &SceneCamera,
    image: RendererImage,
    depth_range: [f64; 2],
    depth_tested: bool,
) -> Result<Option<DrawBatch>, String> {
    if !draw_intensity.is_finite() || draw_intensity <= 0.001 {
        return Ok(None);
    }
    let delta = sub3(origin, camera.origin);
    let forward_dist = dot3(delta, camera.axis.forward);
    if forward_dist <= 8.0 || forward_dist >= 4096.0 {
        return Ok(None);
    }
    let dist = length3(delta).max(1.0);
    let to_cam = scale3(delta, -1.0 / dist);
    let facing = match normal {
        Some(n) if length3(n) > 0.01 => dot3(to_cam, scale3(n, 1.0 / length3(n))),
        _ => 1.0,
    };
    if facing <= 0.05 {
        return Ok(None);
    }
    let dist_fade = (1.0f32 - (dist / 1600.0)).clamp(0.12, 1.0);
    let intensity = ((facing * 0.75 + 0.25) * dist_fade * 0.65 * draw_intensity).clamp(0.0, 1.0);
    if intensity <= 0.001 {
        return Ok(None);
    }
    let radius = (dist * 0.065).clamp(14.0, 72.0);
    let right = scale3(camera.axis.left, -radius);
    let up = scale3(camera.axis.up, radius);
    let project = create_view_projector(camera, None)?;
    let corners = [
        (add3(sub3(origin, right), up), [0.0f32, 0.0]),
        (add3(add3(origin, right), up), [1.0, 0.0]),
        (sub3(add3(origin, right), up), [1.0, 1.0]),
        (sub3(sub3(origin, right), up), [0.0, 1.0]),
    ];
    let tint = Vec4 {
        x: (color.x * intensity).clamp(0.0, 1.0),
        y: (color.y * intensity).clamp(0.0, 1.0),
        z: (color.z * intensity).clamp(0.0, 1.0),
        w: 1.0,
    };
    let vertices: Vec<RenderVertex> = corners
        .iter()
        .map(|(p, uv)| RenderVertex {
            position: project.point(*p),
            tex_coord: Vec2 { x: uv[0], y: uv[1] },
            color: tint,
        })
        .collect();
    Ok(Some(DrawBatch {
        fog: None,
        texture_effect: None,
        space: BatchSpace::Clip,
        primitive: Rc::new(BatchPrimitive::Triangles),
        indices: vec![0, 1, 2, 0, 2, 3],
        texture: Rc::new(TextureBinding::BindImage {
            image: Rc::new(image),
        }),
        state: RenderState {
            blend_source: BlendFactor::One,
            blend_destination: BlendFactor::One,
            depth_test: if depth_tested {
                DepthTest::Always
            } else {
                DepthTest::LessEqual
            },
            depth_write: false,
            alpha_test: AlphaTest::None,
            cull: CullMode::None,
            depth_range,
            polygon_offset: None,
        },
        lighting: BatchLighting::Vertex,
        texturing: BatchTexturing::Single { vertices },
    }))
}

/// Build an additive Q3 sun billboard (`tr_sky.c` `RB_DrawSun`) rendered at the
/// far depth plane (`depth_range = [1.0, 1.0]`) along `sun_direction`.
pub fn prepare_q3_sun_flare(
    sun_direction: Vec3,
    sun_color: Vec3,
    sun_size: f32,
    camera: &SceneCamera,
    image: RendererImage,
) -> Result<Option<DrawBatch>, String> {
    let dir_len = length3(sun_direction);
    if !dir_len.is_finite() || dir_len < 1e-5 {
        return Ok(None);
    }
    let dir = scale3(sun_direction, 1.0 / dir_len);
    // Skip when sun is completely behind the camera.
    if dot3(dir, camera.axis.forward) <= -0.25 {
        return Ok(None);
    }
    let p10 = camera.projection[10];
    let p14 = camera.projection[14];
    let inferred_far = if (p10 + 1.0).abs() > 1e-6 {
        (p14 / (p10 + 1.0)).abs()
    } else {
        4096.0
    };
    let far = if inferred_far.is_finite() && inferred_far >= 256.0 {
        inferred_far.min(65536.0)
    } else {
        4096.0
    };
    let dist = far / 1.75;
    let size = dist
        * if sun_size.is_finite() && sun_size > 0.0 {
            sun_size
        } else {
            0.4
        };
    let origin = add3(camera.origin, scale3(dir, dist));
    let up_ref = if dir.z.abs() < 0.9 {
        vec3(0.0, 0.0, 1.0)
    } else {
        vec3(1.0, 0.0, 0.0)
    };
    let v1 = scale3(normalize3(cross3(dir, up_ref)), size);
    let v2 = scale3(normalize3(cross3(dir, v1)), size);
    let project = create_view_projector(camera, None)?;
    let tint = Vec4 {
        x: sun_color.x.clamp(0.0, 1.0),
        y: sun_color.y.clamp(0.0, 1.0),
        z: sun_color.z.clamp(0.0, 1.0),
        w: 1.0,
    };
    let corners = [
        (sub3(sub3(origin, v1), v2), [0.0f32, 0.0]),
        (sub3(add3(origin, v1), v2), [0.0, 1.0]),
        (add3(add3(origin, v1), v2), [1.0, 1.0]),
        (add3(sub3(origin, v1), v2), [1.0, 0.0]),
    ];
    let vertices: Vec<RenderVertex> = corners
        .iter()
        .map(|(p, uv)| RenderVertex {
            position: project.point(*p),
            tex_coord: Vec2 { x: uv[0], y: uv[1] },
            color: tint,
        })
        .collect();
    Ok(Some(DrawBatch {
        fog: None,
        texture_effect: None,
        space: BatchSpace::Clip,
        primitive: Rc::new(BatchPrimitive::Triangles),
        indices: vec![0, 1, 2, 0, 2, 3],
        texture: Rc::new(TextureBinding::BindImage {
            image: Rc::new(image),
        }),
        state: RenderState {
            blend_source: BlendFactor::One,
            blend_destination: BlendFactor::One,
            depth_test: DepthTest::LessEqual,
            depth_write: false,
            alpha_test: AlphaTest::None,
            cull: CullMode::None,
            depth_range: [1.0, 1.0],
            polygon_offset: None,
        },
        lighting: BatchLighting::Vertex,
        texturing: BatchTexturing::Single { vertices },
    }))
}
