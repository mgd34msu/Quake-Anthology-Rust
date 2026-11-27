// SPDX-License-Identifier: GPL-2.0-or-later
//! MDL v6 (port of `formats/q12-model/mdl.ts`).
use crate::normals::decode_alias_normal;
use crate::q12_common::*;
use quake_core::math::Vec3Out;
use quake_foundation::reader::{BinaryError, BinaryReader};

/// `ModelVertex` in `contracts/scene.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ModelVertex {
    pub position: Vec3Out,
    pub normal: Vec3Out,
}

/// `Q1AliasFrame` in `contracts/scene.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q1AliasFrame {
    pub name: String,
    pub bounds: BoundsF64,
    pub origin: Vec3Out,
    pub vertices: Vec<ModelVertex>,
    pub compressed_bounds: [PackedAliasVertex; 2],
    pub compressed_vertices: Vec<PackedAliasVertex>,
}

/// `Q1AliasFrameSet` in `contracts/scene.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum Q1AliasFrameSet {
    Single {
        frame: Q1AliasFrame,
    },
    Group {
        bounds: BoundsF64,
        compressed_bounds: [PackedAliasVertex; 2],
        frames: Vec<TimedFrame<Q1AliasFrame>>,
    },
}

/// `Q1AliasModel` texture coordinate entry in `contracts/scene.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Q1TexCoord {
    pub on_seam: bool,
    pub s: i64,
    pub t: i64,
}

/// `Q1AliasModel` in `contracts/scene.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q1AliasModel {
    pub bounds: BoundsF64,
    pub flags: i64,
    pub sync: SyncType,
    pub eye_position: Vec3Out,
    pub scale: Vec3Out,
    pub scale_origin: Vec3Out,
    pub bounding_radius: f64,
    pub size: f64,
    pub skin_width: i64,
    pub skin_height: i64,
    pub skins: Vec<TimedFrames<Vec<u8>>>,
    pub texture_coordinates: Vec<Q1TexCoord>,
    pub triangles: Vec<Q1Triangle>,
    pub frames: Vec<Q1AliasFrameSet>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Q1Triangle {
    pub front: bool,
    pub vertices: [i64; 3],
}

fn frame(
    reader: &mut BinaryReader,
    vertex_count: i64,
    scale: Vec3Out,
    translate: Vec3Out,
) -> Result<Q1AliasFrame, BinaryError> {
    let packed_bounds = [packed_vertex(reader)?, packed_vertex(reader)?];
    let name = reader.fixed_byte_string(16)?;
    let mut compressed_vertices = Vec::new();
    let mut vertices = Vec::new();
    for _ in 0..vertex_count {
        let packed = packed_vertex(reader)?;
        index(reader, packed.normal_index as i64, 162, "normal")?;
        compressed_vertices.push(packed);
        vertices.push(ModelVertex {
            position: packed_position(&packed, scale, translate),
            normal: decode_alias_normal(packed.normal_index as i64).map_err(|e| fail(reader, e))?,
        });
    }
    let points: Vec<Vec3Out> = packed_bounds
        .iter()
        .map(|p| packed_position(p, scale, translate))
        .collect();
    Ok(Q1AliasFrame {
        name,
        compressed_bounds: packed_bounds,
        compressed_vertices,
        bounds: bounds_from_vertices(&points).map_err(|e| fail(reader, e))?,
        vertices,
        origin: Vec3Out::default(),
    })
}

fn frame_set(
    reader: &mut BinaryReader,
    vertex_count: i64,
    scale: Vec3Out,
    translate: Vec3Out,
) -> Result<Q1AliasFrameSet, BinaryError> {
    if group_type(reader)? == GroupType::Single {
        return Ok(Q1AliasFrameSet::Single {
            frame: frame(reader, vertex_count, scale, translate)?,
        });
    }
    let frame_count = count(reader, "group frames")?;
    let compressed_bounds = [packed_vertex(reader)?, packed_vertex(reader)?];
    let endpoints = intervals(reader, frame_count)?;
    let mut frames = Vec::new();
    for interval_seconds in endpoints {
        frames.push(TimedFrame {
            interval_seconds,
            frame: frame(reader, vertex_count, scale, translate)?,
        });
    }
    let points: Vec<Vec3Out> = compressed_bounds
        .iter()
        .map(|p| packed_position(p, scale, translate))
        .collect();
    Ok(Q1AliasFrameSet::Group {
        bounds: bounds_from_vertices(&points).map_err(|e| fail(reader, e))?,
        compressed_bounds,
        frames,
    })
}

/// `parseMdl` in `formats/q12-model/mdl.ts` (MDL v6).
pub fn parse_mdl(data: &[u8], source: &str) -> Result<Q1AliasModel, BinaryError> {
    let mut reader = BinaryReader::with_source(data, source);
    reader.expect_magic("IDPO")?;
    version(&mut reader, 6)?;
    let scale = vector(&mut reader)?;
    let scale_origin = vector(&mut reader)?;
    let bounding_radius = reader.finite_f32()? as f64;
    let eye_position = vector(&mut reader)?;
    let skin_count = count(&mut reader, "skins")?;
    let skin_width = count(&mut reader, "skin width")?;
    let skin_height = count(&mut reader, "skin height")?;
    let vertex_count = count(&mut reader, "vertices")?;
    let triangle_count = count(&mut reader, "triangles")?;
    let frame_count = count(&mut reader, "frames")?;
    let sync = sync_type(&mut reader)?;
    let flags = reader.i32()? as i64;
    let size = reader.finite_f32()? as f64;
    if bounding_radius < 0.0 {
        return Err(fail(&reader, "negative model radius"));
    }
    let skin_stride = skin_width
        .checked_mul(skin_height)
        .and_then(|area| area.checked_add(4))
        .and_then(|stride| skin_count.checked_mul(stride));
    if skin_stride.is_none_or(|needed| needed < 0 || (reader.remaining() as i64) < needed) {
        return Err(fail(&reader, "skin section exceeds input"));
    }
    let mut skins: Vec<TimedFrames<Vec<u8>>> = Vec::new();
    for _ in 0..skin_count {
        let skin = read_timed(&mut reader, &|r: &mut BinaryReader| {
            r.bytes((skin_width * skin_height) as usize)
                .map(|b| b.to_vec())
        })?;
        skins.push(skin);
    }
    let geom_needed = vertex_count.checked_mul(12).and_then(|v| {
        triangle_count
            .checked_mul(16)
            .and_then(|t| v.checked_add(t))
    });
    if geom_needed.is_none_or(|needed| needed < 0 || (reader.remaining() as i64) < needed) {
        return Err(fail(&reader, "vertex/triangle section exceeds input"));
    }
    let mut texture_coordinates = Vec::new();
    for _ in 0..vertex_count {
        texture_coordinates.push(Q1TexCoord {
            on_seam: reader.i32()? != 0,
            s: reader.i32()? as i64,
            t: reader.i32()? as i64,
        });
    }
    let mut triangles = Vec::new();
    for _ in 0..triangle_count {
        let front = reader.i32()? != 0;
        triangles.push(Q1Triangle {
            front,
            vertices: [
                {
                    let v = reader.i32()? as i64;
                    index(&mut reader, v, vertex_count, "vertex")?
                },
                {
                    let v = reader.i32()? as i64;
                    index(&mut reader, v, vertex_count, "vertex")?
                },
                {
                    let v = reader.i32()? as i64;
                    index(&mut reader, v, vertex_count, "vertex")?
                },
            ],
        });
    }
    let frame_needed = vertex_count
        .checked_mul(4)
        .and_then(|v| v.checked_add(28))
        .and_then(|stride| frame_count.checked_mul(stride));
    if frame_needed.is_none_or(|needed| needed < 0 || (reader.remaining() as i64) < needed) {
        return Err(fail(&reader, "frame section exceeds input"));
    }
    let mut frames: Vec<Q1AliasFrameSet> = Vec::new();
    for _ in 0..frame_count {
        frames.push(frame_set(&mut reader, vertex_count, scale, scale_origin)?);
    }
    let bounds = union_bounds(
        &frames
            .iter()
            .map(|f| match f {
                Q1AliasFrameSet::Single { frame } => frame.bounds,
                Q1AliasFrameSet::Group { bounds, .. } => *bounds,
            })
            .collect::<Vec<_>>(),
    )
    .map_err(|e| fail(&reader, e))?;
    Ok(Q1AliasModel {
        bounds,
        flags,
        sync,
        eye_position,
        scale,
        scale_origin,
        bounding_radius,
        size,
        skin_width,
        skin_height,
        skins,
        texture_coordinates,
        triangles,
        frames,
    })
}
