// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 BSPX extensions.
//! Port of `src/formats/q1-map/extensions.ts` (`readBspx`,
//! `bspxData`, `readDecoupledLightmaps`, `readBrushList`,
//! `readBspxMetadata`): BSPX layouts from FTE `bspx.txt` and
//! `q2repro/common/bsp.c`. GPL-2.0-or-later.

use quake_contracts::math::Vec3;

use crate::q1_bsp_records::LumpReader;

fn bounds(reader: &mut LumpReader<'_>) -> crate::q1_bsp_records::Bounds {
    reader.bounds(true)
}

/// One BSPX lump entry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Q1BspxLump {
    pub name: String,
    pub offset: usize,
    pub length: usize,
    pub data: Vec<u8>,
}

/// Directory lump span.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Q1Lump {
    pub offset: usize,
    pub length: usize,
}

fn fixed_string(bytes: &[u8], offset: usize, length: usize) -> String {
    bytes[offset..offset + length]
        .iter()
        .map(|byte| *byte as char)
        .collect()
}

/// `readBspx`.
pub fn read_bspx(data: &[u8], lumps: &[Q1Lump]) -> Vec<Q1BspxLump> {
    let mut end = 124;
    for lump in lumps {
        end = end.max(lump.offset + lump.length);
    }
    let mut candidates = vec![end.div_ceil(4) * 4];
    if !lumps.iter().any(|lump| lump.length > 0 && lump.offset < 132 && lump.offset + lump.length > 124) {
        candidates.push(124);
    }
    for offset in candidates {
        if offset > data.len().saturating_sub(8) {
            continue;
        }
        if fixed_string(data, offset, 4) != "BSPX" {
            continue;
        }
        let directory_data = &data[offset + 4..];
        if directory_data.len() < 4 {
            continue;
        }
        let count = u32::from_le_bytes(directory_data[0..4].try_into().unwrap()) as usize;
        if count > (directory_data.len() - 4) / 32 {
            break;
        }
        let mut result = Vec::new();
        for i in 0..count {
            let entry = &directory_data[4 + i * 32..4 + (i + 1) * 32];
            let name = fixed_string(entry, 0, 24);
            let lump_offset = u32::from_le_bytes(entry[24..28].try_into().unwrap()) as usize;
            let length = u32::from_le_bytes(entry[28..32].try_into().unwrap()) as usize;
            let lump_data = data.get(lump_offset..lump_offset + length).unwrap_or(&[]).to_vec();
            result.push(Q1BspxLump {
                name,
                offset: lump_offset,
                length,
                data: lump_data,
            });
        }
        return result;
    }
    Vec::new()
}

/// `bspxData`.
pub fn bspx_data<'a>(lumps: &'a [Q1BspxLump], name: &str) -> Option<&'a [u8]> {
    lumps
        .iter()
        .find(|lump| lump.name == name)
        .map(|lump| lump.data.as_slice())
}

/// Decoupled lightmap.
#[derive(Clone, Debug, PartialEq)]
pub struct DecoupledLightmap {
    pub width: u16,
    pub height: u16,
    pub lighting_offset: Option<u32>,
    pub axes: [Vec3; 2],
    pub offset: (f32, f32),
}

/// `readDecoupledLightmaps`.
pub fn read_decoupled_lightmaps(data: Option<&[u8]>, face_count: usize) -> Result<Option<Vec<DecoupledLightmap>>, String> {
    let Some(data) = data else {
        return Ok(None);
    };
    if data.len() != face_count * 40 {
        return Err("BSPX DECOUPLED_LM: record count does not match faces".to_string());
    }
    let mut reader = LumpReader::new(data);
    let mut result = Vec::new();
    for _ in 0..face_count {
        let width = reader.u16();
        let height = reader.u16();
        let lighting_offset = match reader.u32() {
            0xffff_ffff => None,
            value => Some(value),
        };
        let s = reader.vec4();
        let t = reader.vec4();
        result.push(DecoupledLightmap {
            width,
            height,
            lighting_offset,
            axes: [
                Vec3 { x: s.x, y: s.y, z: s.z },
                Vec3 { x: t.x, y: t.y, z: t.z },
            ],
            offset: (s.w, t.w),
        });
    }
    Ok(Some(result))
}

#[derive(Clone, Debug, PartialEq)]
pub struct Brush {
    pub bounds: crate::q1_bsp_records::Bounds,
    pub contents: i16,
    pub planes: Vec<crate::q1_bsp_records::Plane>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct BrushListModel {
    pub model: u32,
    pub brushes: Vec<Brush>,
}

/// `readBrushList`.
pub fn read_brush_list(data: Option<&[u8]>, model_count: usize) -> Result<Option<Vec<BrushListModel>>, String> {
    let Some(data) = data else {
        return Ok(None);
    };
    let mut reader = LumpReader::new(data);
    let mut models = Vec::new();
    while reader.remaining() > 0 {
        let version = reader.u32();
        if version != 1 {
            return Ok(None);
        }
        let model = reader.u32();
        if model as usize >= model_count {
            return Err(format!("BSPX BRUSHLIST: model {model} out of range"));
        }
        let count = reader.u32() as usize;
        let expected_planes = reader.u32() as usize;
        if count > reader.remaining() / 28
            || expected_planes > (reader.remaining() - count * 28) / 16
        {
            return Err("BSPX BRUSHLIST: brushes or planes exceed lump".to_string());
        }
        let mut brushes = Vec::new();
        let mut plane_total = 0usize;
        for _ in 0..count {
            let box_bounds = bounds(&mut reader);
            let contents = reader.i16();
            let plane_count = reader.u16() as usize;
            plane_total += plane_count;
            if plane_total > expected_planes {
                return Err("BSPX BRUSHLIST: brush plane count exceeds model total".to_string());
            }
            let mut planes = Vec::new();
            for _ in 0..plane_count {
                let normal = reader.vec3();
                let distance = reader.f32();
                planes.push(crate::q1_bsp_records::Plane { normal, distance });
            }
            brushes.push(Brush {
                bounds: box_bounds,
                contents,
                planes,
            });
        }
        if plane_total != expected_planes {
            return Err("BSPX BRUSHLIST: brush plane count differs from model total".to_string());
        }
        models.push(BrushListModel { model, brushes });
    }
    Ok(Some(models))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_decoupled_lightmaps() {
        let mut data = Vec::new();
        data.extend_from_slice(&1u16.to_le_bytes());
        data.extend_from_slice(&2u16.to_le_bytes());
        data.extend_from_slice(&0u32.to_le_bytes());
        data.extend_from_slice(&[0u8; 32]);
        let decoded = read_decoupled_lightmaps(Some(&data), 1).unwrap().unwrap();
        assert_eq!(decoded.len(), 1);
        assert_eq!(decoded[0].width, 1);
    }

    #[test]
    fn rejects_mismatched_counts() {
        let data = vec![0u8; 39];
        assert!(read_decoupled_lightmaps(Some(&data), 1).is_err());
    }
}

/// Face normals plus per-corner vector indices.
#[derive(Clone, Debug, PartialEq)]
pub struct Q1FaceNormals {
    pub vectors: Vec<Vec3>,
    pub indices: Vec<[usize; 3]>,
}

/// Parsed BSPX metadata lumps.
#[derive(Clone, Debug, PartialEq)]
pub struct Q1BspxMetadata {
    pub lightmap_shifts: Option<Vec<u8>>,
    pub lightmap_offsets: Option<Vec<Option<u32>>>,
    pub lightmap_styles: Option<Vec<Vec<u32>>>,
    pub lightmap_styles16: Option<Vec<Vec<u32>>>,
    pub rgb_lighting: Option<Vec<u8>>,
    pub hdr_lighting: Option<Vec<u32>>,
    pub lighting_directions: Option<Vec<u8>>,
    pub vertex_normals: Option<Vec<Vec3>>,
    pub face_normals: Option<Q1FaceNormals>,
}

fn exact<'a>(lumps: &'a [Q1BspxLump], name: &str, length: usize) -> Result<Option<&'a [u8]>, String> {
    let Some(data) = bspx_data(lumps, name) else {
        return Ok(None);
    };
    if data.len() != length {
        return Err(format!("BSPX {name}: expected {length} bytes, got {}", data.len()));
    }
    Ok(Some(data))
}

fn per_face_styles(
    data: Option<&[u8]>,
    face_count: usize,
    wide: bool,
    source: &str,
) -> Result<Option<Vec<Vec<u32>>>, String> {
    let Some(data) = data else {
        return Ok(None);
    };
    let width = if wide { 2 } else { 1 };
    if face_count == 0 {
        if !data.is_empty() {
            return Err(format!("BSPX {source}: styles with no faces"));
        }
        return Ok(Some(Vec::new()));
    }
    if data.len() % (width * face_count) != 0 {
        return Err(format!("BSPX {source}: style count does not match faces"));
    }
    let count = data.len() / (width * face_count);
    let mut reader = LumpReader::new(data);
    let mut result = Vec::with_capacity(face_count);
    for _ in 0..face_count {
        let mut styles = Vec::with_capacity(count);
        for _ in 0..count {
            styles.push(if wide {
                u32::from(reader.u16())
            } else {
                u32::from(reader.u8())
            });
        }
        result.push(styles);
    }
    Ok(Some(result))
}

fn to_vec3(value: crate::q1_bsp_records::Vec3) -> Vec3 {
    Vec3 {
        x: value.x,
        y: value.y,
        z: value.z,
    }
}

fn read_face_normals(data: Option<&[u8]>, corner_count: usize) -> Result<Option<Q1FaceNormals>, String> {
    use crate::q1_bsp_records::check_index;
    let Some(data) = data else {
        return Ok(None);
    };
    let mut reader = LumpReader::new(data);
    let count = reader.u32() as usize;
    let vectors_data = data.get(4..4 + count * 12);
    let Some(vectors_data) = vectors_data else {
        return Err("BSPX FACENORMALS: vectors exceed lump".to_string());
    };
    let mut vectors_reader = LumpReader::new(vectors_data);
    let mut vectors = Vec::with_capacity(count);
    for _ in 0..count {
        vectors.push(to_vec3(vectors_reader.vec3()));
    }
    for _ in 0..count * 3 {
        reader.f32();
    }
    let mut indices = Vec::with_capacity(corner_count);
    for _ in 0..corner_count {
        let normal = reader.u32() as usize;
        let tangent = reader.u32() as usize;
        let bitangent = reader.u32() as usize;
        check_index(normal as i64, count)?;
        check_index(tangent as i64, count)?;
        check_index(bitangent as i64, count)?;
        indices.push([normal, tangent, bitangent]);
    }
    Ok(Some(Q1FaceNormals { vectors, indices }))
}

/// `readBspxMetadata`.
pub fn read_bspx_metadata(
    lumps: &[Q1BspxLump],
    face_count: usize,
    vertex_count: usize,
    corner_count: usize,
) -> Result<Q1BspxMetadata, String> {
    let offsets = exact(lumps, "LMOFFSET", face_count * 4)?;
    let hdr = bspx_data(lumps, "LIGHTING_E5BGR9");
    let normals = exact(lumps, "VERTEXNORMALS", vertex_count * 12)?;
    let lightmap_offsets = match offsets {
        None => None,
        Some(data) => {
            let mut reader = LumpReader::new(data);
            let mut offsets = Vec::with_capacity(face_count);
            for _ in 0..face_count {
                offsets.push(match reader.u32() {
                    0xffff_ffff => None,
                    value => Some(value),
                });
            }
            Some(offsets)
        }
    };
    let hdr_lighting = match hdr {
        None => None,
        Some(data) => {
            if data.len() % 4 != 0 {
                return Err(format!("BSPX LIGHTING_E5BGR9: lump length {} is not a multiple of 4", data.len()));
            }
            let mut reader = LumpReader::new(data);
            let mut values = Vec::with_capacity(data.len() / 4);
            while reader.remaining() > 0 {
                values.push(reader.u32());
            }
            Some(values)
        }
    };
    let vertex_normals = match normals {
        None => None,
        Some(data) => {
            let mut reader = LumpReader::new(data);
            let mut normals = Vec::with_capacity(vertex_count);
            for _ in 0..vertex_count {
                normals.push(to_vec3(reader.vec3()));
            }
            Some(normals)
        }
    };
    Ok(Q1BspxMetadata {
        lightmap_shifts: bspx_data(lumps, "LMSHIFT").map(|data| data.to_vec()),
        lightmap_offsets,
        lightmap_styles: per_face_styles(bspx_data(lumps, "LMSTYLE"), face_count, false, "LMSTYLE")?,
        lightmap_styles16: per_face_styles(bspx_data(lumps, "LMSTYLE16"), face_count, true, "LMSTYLE16")?,
        rgb_lighting: bspx_data(lumps, "RGBLIGHTING").map(|data| data.to_vec()),
        hdr_lighting,
        lighting_directions: bspx_data(lumps, "LIGHTINGDIR").map(|data| data.to_vec()),
        vertex_normals,
        face_normals: read_face_normals(bspx_data(lumps, "FACENORMALS"), corner_count)?,
    })
}

#[cfg(test)]
mod metadata_tests {
    use super::*;

    fn lump(name: &str, data: Vec<u8>) -> Q1BspxLump {
        Q1BspxLump {
            name: name.to_string(),
            offset: 0,
            length: data.len(),
            data,
        }
    }

    #[test]
    fn reads_metadata() {
        let lumps = vec![
            lump("LMOFFSET", vec![8, 0, 0, 0, 0xff, 0xff, 0xff, 0xff]),
            lump("LMSTYLE", vec![1, 2]),
            lump("RGBLIGHTING", vec![1, 2, 3, 4]),
            lump("VERTEXNORMALS", vec![0u8; 12]),
        ];
        let metadata = read_bspx_metadata(&lumps, 2, 1, 0).unwrap();
        assert_eq!(metadata.lightmap_offsets, Some(vec![Some(8), None]));
        assert_eq!(metadata.lightmap_styles, Some(vec![vec![1], vec![2]]));
        assert_eq!(metadata.rgb_lighting, Some(vec![1, 2, 3, 4]));
        assert_eq!(metadata.vertex_normals.unwrap().len(), 1);
    }

    #[test]
    fn rejects_bad_lengths() {
        let lumps = vec![lump("LMOFFSET", vec![1, 2, 3])];
        assert!(read_bspx_metadata(&lumps, 2, 0, 0).is_err());
    }
}
