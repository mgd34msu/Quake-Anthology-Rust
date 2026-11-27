// SPDX-License-Identifier: GPL-2.0-or-later
//! MD2 v8 (port of `formats/q12-model/md2.ts`).
use crate::mdl::ModelVertex;
use crate::normals::decode_alias_normal;
use crate::q12_common::*;
use quake_core::math::{Vec2Out, Vec3Out};
use quake_foundation::reader::{BinaryError, BinaryReader};

/// `Q2AliasFrame` in `contracts/scene.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2AliasFrame {
    pub name: String,
    pub bounds: BoundsF64,
    pub origin: Vec3Out,
    pub vertices: Vec<ModelVertex>,
    pub scale: Vec3Out,
    pub translation: Vec3Out,
    pub compressed_vertices: Vec<PackedAliasVertex>,
}

/// `Q2AliasModel` in `contracts/scene.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2AliasModel {
    pub bounds: BoundsF64,
    pub skin_width: i64,
    pub skin_height: i64,
    pub skins: Vec<String>,
    pub texture_coordinates: Vec<Vec2Out>,
    pub triangles: Vec<Q2Triangle>,
    pub frames: Vec<Q2AliasFrame>,
    pub gl_commands: Vec<i64>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Q2Triangle {
    pub vertices: [i64; 3],
    pub tex_coords: [i64; 3],
}

/// `Md2Command` in `formats/q12-model/md2.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Md2CommandKind {
    Strip,
    Fan,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Md2CommandVertex {
    pub tex_coord: Vec2Out,
    pub vertex: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Md2Command {
    pub kind: Md2CommandKind,
    pub vertices: Vec<Md2CommandVertex>,
}

fn commands(reader: &mut BinaryReader, vertex_count: i64) -> Result<Vec<Md2Command>, BinaryError> {
    let mut result = Vec::new();
    if reader.length() == 0 {
        return Ok(result);
    }
    while reader.remaining() > 0 {
        let command = reader.i32()?;
        if command == 0 {
            return Ok(result);
        }
        let count = (command as i64).abs();
        if count < 3 {
            return Err(fail(
                reader,
                "GL strip/fan must have at least three vertices",
            ));
        }
        if (reader.remaining() as i64) < count * 12 {
            return Err(fail(reader, "GL command list lacks terminator"));
        }
        let mut vertices = Vec::new();
        for _ in 0..count {
            let tex_coord = Vec2Out {
                x: reader.finite_f32()?,
                y: reader.finite_f32()?,
            };
            let vertex_read = reader.i32()? as i64;
            let vertex = index(reader, vertex_read, vertex_count, "GL vertex")?;
            vertices.push(Md2CommandVertex { tex_coord, vertex });
        }
        result.push(Md2Command {
            kind: if command > 0 {
                Md2CommandKind::Strip
            } else {
                Md2CommandKind::Fan
            },
            vertices,
        });
    }
    Err(fail(reader, "GL command list lacks terminator"))
}

/// `decodeMd2Commands` in `formats/q12-model/md2.ts`.
pub fn decode_md2_commands(model: &Q2AliasModel) -> Result<Vec<Md2Command>, String> {
    let frame = model
        .frames
        .first()
        .ok_or_else(|| "MD2 has no frames".to_string())?;
    let mut data = Vec::with_capacity(model.gl_commands.len() * 4);
    for word in &model.gl_commands {
        data.extend_from_slice(&(*word as i32).to_le_bytes());
    }
    commands(
        &mut BinaryReader::with_source(&data, "<md2 GL commands>"),
        frame.vertices.len() as i64,
    )
    .map_err(|e| e.message)
}

/// `parseMd2` in `formats/q12-model/md2.ts` (MD2 v8).
pub fn parse_md2(data: &[u8], source: &str) -> Result<Q2AliasModel, BinaryError> {
    let mut reader = BinaryReader::with_source(data, source);
    reader.expect_magic("IDP2")?;
    version(&mut reader, 8)?;
    let skin_width = count(&mut reader, "skin width")?;
    let skin_height = count(&mut reader, "skin height")?;
    let frame_size = count(&mut reader, "frame size")?;
    let skin_count = count_minimum(&mut reader, "skins", 0)?;
    let vertex_count = count(&mut reader, "vertices")?;
    let coordinate_count = count(&mut reader, "texture coordinates")?;
    let triangle_count = count(&mut reader, "triangles")?;
    let command_count = count_minimum(&mut reader, "GL command words", 0)?;
    let frame_count = count(&mut reader, "frames")?;
    let skin_offset = reader.i32()? as i64;
    let coordinate_offset = reader.i32()? as i64;
    let triangle_offset = reader.i32()? as i64;
    let frame_offset = reader.i32()? as i64;
    let command_offset = reader.i32()? as i64;
    let end = reader.i32()? as i64;
    if end < 68 || end > reader.length() as i64 {
        return Err(fail(&reader, format!("invalid model end {end}")));
    }
    if frame_size < 40 + vertex_count * 4 {
        return Err(fail(&reader, "frame size is smaller than its vertices"));
    }
    let section = |offset: i64, count: i64, stride: i64| -> Result<BinaryReader, BinaryError> {
        let size = count * stride;
        if offset < 68 || offset > end - size {
            return Err(fail(
                &reader,
                format!("MD2 section {offset}+{size} exceeds header/model bounds"),
            ));
        }
        reader.section(offset as usize, size as usize)
    };
    let mut skin_reader = section(skin_offset, skin_count, 64)?;
    let mut coordinate_reader = section(coordinate_offset, coordinate_count, 4)?;
    let mut triangle_reader = section(triangle_offset, triangle_count, 12)?;
    let mut frame_reader = section(frame_offset, frame_count, frame_size)?;
    let mut command_reader = section(command_offset, command_count, 4)?;
    let mut skins = Vec::new();
    for _ in 0..skin_count {
        skins.push(skin_reader.fixed_byte_string(64)?);
    }
    let mut texture_coordinates = Vec::new();
    for _ in 0..coordinate_count {
        texture_coordinates.push(Vec2Out {
            x: coordinate_reader.i16()? as f32,
            y: coordinate_reader.i16()? as f32,
        });
    }
    let mut triangles = Vec::new();
    for _ in 0..triangle_count {
        let mut indices = [0i64; 6];
        for slot in indices.iter_mut().take(3) {
            let v = triangle_reader.u16()? as i64;
            *slot = index(&mut triangle_reader, v, vertex_count, "vertex")?;
        }
        for slot in indices.iter_mut().skip(3) {
            let v = triangle_reader.u16()? as i64;
            *slot = index(
                &mut triangle_reader,
                v,
                coordinate_count,
                "texture coordinate",
            )?;
        }
        triangles.push(Q2Triangle {
            vertices: [indices[0], indices[1], indices[2]],
            tex_coords: [indices[3], indices[4], indices[5]],
        });
    }
    let mut frames = Vec::new();
    for i in 0..frame_count {
        frame_reader.seek((i * frame_size) as usize)?;
        let scale = vector(&mut frame_reader)?;
        let translation = vector(&mut frame_reader)?;
        let name = frame_reader.fixed_byte_string(16)?;
        let mut vertices = Vec::new();
        let mut compressed_vertices = Vec::new();
        for _ in 0..vertex_count {
            let packed = packed_vertex(&mut frame_reader)?;
            index(&mut frame_reader, packed.normal_index as i64, 162, "normal")?;
            compressed_vertices.push(packed);
            vertices.push(ModelVertex {
                position: packed_position(&packed, scale, translation),
                normal: decode_alias_normal(packed.normal_index as i64)
                    .map_err(|e| fail(&frame_reader, e))?,
            });
        }
        let points: Vec<Vec3Out> = vertices.iter().map(|v| v.position).collect();
        frames.push(Q2AliasFrame {
            name,
            compressed_vertices,
            bounds: bounds_from_vertices(&points).map_err(|e| fail(&frame_reader, e))?,
            vertices,
            scale,
            translation,
            origin: Vec3Out::default(),
        });
    }
    commands(&mut command_reader, vertex_count)?;
    command_reader.seek(0)?;
    let mut gl_commands = Vec::new();
    for _ in 0..command_count {
        gl_commands.push(command_reader.i32()? as i64);
    }
    let bounds = union_bounds(&frames.iter().map(|f| f.bounds).collect::<Vec<_>>())
        .map_err(|e| fail(&reader, e))?;
    Ok(Q2AliasModel {
        bounds,
        skin_width,
        skin_height,
        skins,
        texture_coordinates,
        triangles,
        frames,
        gl_commands,
    })
}
