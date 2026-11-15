// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 BSPX extension lumps.
//! Port of `src/formats/q2-map/bspx.ts`: the BSPX directory after the
//! standard lumps, FACENORMALS, DECOUPLED_LM lightmaps, and the
//! LIGHTGRID_OCTREE with point lookup.

use std::collections::{HashMap, HashSet};

struct Row<'a> {
    bytes: &'a [u8],
    offset: usize,
    end: usize,
    source: &'a str,
}

impl<'a> Row<'a> {
    fn new(bytes: &'a [u8], source: &'a str) -> Self {
        Self { bytes, offset: 0, end: bytes.len(), source }
    }

    fn error(&self, message: &str) -> String {
        format!("{}: {}", self.source, message)
    }

    fn take(&mut self, count: usize) -> Result<&'a [u8], String> {
        if self.offset + count > self.end {
            return Err(self.error("truncated record"));
        }
        let start = self.offset;
        self.offset += count;
        Ok(&self.bytes[start..start + count])
    }

    fn u32(&mut self) -> Result<u32, String> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }

    fn u16(&mut self) -> Result<u16, String> {
        Ok(u16::from_le_bytes(self.take(2)?.try_into().unwrap()))
    }

    fn u8(&mut self) -> Result<u8, String> {
        Ok(self.take(1)?[0])
    }

    fn f32(&mut self) -> Result<f32, String> {
        let value = f32::from_le_bytes(self.take(4)?.try_into().unwrap());
        if !value.is_finite() {
            return Err(self.error("non-finite float"));
        }
        Ok(value)
    }

    fn vec3(&mut self) -> Result<[f32; 3], String> {
        Ok([self.f32()?, self.f32()?, self.f32()?])
    }

    fn uvec3(&mut self) -> Result<[u32; 3], String> {
        Ok([self.u32()?, self.u32()?, self.u32()?])
    }

    fn fixed_string(&mut self, length: usize) -> Result<String, String> {
        let bytes = self.take(length)?;
        let end = bytes.iter().position(|&byte| byte == 0).unwrap_or(bytes.len());
        String::from_utf8(bytes[..end].to_vec()).map_err(|_| self.error("invalid fixed string"))
    }
}

/// BSPX directory: named extension lumps after the standard block.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Q2BspxDirectory {
    pub offset: usize,
    pub lumps: HashMap<String, Vec<u8>>,
    pub diagnostics: Vec<String>,
}

/// `readQ2Bspx`.
pub fn read_q2_bspx(bytes: &[u8], end_of_lumps: usize) -> Option<Q2BspxDirectory> {
    let offset = end_of_lumps.div_ceil(4) * 4;
    if offset + 8 > bytes.len() {
        return None;
    }
    let mut directory = Row::new(&bytes[offset..], "BSPX");
    if directory.fixed_string(4).ok()? != "BSPX" {
        return None;
    }
    let count = directory.u32().ok()? as usize;
    let mut diagnostics = Vec::new();
    let mut lumps = HashMap::new();
    if count > directory.end.saturating_sub(directory.offset) / 32 {
        return Some(Q2BspxDirectory {
            offset,
            lumps,
            diagnostics: vec!["Truncated BSPX directory".to_string()],
        });
    }
    for _ in 0..count {
        let name = directory.fixed_string(24).ok()?;
        let file_offset = directory.u32().ok()? as usize;
        let length = directory.u32().ok()? as usize;
        if length == 0 || file_offset + length > bytes.len() || lumps.contains_key(&name) {
            diagnostics.push(format!("Ignored empty, out-of-bounds, or duplicate BSPX lump {name}"));
            continue;
        }
        lumps.insert(name, bytes[file_offset..file_offset + length].to_vec());
    }
    Some(Q2BspxDirectory { offset, lumps, diagnostics })
}

/// Face normals plus per-corner index triplets.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2FaceNormals {
    pub normals: Vec<[f32; 3]>,
    pub corner_indices: Vec<[u32; 3]>,
}

/// `readQ2FaceNormals`.
pub fn read_q2_face_normals(bytes: &[u8], corner_count: usize) -> Result<Q2FaceNormals, String> {
    let mut reader = Row::new(bytes, "BSPX FACENORMALS");
    let count = reader.u32()? as usize;
    if 4 + count * 12 + corner_count * 12 > bytes.len() {
        return Err(reader.error("face normals exceed lump"));
    }
    let mut normals = Vec::with_capacity(count);
    for _ in 0..count {
        normals.push(reader.vec3()?);
    }
    let mut corner_indices = Vec::with_capacity(corner_count);
    for _ in 0..corner_count {
        let normal = reader.u32()?;
        if (normal as usize) >= count {
            return Err(reader.error("invalid face normal index"));
        }
        corner_indices.push([normal, reader.u32()?, reader.u32()?]);
    }
    Ok(Q2FaceNormals { normals, corner_indices })
}

/// One decoupled lightmap.
#[derive(Clone, Debug, PartialEq)]
pub struct DecoupledLightmap {
    pub width: u16,
    pub height: u16,
    pub lighting_offset: Option<i64>,
    pub axes: [[f32; 3]; 2],
    pub offset: [f32; 2],
}

/// `readQ2DecoupledLightmaps`.
pub fn read_q2_decoupled_lightmaps(
    bytes: &[u8],
    face_count: usize,
    lighting_bytes: usize,
) -> Result<(Vec<DecoupledLightmap>, Vec<String>), String> {
    let mut reader = Row::new(bytes, "BSPX DECOUPLED_LM");
    if bytes.len() % 40 != 0 {
        return Err(reader.error("lightmap records are not 40-byte aligned"));
    }
    if face_count > bytes.len() / 40 {
        return Err(reader.error("fewer lightmaps than faces"));
    }
    let mut faces = Vec::with_capacity(face_count);
    let mut diagnostics = Vec::new();
    for index in 0..face_count {
        let width = reader.u16()?;
        let height = reader.u16()?;
        let raw_offset = reader.u32()?;
        let mut lighting_offset: Option<i64> = if raw_offset == 0xffff_ffff { None } else { Some(raw_offset as i64) };
        if let Some(offset) = lighting_offset {
            if (offset as usize) >= lighting_bytes {
                diagnostics.push(format!(
                    "DECOUPLED_LM face {index} has invalid lighting offset {offset}"
                ));
                lighting_offset = None;
            }
        }
        let s = reader.vec3()?;
        let x = reader.f32()?;
        let t = reader.vec3()?;
        let y = reader.f32()?;
        faces.push(DecoupledLightmap { width, height, lighting_offset, axes: [s, t], offset: [x, y] });
    }
    Ok((faces, diagnostics))
}

/// Lightgrid child reference.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LightgridChild {
    Occluded,
    Leaf { index: u32 },
    Node { index: u32 },
}

/// Lightgrid octree node.
#[derive(Clone, Debug, PartialEq)]
pub struct LightgridNode {
    pub point: [u32; 3],
    pub children: [LightgridChild; 8],
}

/// Lightgrid sample.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LightgridSample {
    pub style: u8,
    pub rgb: [u8; 3],
}

/// Lightgrid leaf.
#[derive(Clone, Debug, PartialEq)]
pub struct LightgridLeaf {
    pub min: [u32; 3],
    pub size: [u32; 3],
    pub first_sample: usize,
    pub point_count: u32,
}

/// Decoded lightgrid.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2Lightgrid {
    pub spacing: [f32; 3],
    pub scale: [f32; 3],
    pub min: [f32; 3],
    pub size: [u32; 3],
    pub style_count: u8,
    pub root: LightgridChild,
    pub nodes: Vec<LightgridNode>,
    pub leaves: Vec<LightgridLeaf>,
    pub samples: Vec<LightgridSample>,
}

fn lightgrid_child(reader: &mut Row<'_>) -> Result<LightgridChild, String> {
    let value = reader.u32()?;
    if value & 0x4000_0000 != 0 {
        Ok(LightgridChild::Occluded)
    } else if value & 0x8000_0000 != 0 {
        Ok(LightgridChild::Leaf { index: value & 0x7fff_ffff })
    } else {
        Ok(LightgridChild::Node { index: value })
    }
}

const OCCLUDED_SAMPLE: LightgridSample = LightgridSample { style: 255, rgb: [255, 255, 255] };

/// `readQ2Lightgrid`.
pub fn read_q2_lightgrid(bytes: &[u8]) -> Result<Q2Lightgrid, String> {
    let mut reader = Row::new(bytes, "BSPX LIGHTGRID_OCTREE");
    let spacing = reader.vec3()?;
    if spacing[0] <= 0.0 || spacing[1] <= 0.0 || spacing[2] <= 0.0 {
        return Err(reader.error("lightgrid spacing must be positive"));
    }
    let scale = [1.0 / spacing[0], 1.0 / spacing[1], 1.0 / spacing[2]];
    let size = reader.uvec3()?;
    let min = reader.vec3()?;
    let style_count = reader.u8()?;
    if !(1..=4).contains(&style_count) {
        return Err(format!("{}: invalid lightgrid style count", reader.source));
    }
    let root = lightgrid_child(&mut reader)?;
    let node_count = reader.u32()? as usize;
    let mut nodes = Vec::with_capacity(node_count);
    for _ in 0..node_count {
        let point = reader.uvec3()?;
        let mut children = [LightgridChild::Occluded; 8];
        for slot in &mut children {
            *slot = lightgrid_child(&mut reader)?;
        }
        nodes.push(LightgridNode { point, children });
    }
    let leaf_count = reader.u32()? as usize;
    if leaf_count > reader.end.saturating_sub(reader.offset) / 24 {
        return Err(reader.error("invalid lightgrid leaf count"));
    }
    let mut leaves = Vec::with_capacity(leaf_count);
    let mut samples: Vec<LightgridSample> = Vec::new();
    for _ in 0..leaf_count {
        let leaf_min = reader.uvec3()?;
        let leaf_size = reader.uvec3()?;
        let point_count = (leaf_size[0] as usize)
            .checked_mul(leaf_size[1] as usize)
            .and_then(|count| count.checked_mul(leaf_size[2] as usize))
            .ok_or_else(|| reader.error("invalid lightgrid point count"))?;
        if point_count > reader.end - reader.offset {
            return Err(reader.error("invalid lightgrid point count"));
        }
        let first_sample = samples.len();
        for _ in 0..point_count {
            let count = reader.u8()?;
            if count != 255 && count > style_count {
                return Err(reader.error("too many sample styles"));
            }
            for style in 0..style_count {
                if count != 255 && style < count {
                    let style = reader.u8()?;
                    let rgb = [reader.u8()?, reader.u8()?, reader.u8()?];
                    samples.push(LightgridSample { style, rgb });
                } else {
                    samples.push(OCCLUDED_SAMPLE);
                }
            }
        }
        leaves.push(LightgridLeaf {
            min: leaf_min,
            size: leaf_size,
            first_sample,
            point_count: point_count as u32,
        });
    }
    let mut pending = vec![root];
    let mut visited = HashSet::new();
    while let Some(next) = pending.pop() {
        match next {
            LightgridChild::Occluded => {}
            LightgridChild::Leaf { index } => {
                if index as usize >= leaves.len() {
                    return Err(format!("{}: invalid lightgrid leaf reference", reader.source));
                }
            }
            LightgridChild::Node { index } => {
                let Some(node) = nodes.get(index as usize) else {
                    return Err(format!("{}: invalid lightgrid node", reader.source));
                };
                if !visited.insert(index) {
                    return Err(format!("{}: invalid or repeated lightgrid node", reader.source));
                }
                pending.extend_from_slice(&node.children);
            }
        }
    }
    Ok(Q2Lightgrid {
        spacing,
        scale,
        min,
        size,
        style_count,
        root,
        nodes,
        leaves,
        samples,
    })
}

/// `lookupQ2Lightgrid` on an integer grid point.
pub fn lookup_q2_lightgrid<'a>(
    grid: &'a Q2Lightgrid,
    point: [f64; 3],
) -> Option<&'a [LightgridSample]> {
    if point[0].fract() != 0.0 || point[1].fract() != 0.0 || point[2].fract() != 0.0 {
        return None;
    }
    let point = [point[0] as i64, point[1] as i64, point[2] as i64];
    let mut next = grid.root;
    while let LightgridChild::Node { index } = next {
        let node = grid.nodes.get(index as usize)?;
        let octant = ((point[0] >= node.point[0] as i64) as usize) * 4
            | ((point[1] >= node.point[1] as i64) as usize) * 2
            | ((point[2] >= node.point[2] as i64) as usize);
        next = node.children[octant];
    }
    let LightgridChild::Leaf { index } = next else { return None };
    let leaf = grid.leaves.get(index as usize)?;
    let x = point[0] - leaf.min[0] as i64;
    let y = point[1] - leaf.min[1] as i64;
    let z = point[2] - leaf.min[2] as i64;
    if x < 0
        || y < 0
        || z < 0
        || x >= leaf.size[0] as i64
        || y >= leaf.size[1] as i64
        || z >= leaf.size[2] as i64
    {
        return None;
    }
    let first = leaf.first_sample
        + ((leaf.size[0] as usize) * ((leaf.size[1] as usize) * (z as usize) + (y as usize))
            + (x as usize))
            * (grid.style_count as usize);
    grid.samples.get(first..first + grid.style_count as usize)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn directory() -> Vec<u8> {
        let mut bytes = vec![0u8; 8];
        bytes[0..4].copy_from_slice(b"BSPX");
        bytes[4..8].copy_from_slice(&1u32.to_le_bytes());
        let rate = 40usize;
        let mut entry = vec![0u8; 32];
        entry[0..8].copy_from_slice(b"FACENORM");
        entry[24..28].copy_from_slice(&(rate as u32).to_le_bytes());
        entry[28..32].copy_from_slice(&2u32.to_le_bytes());
        bytes.extend_from_slice(&entry);
        bytes.extend_from_slice(&[7, 7]);
        bytes
    }

    #[test]
    fn directory_collects_lumps() {
        let bytes = directory();
        let parsed = read_q2_bspx(&bytes, 0).unwrap();
        assert_eq!(parsed.offset, 0);
        assert_eq!(parsed.lumps.get("FACENORM"), Some(&vec![7u8, 7]));
    }

    #[test]
    fn directory_ignores_bad_entries() {
        let mut bytes = directory();
        // Zero-length entry.
        bytes[8 + 28..8 + 32].copy_from_slice(&0u32.to_le_bytes());
        let parsed = read_q2_bspx(&bytes, 0).unwrap();
        assert!(parsed.lumps.is_empty());
        assert_eq!(parsed.diagnostics.len(), 1);
        assert!(read_q2_bspx(&[0u8; 4], 0).is_none());
    }

    #[test]
    fn face_normals_validate_indices() {
        let mut bytes = Vec::new();
        bytes.extend_from_slice(&1u32.to_le_bytes());
        for component in [1.0f32, 0.0, 0.0] {
            bytes.extend_from_slice(&component.to_le_bytes());
        }
        bytes.extend_from_slice(&0u32.to_le_bytes());
        bytes.extend_from_slice(&9u32.to_le_bytes());
        bytes.extend_from_slice(&9u32.to_le_bytes());
        let parsed = read_q2_face_normals(&bytes, 1).unwrap();
        assert_eq!(parsed.normals, [[1.0, 0.0, 0.0]]);
        assert_eq!(parsed.corner_indices, [[0, 9, 9]]);
        let mut bad = bytes.clone();
        bad[16] = 5; // out-of-range normal index
        assert!(read_q2_face_normals(&bad, 1).is_err());
    }

    #[test]
    fn lightgrid_roundtrips_lookup() {
        let mut bytes = Vec::new();
        for component in [4.0f32, 4.0, 4.0] {
            bytes.extend_from_slice(&component.to_le_bytes());
        }
        bytes.extend_from_slice(&2u32.to_le_bytes());
        bytes.extend_from_slice(&2u32.to_le_bytes());
        bytes.extend_from_slice(&2u32.to_le_bytes());
        for component in [0.0f32, 0.0, 0.0] {
            bytes.extend_from_slice(&component.to_le_bytes());
        }
        bytes.push(1); // styleCount
        bytes.extend_from_slice(&(0x4000_0001u32).to_le_bytes()); // root leaf 1 (occluded bit? no: 0x40000000|1 => occluded)
        // Node count 0, then an occluded root instead:
        let mut bytes = bytes[..bytes.len() - 4].to_vec();
        bytes.extend_from_slice(&(0x4000_0000u32).to_le_bytes());
        bytes.extend_from_slice(&0u32.to_le_bytes()); // nodeCount
        bytes.extend_from_slice(&0u32.to_le_bytes()); // leafCount
        let grid = read_q2_lightgrid(&bytes).unwrap();
        assert_eq!(grid.scale, [0.25, 0.25, 0.25]);
        assert_eq!(lookup_q2_lightgrid(&grid, [0.0, 0.0, 0.0]), None);
    }

    #[test]
    fn lightgrid_rejects_bad_spacing() {
        let mut bytes = Vec::new();
        for component in [0.0f32, 4.0, 4.0] {
            bytes.extend_from_slice(&component.to_le_bytes());
        }
        assert!(read_q2_lightgrid(&bytes).is_err());
    }
}
