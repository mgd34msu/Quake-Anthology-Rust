// SPDX-License-Identifier: GPL-2.0-or-later
//! Alias-frame selection, interpolation and geometry expansion
//! (port of `formats/q12-model/animation.ts`).
use crate::mdl::ModelVertex;
use crate::q12_common::{at, TimedFrames};
use quake_core::math::Vec2Out;

/// `sampleTimedFrame` in `formats/q12-model/animation.ts`.
pub fn sample_timed_frame<'a, T>(
    frames: &'a TimedFrames<T>,
    time_seconds: f64,
    sync_base: f64,
) -> Result<&'a T, String> {
    if !time_seconds.is_finite() || !sync_base.is_finite() {
        return Err("Animation time must be finite".to_string());
    }
    match frames {
        TimedFrames::Single { frame } => Ok(frame),
        TimedFrames::Group { frames: items } => {
            let Some(last) = items.last() else {
                return Err("Missing group frame 0".to_string());
            };
            let time = time_seconds + sync_base;
            let target = time - (time / last.interval_seconds).trunc() * last.interval_seconds;
            for item in items {
                if item.interval_seconds > target {
                    return Ok(&item.frame);
                }
            }
            Ok(&last.frame)
        }
    }
}


/// `mdlSkinImage` in `formats/q12-model/animation.ts`.
pub fn mdl_skin_image(
    model: &crate::mdl::Q1AliasModel,
    skin: usize,
    palette: Vec<u8>,
    time_seconds: f64,
    sync_base: f64,
) -> Result<crate::palette::IndexedImage, String> {
    let frames = at(&model.skins, skin as i64, "skin")?;
    let pixels = sample_timed_frame(&frames, time_seconds, sync_base)?.clone();
    Ok(crate::palette::IndexedImage {
        levels: vec![crate::palette::ImageLevel {
            width: model.skin_width as usize,
            height: model.skin_height as usize,
        }],
        pixels: vec![pixels],
        palette,
        transparency: crate::palette::PaletteTransparency::Opaque,
        fullbright: Some((224, 255)),
        translation: None,
    })
}

/// `sprFrameImage` in `formats/q12-model/animation.ts`.
pub fn spr_frame_image(
    model: &crate::sprite::Q1SpriteModel,
    frame: usize,
    palette: Vec<u8>,
    time_seconds: f64,
    sync_base: f64,
) -> Result<crate::palette::IndexedImage, String> {
    let frames = at(&model.frames, frame as i64, "sprite frame")?;
    let selected = sample_timed_frame(&frames, time_seconds, sync_base)?;
    Ok(crate::palette::IndexedImage {
        levels: vec![crate::palette::ImageLevel {
            width: selected.width as usize,
            height: selected.height as usize,
        }],
        pixels: vec![selected.pixels.clone()],
        palette,
        transparency: crate::palette::PaletteTransparency::PaletteIndex { index: 255 },
        fullbright: Some((224, 254)),
        translation: None,
    })
}

/// `ModelFrame` alias in `formats/q12-model/animation.ts` (vertices only).
#[derive(Clone, Debug, PartialEq)]
pub struct AliasFrame {
    pub vertices: Vec<ModelVertex>,
}

/// `interpolateAliasFrames` in `formats/q12-model/animation.ts` (no pose cache).
pub fn interpolate_alias_frames(
    current: &AliasFrame,
    previous: &AliasFrame,
    back_lerp: f64,
    previous_origin_delta: quake_core::math::Vec3Out,
) -> Result<Vec<ModelVertex>, String> {
    if !back_lerp.is_finite() || back_lerp < 0.0 || back_lerp > 1.0 {
        return Err("backLerp must be in 0..1".to_string());
    }
    if current.vertices.len() != previous.vertices.len() {
        return Err("Alias poses have different vertex counts".to_string());
    }
    let front_lerp = 1.0 - back_lerp;
    let mut result = Vec::with_capacity(current.vertices.len());
    for (i, vertex) in current.vertices.iter().enumerate() {
        let old = at(&previous.vertices, i as i64, "previous vertex")?;
        result.push(ModelVertex {
            normal: vertex.normal,
            position: quake_core::math::Vec3Out {
                x: (vertex.position.x as f64 * front_lerp
                    + (old.position.x as f64 + previous_origin_delta.x as f64) * back_lerp)
                    as f32,
                y: (vertex.position.y as f64 * front_lerp
                    + (old.position.y as f64 + previous_origin_delta.y as f64) * back_lerp)
                    as f32,
                z: (vertex.position.z as f64 * front_lerp
                    + (old.position.z as f64 + previous_origin_delta.z as f64) * back_lerp)
                    as f32,
            },
        });
    }
    Ok(result)
}

#[cfg(test)]
mod tests;

/// `AliasMeshVertex` in `formats/q12-model/animation.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AliasMeshVertex {
    pub position: quake_core::math::Vec3Out,
    pub normal: quake_core::math::Vec3Out,
    pub tex_coord: Vec2Out,
}

/// `AliasGeometry` in `formats/q12-model/animation.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct AliasGeometry {
    pub vertices: Vec<AliasMeshVertex>,
    pub indices: Vec<i64>,
}

struct Corner {
    vertex: i64,
    tex_coord: Vec2Out,
}

fn pose_geometry(corners: &[Corner], pose: &[ModelVertex]) -> Result<AliasGeometry, String> {
    let mut vertices = Vec::with_capacity(corners.len());
    for corner in corners {
        let vertex = at(pose, corner.vertex, "pose vertex")?;
        vertices.push(AliasMeshVertex {
            position: vertex.position,
            normal: vertex.normal,
            tex_coord: corner.tex_coord,
        });
    }
    let indices: Vec<i64> = (0..corners.len() as i64).collect();
    Ok(AliasGeometry { vertices, indices })
}

/// `buildMdlGeometry` in `formats/q12-model/animation.ts` (no topology cache).
pub fn build_mdl_geometry(
    model: &crate::mdl::Q1AliasModel,
    pose: &[ModelVertex],
) -> Result<AliasGeometry, String> {
    let mut corners: Vec<Corner> = Vec::new();
    for triangle in &model.triangles {
        for vertex_index in triangle.vertices {
            let coordinate = at(
                &model.texture_coordinates,
                vertex_index,
                "texture coordinate",
            )?;
            let s = coordinate.s
                + if !triangle.front && coordinate.on_seam {
                    model.skin_width / 2
                } else {
                    0
                };
            corners.push(Corner {
                vertex: vertex_index,
                tex_coord: Vec2Out {
                    x: (s as f32 + 0.5) / model.skin_width as f32,
                    y: (coordinate.t as f32 + 0.5) / model.skin_height as f32,
                },
            });
        }
    }
    pose_geometry(&corners, pose)
}

/// `buildMd2Geometry` in `formats/q12-model/animation.ts` (no topology cache).
pub fn build_md2_geometry(
    model: &crate::md2::Q2AliasModel,
    pose: &[ModelVertex],
) -> Result<AliasGeometry, String> {
    let mut corners: Vec<Corner> = Vec::new();
    for triangle in &model.triangles {
        for corner in 0..3i64 {
            let index = triangle.vertices[corner as usize];
            let coordinate = at(
                &model.texture_coordinates,
                triangle.tex_coords[corner as usize],
                "triangle coordinate",
            )?;
            corners.push(Corner {
                vertex: index,
                tex_coord: Vec2Out {
                    x: (coordinate.x + 0.5) / model.skin_width as f32,
                    y: (coordinate.y + 0.5) / model.skin_height as f32,
                },
            });
        }
    }
    pose_geometry(&corners, pose)
}

/// `mapMd2Geometry` in `formats/q12-model/animation.ts` (no topology cache).
pub fn map_md2_geometry<T>(
    model: &crate::md2::Q2AliasModel,
    pose: &[ModelVertex],
    map: &impl Fn(ModelVertex, Vec2Out, i64) -> T,
) -> Result<(Vec<T>, Vec<i64>), String> {
    let geometry = build_md2_geometry(model, pose)?;
    let vertices = geometry
        .vertices
        .iter()
        .enumerate()
        .map(|(corner, vertex)| {
            map(
                ModelVertex {
                    position: vertex.position,
                    normal: vertex.normal,
                },
                vertex.tex_coord,
                corner as i64,
            )
        })
        .collect();
    Ok((vertices, geometry.indices))
}
