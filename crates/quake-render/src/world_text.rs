// SPDX-License-Identifier: GPL-2.0-or-later
//! World-space text placement (port of `src/render/scene/world-text.ts` and
//! the `WorldText` contract/store in `src/text/world.ts`). Draw batches
//! are produced in the staged submissions shape with projected positions.
use crate::submissions::{
    AlphaTest, BatchLighting, BatchPrimitive, BatchSpace, BatchTexturing, BlendFactor, CullMode,
    DepthTest, DrawBatch, RenderState, RenderVertex, TextureBinding,
};
use crate::text_atlas::{glyph_uv, resolve_text_glyph, TextFontSelection};
use crate::view::{create_view_projector, SceneCamera};
use quake_contracts::math::{Vec2, Vec3, Vec4};
use quake_core::math::{add3, angles_to_axis, dot3, scale3, sub3};
use std::rc::Rc;

/// `WorldText["orientation"]` in `text/world.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum WorldTextOrientation {
    Billboard,
    Fixed { angles: Vec3 },
}

/// `WorldTextInput`/`WorldText` in `text/world.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct WorldText {
    pub text: String,
    pub origin: Vec3,
    pub color: Vec4,
    pub cell_size: f64,
    pub distance_cull_factor: Option<f64>,
    pub orientation: WorldTextOrientation,
    pub depth_test: bool,
    pub font_classic: bool,
    pub content: String,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Lifetime {
    Seconds { expires: f64 },
    Frame { first_frame: Option<i64> },
}

struct Entry {
    text: WorldText,
    lifetime: Lifetime,
}

/// `WorldTextStore` in `text/world.ts`.
#[derive(Default)]
pub struct WorldTextStore {
    entries: Vec<Entry>,
}

impl WorldTextStore {
    pub fn new() -> WorldTextStore {
        WorldTextStore {
            entries: Vec::new(),
        }
    }

    /// `submit` in `text/world.ts`.
    pub fn submit(
        &mut self,
        text: WorldText,
        now_seconds: f64,
        lifetime_seconds: f64,
    ) -> Result<(), String> {
        let mut values = vec![
            now_seconds,
            lifetime_seconds,
            text.cell_size,
            text.origin.x as f64,
            text.origin.y as f64,
            text.origin.z as f64,
            text.color.x as f64,
            text.color.y as f64,
            text.color.z as f64,
            text.color.w as f64,
        ];
        if let Some(factor) = text.distance_cull_factor {
            values.push(factor);
        }
        if let WorldTextOrientation::Fixed { angles } = text.orientation {
            values.extend_from_slice(&[angles.x as f64, angles.y as f64, angles.z as f64]);
        }
        if !values.iter().all(|v| v.is_finite()) || lifetime_seconds < 0.0 || text.cell_size <= 0.0
        {
            return Err("Invalid world text geometry or lifetime".to_string());
        }
        self.prune(now_seconds);
        self.entries.push(Entry {
            text,
            lifetime: if lifetime_seconds == 0.0 {
                Lifetime::Frame { first_frame: None }
            } else {
                Lifetime::Seconds {
                    expires: now_seconds + lifetime_seconds,
                }
            },
        });
        Ok(())
    }

    /// `snapshot` in `text/world.ts`.
    pub fn snapshot(&mut self, now_seconds: f64, frame: i64) -> Vec<WorldText> {
        self.prune(now_seconds);
        self.entries.retain(|entry| match entry.lifetime {
            Lifetime::Seconds { .. } => true,
            Lifetime::Frame { first_frame: None } => true,
            Lifetime::Frame {
                first_frame: Some(f),
            } => f == frame,
        });
        for entry in &mut self.entries {
            if let Lifetime::Frame { first_frame: None } = entry.lifetime {
                entry.lifetime = Lifetime::Frame {
                    first_frame: Some(frame),
                };
            }
        }
        self.entries
            .iter()
            .map(|entry| entry.text.clone())
            .collect()
    }

    fn prune(&mut self, now_seconds: f64) {
        self.entries.retain(|entry| match entry.lifetime {
            Lifetime::Seconds { expires } => expires > now_seconds,
            Lifetime::Frame { .. } => true,
        });
    }

    /// `clear` in `text/world.ts`.
    pub fn clear(&mut self) {
        self.entries.clear();
    }
}

/// `prepareWorldText` in `render/scene/world-text.ts`.
pub fn prepare_world_text(
    texts: &[WorldText],
    camera: &SceneCamera,
    font_for: &impl Fn(&WorldText) -> TextFontSelection,
    distance_cull_factor: Option<f64>,
) -> Result<Vec<DrawBatch>, String> {
    let project = create_view_projector(camera, None)?;
    let mut batches: Vec<DrawBatch> = Vec::new();
    for text in texts {
        let depth = dot3(sub3(text.origin, camera.origin), camera.axis.forward);
        if depth <= 0.0 {
            continue;
        }
        if let Some(factor) = distance_cull_factor.or(text.distance_cull_factor) {
            if text.cell_size < depth as f64 * factor {
                continue;
            }
        }
        let selected = font_for(text);
        let font = if text.font_classic {
            let classic = match selected {
                TextFontSelection::Classic { classic, .. } => classic,
                TextFontSelection::Atlas { classic, .. } => classic,
            };
            TextFontSelection::Classic {
                classic,
                unicode: None,
            }
        } else {
            selected
        };
        let axis = match text.orientation {
            WorldTextOrientation::Billboard => camera.axis.clone(),
            WorldTextOrientation::Fixed { angles } => angles_to_axis(angles),
        };
        let right = scale3(axis.left, -text.cell_size as f32);
        let down = scale3(axis.up, -text.cell_size as f32);
        for (row, line) in text.text.split('\n').enumerate() {
            let characters: Vec<char> = line.chars().collect();
            for (column, character) in characters.iter().enumerate() {
                let code = *character as i64;
                let glyph = resolve_text_glyph(&font, code, false)?;
                if !glyph.visible {
                    continue;
                }
                let uv = glyph_uv(&glyph);
                let point = |x: f32, y: f32| {
                    project.point(add3(
                        text.origin,
                        add3(
                            scale3(right, column as f32 - characters.len() as f32 * 0.5 + x),
                            scale3(down, row as f32 + y),
                        ),
                    ))
                };
                let vertices = vec![
                    RenderVertex {
                        position: point(0.0, 0.0),
                        tex_coord: Vec2 {
                            x: uv.s as f32,
                            y: uv.t as f32,
                        },
                        color: text.color,
                    },
                    RenderVertex {
                        position: point(1.0, 0.0),
                        tex_coord: Vec2 {
                            x: uv.s2 as f32,
                            y: uv.t as f32,
                        },
                        color: text.color,
                    },
                    RenderVertex {
                        position: point(1.0, 1.0),
                        tex_coord: Vec2 {
                            x: uv.s2 as f32,
                            y: uv.t2 as f32,
                        },
                        color: text.color,
                    },
                    RenderVertex {
                        position: point(0.0, 1.0),
                        tex_coord: Vec2 {
                            x: uv.s as f32,
                            y: uv.t2 as f32,
                        },
                        color: text.color,
                    },
                ];
                batches.push(DrawBatch {
                    fog: None,
                    texture_effect: None,
                    space: BatchSpace::Clip,
                    primitive: Rc::new(BatchPrimitive::Triangles),
                    indices: vec![0, 1, 2, 0, 2, 3],
                    // Staged image identity: submissions carries ordinals only.
                    texture: Rc::new(TextureBinding::BindImage {
                        image: Rc::new(crate::submissions::RendererImage {
                            ordinal: glyph.atlas.picture.image.ordinal as u32,
                        }),
                    }),
                    state: RenderState {
                        blend_source: BlendFactor::SrcAlpha,
                        blend_destination: BlendFactor::OneMinusSrcAlpha,
                        depth_test: if text.depth_test {
                            DepthTest::LessEqual
                        } else {
                            DepthTest::Always
                        },
                        depth_write: false,
                        alpha_test: AlphaTest::None,
                        cull: CullMode::None,
                        depth_range: [0.0, 1.0],
                        polygon_offset: None,
                    },
                    lighting: BatchLighting::Vertex,
                    texturing: BatchTexturing::Single { vertices },
                });
            }
        }
    }
    Ok(batches)
}
