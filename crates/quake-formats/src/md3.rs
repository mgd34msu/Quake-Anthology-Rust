// SPDX-License-Identifier: GPL-2.0-or-later
//! MD3 v15 loading and interpolation.
//! Port of `src/formats/q3-model/md3.ts` (qfiles.h, tr_model.c,
//! tr_surface.c).

use quake_core::math::{
    normalize3, AxisOut as Axis, BoundsOut as Bounds, Vec2Out as Vec2, Vec3Out as Vec3,
};
use quake_core::renderer_math::{normalize_fast3, renderer_sine};
use quake_foundation::reader::{BinaryError, BinaryReader};

const MD3_IDENT: u32 = 0x33504449;
const MD3_VERSION: i32 = 15;
const HEADER_SIZE: usize = 108;
const FRAME_SIZE: usize = 56;
const TAG_SIZE: usize = 112;
const SURFACE_HEADER_SIZE: usize = 108;
const SHADER_SIZE: usize = 68;
const TRIANGLE_SIZE: usize = 12;
const TEX_COORD_SIZE: usize = 8;
const VERTEX_SIZE: usize = 8;
const XYZ_SCALE: f64 = 1.0 / 64.0;
const FUNCTION_TABLE_SIZE: i64 = 1024;

const MAX_FRAMES: i64 = 1024;
const MAX_TAGS: i64 = 16;
const MAX_SURFACES: i64 = 32;
const MAX_SHADERS: i64 = 256;
const MAX_VERTICES: i64 = 4096;
const MAX_TRIANGLES: i64 = 8192;

/// `Md3Frame` in `formats/q3-model/md3.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct Md3Frame {
    pub bounds: Bounds,
    pub origin: Vec3,
    pub radius: f64,
    pub name: String,
}

/// `Md3Tag` in `formats/q3-model/md3.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct Md3Tag {
    pub name: String,
    pub origin: Vec3,
    pub axes: Axis,
}

/// `Md3Shader` in `formats/q3-model/md3.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct Md3Shader {
    pub name: String,
    pub index: i64,
}

/// `Md3Triangle` in `formats/q3-model/md3.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct Md3Triangle {
    pub indices: [i64; 3],
}

/// `Md3Vertex` in `formats/q3-model/md3.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct Md3Vertex {
    pub position: Vec3,
    pub normal: Vec3,
}

/// `Md3Surface` in `formats/q3-model/md3.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct Md3Surface {
    pub name: String,
    pub flags: i64,
    pub shaders: Vec<Md3Shader>,
    pub triangles: Vec<Md3Triangle>,
    pub tex_coords: Vec<Vec2>,
    pub frames: Vec<Vec<Md3Vertex>>,
}

/// `Md3Model` in `formats/q3-model/md3.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct Md3Model {
    pub name: String,
    pub flags: i64,
    pub skin_count: i64,
    pub frames: Vec<Md3Frame>,
    pub tags: Vec<Vec<Md3Tag>>,
    pub surfaces: Vec<Md3Surface>,
}

/// `DecodedMd3Model` in `formats/q3-model/md3.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct DecodedMd3Model {
    pub source: String,
    pub byte_length: i64,
    pub name: String,
    pub flags: i64,
    pub skin_count: i64,
    pub frames: Vec<Md3Frame>,
    pub tags: Vec<Vec<Md3Tag>>,
    pub surfaces: Vec<Md3Surface>,
}

/// `SkinSurface` in `formats/q3-model/md3.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct SkinSurface {
    pub name: String,
    pub shader: String,
}

fn fround(value: f64) -> f64 {
    value as f32 as f64
}

fn c_string(reader: &mut BinaryReader, length: usize) -> Result<String, BinaryError> {
    let bytes = reader.bytes(length)?;
    let mut result = String::new();
    for byte in bytes {
        if *byte == 0 {
            break;
        }
        result.push(*byte as char);
    }
    Ok(result)
}

fn vec3(reader: &mut BinaryReader) -> Result<Vec3, BinaryError> {
    Ok(Vec3 {
        x: reader.finite_f32()?,
        y: reader.finite_f32()?,
        z: reader.finite_f32()?,
    })
}

fn fail(source: &str, offset: usize, message: impl Into<String>) -> BinaryError {
    BinaryError::new(source, offset, message)
}

fn count(
    value: i64,
    maximum: i64,
    source: &str,
    offset: usize,
    name: &str,
) -> Result<i64, BinaryError> {
    if value < 0 || value > maximum {
        return Err(fail(
            source,
            offset,
            format!("{name} count {value} outside 0..{maximum}"),
        ));
    }
    Ok(value)
}

fn byte_length(
    record_count: i64,
    stride: i64,
    source: &str,
    offset: usize,
    name: &str,
) -> Result<i64, BinaryError> {
    let length = record_count.saturating_mul(stride);
    if record_count > 0 && stride > 0 && length < 0 {
        return Err(fail(
            source,
            offset,
            format!("{name} byte length is not safe"),
        ));
    }
    Ok(length)
}

fn range(
    offset: i64,
    length: i64,
    start: i64,
    end: i64,
    source: &str,
    field_offset: usize,
    name: &str,
) -> Result<(), BinaryError> {
    if offset < start || length < 0 || offset > end - length {
        return Err(fail(
            source,
            field_offset,
            format!("{name} range {offset}+{length} exceeds {start}..{end}"),
        ));
    }
    Ok(())
}

fn read_frame(reader: &mut BinaryReader) -> Result<Md3Frame, BinaryError> {
    let minimum = vec3(reader)?;
    let maximum = vec3(reader)?;
    let origin = vec3(reader)?;
    let radius = reader.finite_f32()? as f64;
    let name = c_string(reader, 16)?;
    Ok(Md3Frame {
        bounds: Bounds {
            min: minimum,
            max: maximum,
        },
        origin,
        radius,
        name,
    })
}

fn read_tag(reader: &mut BinaryReader) -> Result<Md3Tag, BinaryError> {
    Ok(Md3Tag {
        name: c_string(reader, 64)?,
        origin: vec3(reader)?,
        axes: Axis {
            forward: vec3(reader)?,
            left: vec3(reader)?,
            up: vec3(reader)?,
        },
    })
}

/// Decode the lat-long normal with the renderer's 1024-entry sine table
/// semantics (`decodeMd3Normal` in `formats/q3-model/md3.ts`).
pub fn decode_md3_normal(packed: i64) -> Result<Vec3, String> {
    if packed < 0 || packed > 0xffff {
        return Err(format!("packed MD3 normal {packed} outside uint16"));
    }
    let latitude = ((((packed >> 8) & 0xff) * (FUNCTION_TABLE_SIZE / 256)) as i32);
    let longitude = (((packed & 0xff) * (FUNCTION_TABLE_SIZE / 256)) as i32);
    let x = f64::from(renderer_sine(latitude + 256)) * f64::from(renderer_sine(longitude));
    let y = f64::from(renderer_sine(latitude)) * f64::from(renderer_sine(longitude));
    let z = f64::from(renderer_sine(longitude + 256));
    Ok(Vec3 {
        x: fround(x) as f32,
        y: fround(y) as f32,
        z: fround(z) as f32,
    })
}

fn surface_name(name: &str) -> String {
    let lower = name.to_lowercase();
    if lower.len() > 2 && lower.as_bytes()[lower.len() - 2] == b'_' {
        lower[..lower.len() - 2].to_string()
    } else {
        lower
    }
}

struct ParsedSurface {
    surface: Md3Surface,
    next_offset: i64,
}

fn parse_surface(
    reader: &mut BinaryReader,
    source: &str,
    surface_offset: i64,
    model_end: i64,
    model_frame_count: i64,
) -> Result<ParsedSurface, BinaryError> {
    range(
        surface_offset,
        SURFACE_HEADER_SIZE as i64,
        HEADER_SIZE as i64,
        model_end,
        source,
        surface_offset as usize,
        "surface header",
    )?;
    reader.seek(surface_offset as usize)?;
    if reader.u32()? != MD3_IDENT {
        return Err(fail(
            source,
            surface_offset as usize,
            "expected IDP3 surface magic",
        ));
    }
    let name = surface_name(&c_string(reader, 64)?);
    let flags = reader.i32()? as i64;
    let frame_count = count(
        reader.i32()? as i64,
        MAX_FRAMES,
        source,
        surface_offset as usize + 72,
        "surface frame",
    )?;
    let shader_count = count(
        reader.i32()? as i64,
        MAX_SHADERS,
        source,
        surface_offset as usize + 76,
        "surface shader",
    )?;
    let vertex_count = count(
        reader.i32()? as i64,
        MAX_VERTICES,
        source,
        surface_offset as usize + 80,
        "surface vertex",
    )?;
    let triangle_count = count(
        reader.i32()? as i64,
        MAX_TRIANGLES,
        source,
        surface_offset as usize + 84,
        "surface triangle",
    )?;
    let triangles_offset = reader.i32()? as i64;
    let shaders_offset = reader.i32()? as i64;
    let tex_coords_offset = reader.i32()? as i64;
    let vertices_offset = reader.i32()? as i64;
    let surface_length = reader.i32()? as i64;
    if frame_count != model_frame_count {
        return Err(fail(
            source,
            surface_offset as usize + 72,
            format!("surface has {frame_count} frames, model has {model_frame_count}"),
        ));
    }
    if surface_length < SURFACE_HEADER_SIZE as i64 || surface_offset > model_end - surface_length {
        return Err(fail(
            source,
            surface_offset as usize + 104,
            format!("surface end {surface_length} exceeds model end {model_end}"),
        ));
    }
    let surface_end = surface_offset + surface_length;
    let shader_bytes = byte_length(
        shader_count,
        SHADER_SIZE as i64,
        source,
        surface_offset as usize + 76,
        "shaders",
    )?;
    let triangle_bytes = byte_length(
        triangle_count,
        TRIANGLE_SIZE as i64,
        source,
        surface_offset as usize + 84,
        "triangles",
    )?;
    let tex_coord_bytes = byte_length(
        vertex_count,
        TEX_COORD_SIZE as i64,
        source,
        surface_offset as usize + 80,
        "texture coordinates",
    )?;
    let vertex_records = byte_length(
        frame_count,
        vertex_count,
        source,
        surface_offset as usize + 72,
        "vertex frames",
    )?;
    let vertex_bytes = byte_length(
        vertex_records,
        VERTEX_SIZE as i64,
        source,
        surface_offset as usize + 80,
        "vertices",
    )?;
    range(
        shaders_offset,
        shader_bytes,
        SURFACE_HEADER_SIZE as i64,
        surface_length,
        source,
        surface_offset as usize + 92,
        "shaders",
    )?;
    range(
        triangles_offset,
        triangle_bytes,
        SURFACE_HEADER_SIZE as i64,
        surface_length,
        source,
        surface_offset as usize + 88,
        "triangles",
    )?;
    range(
        tex_coords_offset,
        tex_coord_bytes,
        SURFACE_HEADER_SIZE as i64,
        surface_length,
        source,
        surface_offset as usize + 96,
        "texture coordinates",
    )?;
    range(
        vertices_offset,
        vertex_bytes,
        SURFACE_HEADER_SIZE as i64,
        surface_length,
        source,
        surface_offset as usize + 100,
        "vertices",
    )?;

    reader.seek((surface_offset + shaders_offset) as usize)?;
    let mut shaders: Vec<Md3Shader> = Vec::new();
    for _ in 0..shader_count {
        shaders.push(Md3Shader {
            name: c_string(reader, 64)?,
            index: reader.i32()? as i64,
        });
    }

    reader.seek((surface_offset + triangles_offset) as usize)?;
    let mut triangles: Vec<Md3Triangle> = Vec::new();
    for index in 0..triangle_count {
        let triangle_offset = surface_offset + triangles_offset + index * TRIANGLE_SIZE as i64;
        let indices = [
            reader.i32()? as i64,
            reader.i32()? as i64,
            reader.i32()? as i64,
        ];
        for vertex in indices {
            if vertex < 0 || vertex >= vertex_count {
                return Err(fail(
                    source,
                    triangle_offset as usize,
                    format!("triangle vertex {vertex} outside 0..{}", vertex_count - 1),
                ));
            }
        }
        triangles.push(Md3Triangle { indices });
    }

    reader.seek((surface_offset + tex_coords_offset) as usize)?;
    let mut tex_coords: Vec<Vec2> = Vec::new();
    for _ in 0..vertex_count {
        tex_coords.push(Vec2 {
            x: reader.finite_f32()?,
            y: reader.finite_f32()?,
        })
    }

    reader.seek((surface_offset + vertices_offset) as usize)?;
    let mut frames: Vec<Vec<Md3Vertex>> = Vec::new();
    for _ in 0..frame_count {
        let mut vertices: Vec<Md3Vertex> = Vec::new();
        for _ in 0..vertex_count {
            let position = Vec3 {
                x: fround(reader.i16()? as f64 * XYZ_SCALE) as f32,
                y: fround(reader.i16()? as f64 * XYZ_SCALE) as f32,
                z: fround(reader.i16()? as f64 * XYZ_SCALE) as f32,
            };
            vertices.push(Md3Vertex {
                position,
                normal: decode_md3_normal(reader.u16()? as i64)
                    .map_err(|message| BinaryError::new(source, reader.offset(), message))?,
            });
        }
        frames.push(vertices);
    }
    Ok(ParsedSurface {
        surface: Md3Surface {
            name,
            flags,
            shaders,
            triangles,
            tex_coords,
            frames,
        },
        next_offset: surface_end,
    })
}

/// Parse a complete little-endian MD3 version 15 model
/// (`parseMd3` in `formats/q3-model/md3.ts`).
pub fn parse_md3(data: &[u8], source: &str) -> Result<DecodedMd3Model, BinaryError> {
    let mut reader = BinaryReader::with_source(data, source);
    if reader.u32()? != MD3_IDENT {
        return Err(fail(source, 0, "expected IDP3 magic"));
    }
    if reader.i32()? != MD3_VERSION {
        return Err(fail(source, 4, "expected MD3 version 15"));
    }
    let name = c_string(&mut reader, 64)?;
    let flags = reader.i32()? as i64;
    let frame_count = count(reader.i32()? as i64, MAX_FRAMES, source, 76, "frame")?;
    let tag_count = count(reader.i32()? as i64, MAX_TAGS, source, 80, "tag")?;
    let surface_count = count(reader.i32()? as i64, MAX_SURFACES, source, 84, "surface")?;
    let skin_count = reader.i32()? as i64;
    let frames_offset = reader.i32()? as i64;
    let tags_offset = reader.i32()? as i64;
    let surfaces_offset = reader.i32()? as i64;
    let model_end = reader.i32()? as i64;
    if frame_count < 1 {
        return Err(fail(source, 76, "MD3 has no frames"));
    }
    if skin_count < 0 {
        return Err(fail(
            source,
            88,
            format!("negative skin count {skin_count}"),
        ));
    }
    if model_end < HEADER_SIZE as i64 || model_end > data.len() as i64 {
        return Err(fail(
            source,
            104,
            format!(
                "model end {model_end} outside {}..{}",
                HEADER_SIZE,
                data.len()
            ),
        ));
    }
    let frame_bytes = byte_length(frame_count, FRAME_SIZE as i64, source, 76, "frames")?;
    let tag_records = byte_length(frame_count, tag_count, source, 80, "tags")?;
    let tag_bytes = byte_length(tag_records, TAG_SIZE as i64, source, 80, "tags")?;
    range(
        frames_offset,
        frame_bytes,
        HEADER_SIZE as i64,
        model_end,
        source,
        92,
        "frames",
    )?;
    range(
        tags_offset,
        tag_bytes,
        HEADER_SIZE as i64,
        model_end,
        source,
        96,
        "tags",
    )?;
    range(
        surfaces_offset,
        0,
        HEADER_SIZE as i64,
        model_end,
        source,
        100,
        "surfaces",
    )?;

    reader.seek(frames_offset as usize)?;
    let mut frames: Vec<Md3Frame> = Vec::new();
    for _ in 0..frame_count {
        frames.push(read_frame(&mut reader)?);
    }

    reader.seek(tags_offset as usize)?;
    let mut tags: Vec<Vec<Md3Tag>> = Vec::new();
    for _ in 0..frame_count {
        let mut frame_tags: Vec<Md3Tag> = Vec::new();
        for _ in 0..tag_count {
            frame_tags.push(read_tag(&mut reader)?);
        }
        tags.push(frame_tags);
    }

    let mut surfaces: Vec<Md3Surface> = Vec::new();
    let mut surface_offset = surfaces_offset;
    for _ in 0..surface_count {
        let parsed = parse_surface(&mut reader, source, surface_offset, model_end, frame_count)?;
        surfaces.push(parsed.surface);
        surface_offset = parsed.next_offset;
    }
    if surface_offset != model_end {
        return Err(fail(
            source,
            surface_offset as usize,
            format!("surface chain ends at {surface_offset}, model ends at {model_end}"),
        ));
    }
    Ok(DecodedMd3Model {
        source: source.to_string(),
        byte_length: model_end,
        name,
        flags,
        skin_count,
        frames,
        tags,
        surfaces,
    })
}

fn frame_at<'a>(
    surface: &'a Md3Surface,
    index: i64,
    name: &str,
) -> Result<&'a [Md3Vertex], String> {
    if index < 0 || index >= surface.frames.len() as i64 {
        return Err(format!(
            "{name} MD3 frame {index} outside 0..{}",
            surface.frames.len() as i64 - 1
        ));
    }
    let frame = &surface.frames[index as usize];
    Ok(frame)
}

/// Interpolate a surface using the renderer's old-frame backlerp convention
/// (`interpolateSurface` in `formats/q3-model/md3.ts`).
pub fn interpolate_surface(
    surface: &Md3Surface,
    frame: i64,
    old_frame: i64,
    back_lerp: f64,
) -> Result<Vec<Md3Vertex>, String> {
    if !back_lerp.is_finite() {
        return Err("MD3 backlerp must be finite".to_string());
    }
    let current = frame_at(surface, frame, "current")?;
    let old_normal_scale = fround(back_lerp);
    if old_normal_scale == 0.0 || frame == old_frame {
        return Ok(current.to_vec());
    }
    let previous = frame_at(surface, old_frame, "old")?;
    interpolate_md3_frames(current, previous, back_lerp)
}

/// Shared arithmetic for parsed inspection data and allocation-backed
/// renderer reads (`interpolateMd3Frames` in `formats/q3-model/md3.ts`).
pub fn interpolate_md3_frames(
    current: &[Md3Vertex],
    previous: &[Md3Vertex],
    back_lerp: f64,
) -> Result<Vec<Md3Vertex>, String> {
    let old_normal_scale = fround(back_lerp);
    let new_normal_scale = fround(1.0 - old_normal_scale);
    let old_xyz_scale = fround(XYZ_SCALE * old_normal_scale);
    let new_xyz_scale = fround(XYZ_SCALE * new_normal_scale);
    let position_component = |old_value: f64, new_value: f64| -> f64 {
        let old_xyz = fround(old_value * 64.0);
        let new_xyz = fround(new_value * 64.0);
        fround(fround(old_xyz * old_xyz_scale) + fround(new_xyz * new_xyz_scale))
    };
    let normal_component = |old_value: f64, new_value: f64| -> f64 {
        fround(fround(old_value * old_normal_scale) + fround(new_value * new_normal_scale))
    };
    let mut result: Vec<Md3Vertex> = Vec::new();
    for (index, current_vertex) in current.iter().enumerate() {
        let previous_vertex = previous
            .get(index)
            .ok_or_else(|| format!("missing MD3 surface vertex {index}"))?;
        result.push(Md3Vertex {
            position: Vec3 {
                x: position_component(
                    f64::from(previous_vertex.position.x),
                    f64::from(current_vertex.position.x),
                ) as f32,
                y: position_component(
                    f64::from(previous_vertex.position.y),
                    f64::from(current_vertex.position.y),
                ) as f32,
                z: position_component(
                    f64::from(previous_vertex.position.z),
                    f64::from(current_vertex.position.z),
                ) as f32,
            },
            normal: normalize_fast3(Vec3 {
                x: fround(normal_component(
                    f64::from(previous_vertex.normal.x),
                    f64::from(current_vertex.normal.x),
                )) as f32,
                y: fround(normal_component(
                    f64::from(previous_vertex.normal.y),
                    f64::from(current_vertex.normal.y),
                )) as f32,
                z: fround(normal_component(
                    f64::from(previous_vertex.normal.z),
                    f64::from(current_vertex.normal.z),
                )) as f32,
            }),
        });
    }
    Ok(result)
}

/// Interpolate a named tag. Oversized frame numbers clamp as R_GetTag does
/// (`lerpTag` in `formats/q3-model/md3.ts`).
pub fn lerp_tag(
    model: &DecodedMd3Model,
    name: &str,
    start_frame: i64,
    end_frame: i64,
    fraction: f64,
) -> Result<Option<Md3Tag>, String> {
    let start = tag_at(model, start_frame, name)?;
    let end = tag_at(model, end_frame, name)?;
    match (start, end) {
        (Some(start), Some(end)) => Ok(Some(interpolate_md3_tags(&start, &end, name, fraction)?)),
        _ => Ok(None),
    }
}

fn tag_at<'a>(
    model: &'a DecodedMd3Model,
    frame: i64,
    name: &str,
) -> Result<Option<&'a Md3Tag>, String> {
    if frame < 0 {
        return Err(format!("MD3 tag frame {frame} must be non-negative"));
    }
    let clamped = (frame as usize).min(model.frames.len().saturating_sub(1));
    let tags = &model.tags[clamped];
    Ok(tags.iter().find(|tag| tag.name == name))
}

/// R_LerpTag's arithmetic after both source tag pointers have been resolved
/// (`interpolateMd3Tags` in `formats/q3-model/md3.ts`).
pub fn interpolate_md3_tags(
    start: &Md3Tag,
    end: &Md3Tag,
    name: &str,
    fraction: f64,
) -> Result<Md3Tag, String> {
    if !fraction.is_finite() {
        return Err("MD3 tag fraction must be finite".to_string());
    }
    let front_lerp = fround(fraction);
    let back_lerp = fround(1.0 - front_lerp);
    let interp = |from: Vec3, to: Vec3| -> Vec3 {
        Vec3 {
            x: fround(fround(f64::from(from.x) * back_lerp) + fround(f64::from(to.x) * front_lerp))
                as f32,
            y: fround(fround(f64::from(from.y) * back_lerp) + fround(f64::from(to.y) * front_lerp))
                as f32,
            z: fround(fround(f64::from(from.z) * back_lerp) + fround(f64::from(to.z) * front_lerp))
                as f32,
        }
    };
    Ok(Md3Tag {
        name: name.to_string(),
        origin: interp(start.origin, end.origin),
        axes: Axis {
            forward: normalize3(interp(start.axes.forward, end.axes.forward)),
            left: normalize3(interp(start.axes.left, end.axes.left)),
            up: normalize3(interp(start.axes.up, end.axes.up)),
        },
    })
}

/// Detached inspection of the renderer's comma-separated skin mappings
/// (`parseSkin` in `formats/q3-model/md3.ts`).
pub fn parse_skin(text: &str) -> Result<Vec<SkinSurface>, String> {
    let mut tokenizer = SkinTokenizer::new(text)?;
    let mut surfaces = Vec::new();
    loop {
        let name = match tokenizer.next()? {
            Some(name) => name,
            None => break,
        };
        if name.is_empty() {
            break;
        }
        tokenizer.skip_comma();
        if name.contains("tag_") {
            continue;
        }
        let shader = tokenizer.next()?.unwrap_or_default();
        surfaces.push(SkinSurface {
            name: name
                .chars()
                .take(63)
                .map(|letter| letter.to_ascii_lowercase())
                .collect(),
            shader,
        });
    }
    Ok(surfaces)
}

struct SkinTokenizer {
    offset: usize,
    text: String,
}

impl SkinTokenizer {
    fn new(text: &str) -> Result<SkinTokenizer, String> {
        let terminator = text.find('\0');
        let text = match terminator {
            Some(index) => text[..index].to_string(),
            None => text.to_string(),
        };
        for character in text.chars() {
            if character as u32 > 255 {
                return Err("CommaParse requires source byte text".to_string());
            }
        }
        Ok(SkinTokenizer { offset: 0, text })
    }

    fn skip_comma(&mut self) {
        if self.text[self.offset..].starts_with(',') {
            self.offset += 1;
        }
    }

    fn next(&mut self) -> Result<Option<String>, String> {
        loop {
            while self.offset < self.text.len() {
                let character = self.text[self.offset..].chars().next().unwrap();
                if character as u32 > 32 && (character as u32) < 128 {
                    break;
                }
                self.offset += character.len_utf8();
            }
            if self.text[self.offset..].starts_with("//") {
                while self.offset < self.text.len() && !self.text[self.offset..].starts_with('\n') {
                    self.offset += 1;
                }
                continue;
            }
            if self.text[self.offset..].starts_with("/*") {
                self.offset += 2;
                while self.offset < self.text.len() && !self.text[self.offset..].starts_with("*/") {
                    self.offset += 1;
                }
                if self.text[self.offset..].starts_with("*/") {
                    self.offset += 2;
                }
                continue;
            }
            break;
        }
        let rest = &self.text[self.offset..];
        let first = rest.chars().next();
        match first {
            None => Ok(None),
            Some('"') => {
                self.offset += 1;
                let mut result = String::new();
                loop {
                    let tail = &self.text[self.offset..];
                    match tail.chars().next() {
                        None | Some('"') => break,
                        Some(character) => {
                            result.push(character);
                            self.offset += character.len_utf8();
                        }
                    }
                }
                if self.text[self.offset..].starts_with('"') {
                    self.offset += 1;
                }
                if result.len() >= 1024 {
                    return Err("CommaParse quoted token exceeds its source allocation".to_string());
                }
                Ok(Some(result))
            }
            Some(first) => {
                let mut result = String::new();
                result.push(first);
                self.offset += first.len_utf8();
                while self.offset < self.text.len() {
                    let tail = &self.text[self.offset..];
                    let Some(character) = tail.chars().next() else {
                        break;
                    };
                    let code = character as u32;
                    if character == ',' || code <= 32 || code >= 128 {
                        break;
                    }
                    if result.len() < 1024 {
                        result.push(character);
                    }
                    self.offset += character.len_utf8();
                }
                Ok(Some(if result.len() == 1024 {
                    String::new()
                } else {
                    result
                }))
            }
        }
    }
}

#[cfg(test)]
mod tests;
