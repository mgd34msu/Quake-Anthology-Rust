// SPDX-License-Identifier: GPL-2.0-or-later
//! MD4 v1 loading translated from Quake III Arena's qcommon/qfiles.h and
//! renderer/tr_model.c, with bone indexing from renderer/tr_animation.c.
//! Port of `src/formats/q3-model/md4.ts`.

use quake_core::math::{BoundsOut, Vec2Out, Vec3Out, Vec4Out};
use quake_foundation::reader::{BinaryError, BinaryReader};

const MD4_IDENT: u32 = 0x3450_4449;
const HEADER_SIZE: i64 = 100;
const SURFACE_SIZE: i64 = 168;
const LOD_SIZE: i64 = 12;

/// `Md4Bone` in `contracts/scene.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Md4Bone {
    pub matrix: [Vec4Out; 3],
}

/// `Md4Frame` in `contracts/scene.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct Md4Frame {
    pub bounds: BoundsOut,
    pub local_origin: Vec3Out,
    pub radius: f64,
    pub bones: Vec<Md4Bone>,
}

/// `Md4Weight` in `contracts/scene.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Md4Weight {
    pub bone_index: i64,
    pub bone_weight: f64,
    pub offset: Vec3Out,
}

/// `Md4Vertex` in `contracts/scene.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct Md4Vertex {
    pub normal: Vec3Out,
    pub tex_coords: Vec2Out,
    pub weights: Vec<Md4Weight>,
}

/// `Md4Surface["triangles"][number]` in `formats/q3-model/md4.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Md4Triangle {
    pub indices: [i64; 3],
}

/// `Md4Surface` in `contracts/scene.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct Md4Surface {
    pub name: String,
    pub shader: String,
    pub vertices: Vec<Md4Vertex>,
    pub triangles: Vec<Md4Triangle>,
    pub bone_references: Vec<i64>,
}

/// `Md4Model["lods"][number]` in `formats/q3-model/md4.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct Md4Lod {
    pub surfaces: Vec<Md4Surface>,
}

/// `Md4Model` in `contracts/scene.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct Md4Model {
    pub version: i64,
    pub name: String,
    pub num_bones: i64,
    pub byte_length: i64,
    pub frames: Vec<Md4Frame>,
    pub lods: Vec<Md4Lod>,
}

/// `DecodedMd4Model` in `formats/q3-model/md4.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct DecodedMd4Model {
    pub source: String,
    pub bone_names: Option<Vec<String>>,
    pub model: Md4Model,
}

/// `ModelVertex` in `contracts/scene.ts` (f64 staged; skin math is f64).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ModelVertex {
    pub position: crate::quaternion::Vec3f64,
    pub normal: crate::quaternion::Vec3f64,
}

fn fail(source: &str, offset: i64, message: impl Into<String>) -> BinaryError {
    BinaryError::new(source, offset.max(0) as usize, message)
}

fn range(
    reader: &BinaryReader,
    offset: i64,
    length: i64,
    start: i64,
    end: i64,
    field: i64,
) -> Result<(), BinaryError> {
    if offset < start || length < 0 || offset > end - length {
        return Err(fail(
            reader.source(),
            field,
            format!("MD4 range {offset}+{length} exceeds {start}..{end}"),
        ));
    }
    Ok(())
}

fn count(
    value: i64,
    maximum: i64,
    source: &str,
    offset: i64,
    _name: &str,
) -> Result<i64, BinaryError> {
    if value < 0 || value > maximum {
        return Err(fail(
            source,
            offset,
            format!("MD4 count {value} outside 0..{maximum}"),
        ));
    }
    Ok(value)
}

fn index(
    value: i64,
    maximum: i64,
    source: &str,
    offset: i64,
    label: &str,
) -> Result<i64, BinaryError> {
    if value < 0 || value >= maximum {
        return Err(fail(
            source,
            offset,
            format!("{label} {value} outside 0..{}", maximum - 1),
        ));
    }
    Ok(value)
}

fn c_string(reader: &mut BinaryReader) -> Result<String, BinaryError> {
    let bytes = reader.bytes(64)?;
    let mut result = String::new();
    for byte in bytes {
        if *byte == 0 {
            break;
        }
        result.push(*byte as char);
    }
    Ok(result)
}

fn vec3(reader: &mut BinaryReader) -> Result<Vec3Out, BinaryError> {
    Ok(Vec3Out {
        x: reader.finite_f32()?,
        y: reader.finite_f32()?,
        z: reader.finite_f32()?,
    })
}

fn row(reader: &mut BinaryReader) -> Result<Vec4Out, BinaryError> {
    Ok(Vec4Out {
        x: reader.finite_f32()?,
        y: reader.finite_f32()?,
        z: reader.finite_f32()?,
        w: reader.finite_f32()?,
    })
}

fn parse_surface(
    reader: &mut BinaryReader,
    source_offset: i64,
    lod_end: i64,
    num_bones: i64,
) -> Result<(Md4Surface, i64), BinaryError> {
    range(
        reader,
        source_offset,
        SURFACE_SIZE,
        HEADER_SIZE,
        lod_end,
        source_offset,
    )?;
    reader.seek(source_offset as usize)?;
    let _ident = reader.i32()?;
    let name = c_string(reader)?
        .chars()
        .map(|c| c.to_ascii_lowercase())
        .collect::<String>();
    let shader = c_string(reader)?;
    let _shader_index = reader.i32()?;
    let ofs_header = reader.i32()? as i64;
    let header_check_offset = reader.offset() as i64 - 4;
    if source_offset + ofs_header != 0 {
        return Err(fail(
            reader.source(),
            header_check_offset,
            "MD4 surface does not point back to its model header",
        ));
    }
    let num_verts_offset = reader.offset() as i64;
    let num_verts = count(
        reader.i32()? as i64,
        1000,
        reader.source(),
        num_verts_offset,
        "verts",
    )?;
    let ofs_verts = reader.i32()? as i64;
    let num_triangles_offset = reader.offset() as i64;
    let num_triangles = count(
        reader.i32()? as i64,
        2000,
        reader.source(),
        num_triangles_offset,
        "triangles",
    )?;
    let ofs_triangles = reader.i32()? as i64;
    let num_bone_references_offset = reader.offset() as i64;
    let num_bone_references = count(
        reader.i32()? as i64,
        i64::MAX,
        reader.source(),
        num_bone_references_offset,
        "bone references",
    )?;
    let ofs_bone_references = reader.i32()? as i64;
    let ofs_end_offset = reader.offset() as i64;
    let ofs_end = reader.i32()? as i64;
    range(
        reader,
        source_offset,
        ofs_end,
        source_offset,
        lod_end,
        ofs_end_offset,
    )?;
    if ofs_end < SURFACE_SIZE {
        return Err(fail(
            reader.source(),
            ofs_end_offset,
            "MD4 surface end precedes its header",
        ));
    }
    let end = source_offset + ofs_end;
    if num_verts > 0 {
        range(
            reader,
            ofs_verts,
            num_verts * 24,
            SURFACE_SIZE,
            ofs_end,
            source_offset + 144,
        )?;
    }
    if num_triangles > 0 {
        range(
            reader,
            ofs_triangles,
            num_triangles * 12,
            SURFACE_SIZE,
            ofs_end,
            source_offset + 152,
        )?;
    }
    if num_bone_references > 0 {
        range(
            reader,
            ofs_bone_references,
            num_bone_references * 4,
            SURFACE_SIZE,
            ofs_end,
            source_offset + 160,
        )?;
    }

    let mut triangles = Vec::new();
    if num_triangles > 0 {
        reader.seek((source_offset + ofs_triangles) as usize)?;
        for _ in 0..num_triangles {
            let a_off = reader.offset() as i64;
            triangles.push(Md4Triangle {
                indices: [
                    index(
                        reader.i32()? as i64,
                        num_verts,
                        reader.source(),
                        a_off,
                        "triangle vertex",
                    )?,
                    index(
                        reader.i32()? as i64,
                        num_verts,
                        reader.source(),
                        a_off + 4,
                        "triangle vertex",
                    )?,
                    index(
                        reader.i32()? as i64,
                        num_verts,
                        reader.source(),
                        a_off + 8,
                        "triangle vertex",
                    )?,
                ],
            });
        }
    }
    let mut bone_references = Vec::new();
    if num_bone_references > 0 {
        reader.seek((source_offset + ofs_bone_references) as usize)?;
        for _ in 0..num_bone_references {
            let off = reader.offset() as i64;
            bone_references.push(index(
                reader.i32()? as i64,
                num_bones,
                reader.source(),
                off,
                "bone reference",
            )?);
        }
    }
    let mut vertices = Vec::new();
    if num_verts > 0 {
        reader.seek((source_offset + ofs_verts) as usize)?;
        for _ in 0..num_verts {
            let vert_offset = reader.offset() as i64;
            range(
                reader,
                vert_offset,
                24,
                source_offset + SURFACE_SIZE,
                end,
                vert_offset,
            )?;
            let normal = vec3(reader)?;
            let tex_coords = Vec2Out {
                x: reader.finite_f32()?,
                y: reader.finite_f32()?,
            };
            let weights_offset = reader.offset() as i64;
            let num_weights = count(
                reader.i32()? as i64,
                i64::MAX,
                reader.source(),
                weights_offset,
                "weights",
            )?;
            range(
                reader,
                reader.offset() as i64,
                num_weights * 20,
                source_offset + SURFACE_SIZE,
                end,
                weights_offset,
            )?;
            let mut weights = Vec::new();
            for _ in 0..num_weights {
                let bone_off = reader.offset() as i64;
                weights.push(Md4Weight {
                    bone_index: index(
                        reader.i32()? as i64,
                        num_bones,
                        reader.source(),
                        bone_off,
                        "weight bone",
                    )?,
                    bone_weight: f64::from(reader.finite_f32()?),
                    offset: vec3(reader)?,
                });
            }
            vertices.push(Md4Vertex {
                normal,
                tex_coords,
                weights,
            });
        }
    }
    Ok((
        Md4Surface {
            name,
            shader,
            vertices,
            triangles,
            bone_references,
        },
        end,
    ))
}

/// `parseMd4` in `formats/q3-model/md4.ts`.
pub fn parse_md4(bytes: &[u8], source: &str) -> Result<DecodedMd4Model, BinaryError> {
    let mut reader = BinaryReader::with_source(bytes, source);
    range(&reader, 0, HEADER_SIZE, 0, reader.length() as i64, 0)?;
    let ident = reader.u32()?;
    if ident != MD4_IDENT {
        return Err(fail(source, 0, "expected IDP4 model magic"));
    }
    let version = reader.i32()? as i64;
    if version != 1 {
        return Err(fail(
            source,
            4,
            format!("unsupported MD4 version {version}"),
        ));
    }
    let name = c_string(&mut reader)?;
    let num_frames_offset = reader.offset() as i64;
    let num_frames = count(
        reader.i32()? as i64,
        i64::MAX,
        source,
        num_frames_offset,
        "frames",
    )?;
    if num_frames == 0 {
        return Err(fail(source, 72, "MD4 model has no frames"));
    }
    let num_bones_offset = reader.offset() as i64;
    let num_bones = count(reader.i32()? as i64, 128, source, num_bones_offset, "bones")?;
    let ofs_bone_names = reader.i32()? as i64;
    let ofs_frames_offset = reader.offset() as i64;
    let ofs_frames = reader.i32()? as i64;
    let num_lods_offset = reader.offset() as i64;
    let num_lods = count(
        reader.i32()? as i64,
        i64::MAX,
        source,
        num_lods_offset,
        "lods",
    )?;
    let ofs_lods_offset = reader.offset() as i64;
    let ofs_lods = reader.i32()? as i64;
    let ofs_end_offset = reader.offset() as i64;
    let ofs_end = reader.i32()? as i64;
    range(
        &reader,
        0,
        ofs_end,
        0,
        reader.length() as i64,
        ofs_end_offset,
    )?;
    if ofs_end < HEADER_SIZE {
        return Err(fail(
            source,
            ofs_end_offset,
            "MD4 model end precedes its header",
        ));
    }
    let frame_size = 40 + num_bones * 48;
    range(
        &reader,
        ofs_frames,
        num_frames * frame_size,
        HEADER_SIZE,
        ofs_end,
        ofs_frames_offset,
    )?;
    if num_lods > 0 {
        range(
            &reader,
            ofs_lods,
            num_lods * LOD_SIZE,
            HEADER_SIZE,
            ofs_end,
            ofs_lods_offset,
        )?;
    }

    reader.seek(ofs_frames as usize)?;
    let mut frames = Vec::new();
    for _ in 0..num_frames {
        let bounds = BoundsOut {
            min: vec3(&mut reader)?,
            max: vec3(&mut reader)?,
        };
        let local_origin = vec3(&mut reader)?;
        let radius = f64::from(reader.finite_f32()?);
        let mut bones = Vec::new();
        for _ in 0..num_bones {
            let matrix = [row(&mut reader)?, row(&mut reader)?, row(&mut reader)?];
            bones.push(Md4Bone { matrix });
        }
        frames.push(Md4Frame {
            bounds,
            local_origin,
            radius,
            bones,
        });
    }

    let mut lods = Vec::new();
    let mut source_offset = ofs_lods;
    for _ in 0..num_lods {
        range(
            &reader,
            source_offset,
            LOD_SIZE,
            HEADER_SIZE,
            ofs_end,
            source_offset,
        )?;
        reader.seek(source_offset as usize)?;
        let num_surfaces_offset = reader.offset() as i64;
        let num_surfaces = count(
            reader.i32()? as i64,
            i64::MAX,
            source,
            num_surfaces_offset,
            "surfaces",
        )?;
        let ofs_surfaces_offset = reader.offset() as i64;
        let ofs_surfaces = reader.i32()? as i64;
        let lod_length_offset = reader.offset() as i64;
        let lod_length = reader.i32()? as i64;
        range(
            &reader,
            source_offset,
            lod_length,
            source_offset,
            ofs_end,
            lod_length_offset,
        )?;
        if lod_length < LOD_SIZE {
            return Err(fail(
                source,
                lod_length_offset,
                "MD4 LOD end precedes its header",
            ));
        }
        if num_surfaces > 0 {
            range(
                &reader,
                ofs_surfaces,
                num_surfaces * SURFACE_SIZE,
                LOD_SIZE,
                lod_length,
                ofs_surfaces_offset,
            )?;
        }
        let mut surfaces = Vec::new();
        let mut surface_offset = source_offset + ofs_surfaces;
        for _ in 0..num_surfaces {
            let (surface, next) = parse_surface(
                &mut reader,
                surface_offset,
                source_offset + lod_length,
                num_bones,
            )?;
            surfaces.push(surface);
            surface_offset = next;
        }
        lods.push(Md4Lod { surfaces });
        source_offset += lod_length;
    }
    let mut bone_names = None;
    if ofs_bone_names >= HEADER_SIZE && ofs_bone_names <= ofs_end - num_bones * 64 {
        reader.seek(ofs_bone_names as usize)?;
        let mut names = Vec::new();
        for _ in 0..num_bones {
            names.push(c_string(&mut reader)?);
        }
        bone_names = Some(names);
    }
    Ok(DecodedMd4Model {
        source: source.to_string(),
        bone_names,
        model: Md4Model {
            version,
            name,
            num_bones,
            byte_length: ofs_end,
            frames,
            lods,
        },
    })
}

fn fround(value: f64) -> f64 {
    value as f32 as f64
}

fn at<'a, T>(values: &'a [T], index: i64, label: &str) -> Result<&'a T, String> {
    if index < 0 || (index as usize) >= values.len() {
        return Err(format!("Missing {label} {index}"));
    }
    Ok(&values[index as usize])
}

/// `skinMd4Surface` in `formats/q3-model/md4.ts`.
pub fn skin_md4_surface(
    model: &Md4Model,
    surface: &Md4Surface,
    frame: i64,
    previous_frame: i64,
    back_lerp: f64,
) -> Result<Vec<ModelVertex>, String> {
    if frame < 0 || previous_frame < 0 || !back_lerp.is_finite() {
        return Err("Invalid MD4 frame selection".to_string());
    }
    let current = at(&model.frames, frame, "MD4 frame")?;
    let back = if frame == previous_frame {
        0.0
    } else {
        fround(back_lerp)
    };
    let old = if back == 0.0 {
        current
    } else {
        at(&model.frames, previous_frame, "MD4 previous frame")?
    };
    let front = fround(1.0 - back);
    let blend = |a: f64, b: f64| -> f64 {
        if back == 0.0 {
            a
        } else {
            fround(fround(front * a) + fround(back * b))
        }
    };
    let mut bones: Vec<Md4Bone> = Vec::with_capacity(current.bones.len());
    for (i, bone) in current.bones.iter().enumerate() {
        let before = at(&old.bones, i as i64, "MD4 bone")?;
        let mut matrix: [Vec4Out; 3] = Default::default();
        for (r, slot) in matrix.iter_mut().enumerate() {
            let (a, b) = (bone.matrix[r], before.matrix[r]);
            *slot = Vec4Out {
                x: blend(a.x as f64, b.x as f64) as f32,
                y: blend(a.y as f64, b.y as f64) as f32,
                z: blend(a.z as f64, b.z as f64) as f32,
                w: blend(a.w as f64, b.w as f64) as f32,
            };
        }
        bones.push(Md4Bone { matrix });
    }
    let dot = |row: Vec4Out, value: Vec3Out| -> f64 {
        fround(
            fround(
                fround(f64::from(row.x) * f64::from(value.x))
                    + fround(f64::from(row.y) * f64::from(value.y)),
            ) + fround(f64::from(row.z) * f64::from(value.z)),
        )
    };
    let mut out = Vec::with_capacity(surface.vertices.len());
    for vertex in &surface.vertices {
        let (mut x, mut y, mut z, mut nx, mut ny, mut nz) = (0.0, 0.0, 0.0, 0.0, 0.0, 0.0);
        for weight in &vertex.weights {
            let bone = at(&bones, weight.bone_index, "MD4 weight bone")?;
            let (a, b, c) = (bone.matrix[0], bone.matrix[1], bone.matrix[2]);
            let w = weight.bone_weight;
            x = fround(x + fround(w * fround(dot(a, weight.offset) + f64::from(a.w))));
            y = fround(y + fround(w * fround(dot(b, weight.offset) + f64::from(b.w))));
            z = fround(z + fround(w * fround(dot(c, weight.offset) + f64::from(c.w))));
            nx = fround(nx + fround(w * dot(a, vertex.normal)));
            ny = fround(ny + fround(w * dot(b, vertex.normal)));
            nz = fround(nz + fround(w * dot(c, vertex.normal)));
        }
        out.push(ModelVertex {
            position: crate::quaternion::Vec3f64 { x, y, z },
            normal: crate::quaternion::Vec3f64 {
                x: nx,
                y: ny,
                z: nz,
            },
        });
    }
    Ok(out)
}
