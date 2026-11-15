// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 BSP29/BSP2 top-level reader.
//! Port of `readQ1Bsp` and `selectLighting` from
//! `src/formats/q1-map/index.ts`. Record decoding lives in
//! `q1_bsp_records.rs` / `q1_bsp_extensions.rs`.

use crate::q1_bsp_extensions::{
    bspx_data, read_bspx, read_bspx_metadata, read_brush_list, read_decoupled_lightmaps, Q1BspxLump,
    Q1BspxMetadata, Q1Lump,
};
use crate::q1_bsp_records::{
    read_clipnodes, read_edges, read_faces, read_leaves, read_models, read_nodes, read_planes,
    read_texture_info, BspEdge, BspFace, BspNode, BspPlane, LumpReader, Q1BspFormat, Q1ClipNode,
    Q1Leaf, Q1TextureInfo, Q1WorldModel,
};
use crate::q1_lit::read_q1_lit;
use crate::q1_textures::{read_textures, Q1TextureLump};
use quake_foundation::reader::BinaryReader;

pub const Q1_BSP_VERSION: u32 = 29;
pub const Q1_BSP2_VERSION: u32 = 0x3250_5342;
pub const Q1_2PSB_VERSION: u32 = 0x4253_5032;
pub const Q1_QUAKE64_VERSION: u32 = 0x5136_3420;

const LUMP_NAMES: [&str; 15] = [
    "entities",
    "planes",
    "textures",
    "vertices",
    "visibility",
    "nodes",
    "textureInfo",
    "faces",
    "lighting",
    "clipnodes",
    "leaves",
    "leafFaces",
    "edges",
    "surfaceEdges",
    "models",
];

/// One directory lump (owned copy).
#[derive(Clone, Debug)]
pub struct BspLump {
    pub name: String,
    pub offset: usize,
    pub length: usize,
    pub data: Vec<u8>,
}

/// BSP lighting selection (`BspLighting`).
#[derive(Clone, Debug, PartialEq)]
pub enum BspLighting {
    Rgb8 { source: String, samples: Vec<u8> },
    Luminance8 { samples: Vec<u8> },
}

/// Assembled Q1 map (`Q1Map`).
/// (No Debug/Clone: several record types do not implement them.)
pub struct Q1Map {
    pub format: Q1BspFormat,
    pub version: u32,
    pub lumps: Vec<BspLump>,
    pub bspx: Vec<Q1BspxLump>,
    pub bspx_metadata: Q1BspxMetadata,
    pub entities: Vec<u8>,
    pub planes: Vec<BspPlane>,
    pub vertices: Vec<[f32; 3]>,
    pub textures: Q1TextureLump,
    pub texture_info: Vec<Q1TextureInfo>,
    pub faces: Vec<BspFace>,
    pub models: Vec<Q1WorldModel>,
    pub nodes: Vec<BspNode>,
    pub leaves: Vec<Q1Leaf>,
    pub edges: Vec<BspEdge>,
    pub clipnodes: Vec<Q1ClipNode>,
    pub surface_edges: Vec<i32>,
    pub leaf_faces: Vec<i32>,
    pub visibility: Vec<u8>,
    pub monochrome_lighting: Vec<u8>,
    pub lighting: BspLighting,
}

fn format_for(version: u32, source: &str) -> Result<Q1BspFormat, String> {
    match version {
        Q1_BSP_VERSION => Ok(Q1BspFormat::Bsp29),
        Q1_BSP2_VERSION => Ok(Q1BspFormat::Bsp2),
        Q1_2PSB_VERSION => Ok(Q1BspFormat::TwoPsb),
        _ => Err(format!("{source}: unsupported Quake BSP version {version}")),
    }
}

/// `selectLighting`.
pub fn select_lighting(
    monochrome: &[u8],
    rgb: Option<&[u8]>,
    lit: Option<&[u8]>,
    packed: Option<&[u8]>,
) -> Result<BspLighting, String> {
    if let Some(packed) = packed {
        if packed.len() % 2 != 0 {
            return Err("Quake64 lighting: incomplete packed RGB sample".to_string());
        }
    }
    let sample_count = match packed {
        Some(packed) => packed.len() / 2,
        None => monochrome.len(),
    };
    if let Some(lit) = lit {
        if let Ok(samples) = read_q1_lit(lit, if sample_count > 0 { Some(sample_count) } else { None }) {
            return Ok(BspLighting::Rgb8 {
                source: "lit".to_string(),
                samples,
            });
        }
    }
    if let Some(rgb) = rgb {
        if rgb.len() % 3 != 0 || (sample_count > 0 && rgb.len() != sample_count * 3) {
            return Err("BSPX RGBLIGHTING: RGB sample count differs from BSP lighting".to_string());
        }
        return Ok(BspLighting::Rgb8 {
            source: "bspx".to_string(),
            samples: rgb.to_vec(),
        });
    }
    if let Some(packed) = packed {
        let mut samples = vec![0u8; sample_count * 3];
        for i in 0..sample_count {
            let first = packed[i * 2];
            let second = packed[i * 2 + 1];
            samples[i * 3] = first & 0xf8;
            samples[i * 3 + 1] = ((first & 7) << 5) | ((second & 0xc0) >> 5);
            samples[i * 3 + 2] = (second & 0x3f) << 2;
        }
        return Ok(BspLighting::Rgb8 {
            source: "bsp".to_string(),
            samples,
        });
    }
    Ok(BspLighting::Luminance8 {
        samples: monochrome.to_vec(),
    })
}

fn check_index(value: i64, length: usize, label: &str) -> Result<(), String> {
    if value < 0 || value as usize >= length {
        return Err(format!("{label}: index {value} out of range"));
    }
    Ok(())
}

fn check_range(first: i64, count: i64, length: usize, label: &str) -> Result<(), String> {
    if first < 0 || count < 0 || first + count > length as i64 {
        return Err(format!("{label}: range {first}+{count} out of bounds"));
    }
    Ok(())
}

/// `validateReferences` (index/range half; acyclic check follows below).
fn validate_references(map: &Q1Map, source: &str, brush_list_present: bool) -> Result<(), String> {
    for edge in &map.edges {
        for vertex in edge.vertices {
            check_index(vertex as i64, map.vertices.len(), &format!("{source}:edge vertex"))?;
        }
    }
    for edge in &map.surface_edges {
        check_index(edge.unsigned_abs() as i64, map.edges.len(), &format!("{source}:surface edge"))?;
    }
    for face in &map.leaf_faces {
        check_index(*face as i64, map.faces.len(), &format!("{source}:leaf face"))?;
    }
    for info in &map.texture_info {
        if !map.textures.textures.is_empty() {
            check_index(info.texture as i64, map.textures.textures.len(), &format!("{source}:miptex"))?;
        }
    }
    let lighting_count = std::cmp::max(
        map.monochrome_lighting.len(),
        match &map.lighting {
            BspLighting::Rgb8 { samples, .. } => samples.len() / 3,
            BspLighting::Luminance8 { samples } => samples.len(),
        },
    );
    let lighting_count =
        std::cmp::max(lighting_count, map.bspx_metadata.hdr_lighting.as_ref().map_or(0, Vec::len));
    for face in &map.faces {
        check_index(face.plane as i64, map.planes.len(), &format!("{source}:face plane"))?;
        check_index(
            face.texture_info as i64,
            map.texture_info.len(),
            &format!("{source}:face texture info"),
        )?;
        check_range(face.edges.first as i64, face.edges.count as i64, map.surface_edges.len(), &format!("{source}:face edges"))?;
        if let Some(offset) = face.lighting_offset {
            if lighting_count > 0 {
                check_index(offset as i64, lighting_count, &format!("{source}:face lighting"))?;
            }
        }
    }
    for leaf in &map.leaves {
        check_range(leaf.faces.first as i64, leaf.faces.count as i64, map.leaf_faces.len(), &format!("{source}:leaf faces"))?;
        if let Some(offset) = leaf.visibility_offset {
            if !map.visibility.is_empty() {
                check_index(offset as i64, map.visibility.len(), &format!("{source}:leaf visibility"))?;
            }
        }
    }
    for node in &map.nodes {
        check_index(node.plane as i64, map.planes.len(), &format!("{source}:node plane"))?;
        check_range(node.faces.first as i64, node.faces.count as i64, map.faces.len(), &format!("{source}:node faces"))?;
        for child in &node.children {
            match child {
                crate::q1_bsp_records::BspChild::Node { index } => check_index(
                    *index as i64,
                    map.nodes.len(),
                    &format!("{source}:node child"),
                )?,
                crate::q1_bsp_records::BspChild::Leaf { index } => check_index(
                    *index as i64,
                    map.leaves.len(),
                    &format!("{source}:node child"),
                )?,
            }
        }
    }
    for node in &map.clipnodes {
        check_index(node.plane as i64, map.planes.len(), &format!("{source}:clipnode plane"))?;
        for child in &node.children {
            if let crate::q1_bsp_records::Q1ClipChild::ClipNode { index } = child {
                check_index(*index as i64, map.clipnodes.len(), &format!("{source}:clipnode child"))?;
            }
        }
    }
    for model in &map.models {
        check_range(model.faces.first as i64, model.faces.count as i64, map.faces.len(), &format!("{source}:model faces"))?;
        check_range(0, model.visible_leaves as i64, map.leaves.len().saturating_sub(1), &format!("{source}:model visible leaves"))?;
        for (hull, headnode) in model.headnodes.iter().enumerate() {
            if hull == 0 {
                if *headnode >= 0 {
                    check_index(*headnode as i64, map.nodes.len(), &format!("{source}:model headnode"))?;
                } else {
                    check_index((-1 - headnode) as i64, map.leaves.len(), &format!("{source}:model head leaf"))?;
                }
            } else if hull < 3 && *headnode >= 0 && (!map.clipnodes.is_empty() || !brush_list_present) {
                check_index(*headnode as i64, map.clipnodes.len(), &format!("{source}:model clip headnode"))?;
            }
        }
    }
    // Acyclicity of drawing and clipnode trees.
    let mut drawing_roots = Vec::new();
    let mut clip_roots = Vec::new();
    for model in &map.models {
        for (hull, headnode) in model.headnodes.iter().enumerate() {
            if *headnode < 0 || hull > 2 {
                continue;
            }
            if hull == 0 {
                drawing_roots.push(*headnode as usize);
            } else if !map.clipnodes.is_empty() {
                clip_roots.push(*headnode as usize);
            }
        }
    }
    require_acyclic(&drawing_roots, |node| {
        map.nodes
            .get(node)
            .map(|entry| {
                entry
                    .children
                    .iter()
                    .filter_map(|child| match child {
                        crate::q1_bsp_records::BspChild::Node { index } => Some(*index as usize),
                        _ => None,
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default()
    }, &format!("{source}:drawing nodes"))?;
    require_acyclic(&clip_roots, |node| {
        map.clipnodes
            .get(node)
            .map(|entry| {
                entry
                    .children
                    .iter()
                    .filter_map(|child| match child {
                        crate::q1_bsp_records::Q1ClipChild::ClipNode { index } => Some(*index as usize),
                        _ => None,
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default()
    }, &format!("{source}:clipnodes"))?;
    Ok(())
}

fn require_acyclic(roots: &[usize], successors: impl Fn(usize) -> Vec<usize>, source: &str) -> Result<(), String> {
    let mut complete = std::collections::HashSet::new();
    let mut active = std::collections::HashSet::new();
    for root in roots {
        let mut pending = vec![(*root, false)];
        while let Some((node, leaving)) = pending.pop() {
            if leaving {
                active.remove(&node);
                complete.insert(node);
                continue;
            }
            if complete.contains(&node) {
                continue;
            }
            if active.contains(&node) {
                return Err(format!("{source}: cycle at node {node}"));
            }
            active.insert(node);
            pending.push((node, true));
            for next in successors(node) {
                pending.push((next, false));
            }
        }
    }
    Ok(())
}

/// `readQ1Bsp` (header, directory, lumps, assembly, validation).
pub fn read_q1_bsp(data: &[u8], source: &str) -> Result<Q1Map, String> {
    if data.len() < 4 {
        return Err(format!("{source}: truncated header"));
    }
    let version = u32::from_le_bytes(data[0..4].try_into().unwrap());
    let format = format_for(version, source)?;
    let layout = format;
    if data.len() < 124 {
        return Err(format!("{source}: truncated BSP directory"));
    }
    let mut directory = BinaryReader::with_source(&data[4..], source);
    let mut lumps: Vec<BspLump> = Vec::with_capacity(LUMP_NAMES.len());
    for name in LUMP_NAMES {
        let offset = directory
            .i32()
            .map_err(|error| error.message.clone())?;
        let length = directory
            .i32()
            .map_err(|error| error.message.clone())?;
        if length > 0 && offset < 124 {
            return Err(format!("{source}: {name} overlaps BSP header"));
        }
        // Validate the lump span against the file.
        if offset < 0 || length < 0 || offset as usize + length as usize > data.len() {
            return Err(format!("{source}: {name} lump outside file"));
        }
        lumps.push(BspLump {
            name: name.to_string(),
            offset: offset as usize,
            length: length as usize,
            data: data[offset as usize..(offset + length) as usize].to_vec(),
        });
    }
    let lump = |name: &str| -> Result<&[u8], String> {
        lumps
            .iter()
            .find(|entry| entry.name == name)
            .map(|entry| entry.data.as_slice())
            .ok_or_else(|| format!("Missing required BSP directory entry {name}"))
    };
    let bspx_spans: Vec<Q1Lump> = lumps
        .iter()
        .map(|entry| Q1Lump {
            offset: entry.offset,
            length: entry.length,
        })
        .collect();
    let bspx = read_bspx(data, &bspx_spans);
    let planes = read_planes(&mut LumpReader::new(lump("planes")?));
    let vertices: Vec<[f32; 3]> = {
        let mut reader = LumpReader::new(lump("vertices")?);
        let mut out = Vec::new();
        let count = reader.len() / 12;
        for _ in 0..count {
            let v = reader.vec3();
            out.push([v.x, v.y, v.z]);
        }
        out
    };
    let texture_data =
        read_textures(&mut BinaryReader::with_source(lump("textures")?, source), false)?;
    let mut faces = read_faces(&mut LumpReader::new(lump("faces")?), layout);
    if layout == Q1BspFormat::Bsp29 {
        for face in &mut faces {
            if let Some(offset) = face.lighting_offset {
                if offset % 2 != 0 {
                    return Err(format!("{source}: unaligned Quake64 lighting offset"));
                }
                face.lighting_offset = Some(offset / 2);
            }
        }
    }
    let models = read_models(&mut LumpReader::new(lump("models")?));
    let bspx_metadata = read_bspx_metadata(
        &bspx,
        faces.len(),
        vertices.len(),
        faces.iter().map(|face| face.edges.count as usize).sum(),
    )?;
    let entities = lump("entities")?.to_vec();
    let surface_edges: Vec<i32> = {
        let mut reader = LumpReader::new(lump("surfaceEdges")?);
        let mut out = Vec::new();
        while reader.remaining() >= 4 {
            out.push(reader.i32());
        }
        out
    };
    let leaf_faces: Vec<i32> = {
        let mut reader = LumpReader::new(lump("leafFaces")?);
        let mut out = Vec::new();
        while reader.remaining() >= 4 {
            out.push(reader.i32());
        }
        out
    };
    let nodes = read_nodes(&mut LumpReader::new(lump("nodes")?), layout);
    let leaves = read_leaves(&mut LumpReader::new(lump("leaves")?), layout);
    let edges = read_edges(&mut LumpReader::new(lump("edges")?), layout);
    let clipnodes = read_clipnodes(&mut LumpReader::new(lump("clipnodes")?), layout);
    let texture_info = read_texture_info(&mut LumpReader::new(lump("textureInfo")?));
    let visibility = lump("visibility")?.to_vec();
    let stored_lighting = lump("lighting")?.to_vec();
    let monochrome_lighting = stored_lighting.clone();
    let lighting = select_lighting(
        &monochrome_lighting,
        bspx_metadata.rgb_lighting.as_deref(),
        None,
        None,
    )?;
    // Exercise the extension readers so corrupt data fails at load.
    let _decoupled = read_decoupled_lightmaps(bspx_data(&bspx, "DECOUPLED_LM"), faces.len())?;
    let brush_list = read_brush_list(bspx_data(&bspx, "BRUSHLIST"), models.len())?;
    let map = Q1Map {
        format,
        version,
        lumps,
        bspx,
        bspx_metadata,
        entities,
        planes,
        vertices,
        textures: texture_data,
        texture_info,
        faces,
        models,
        nodes,
        leaves,
        edges,
        clipnodes,
        surface_edges,
        leaf_faces,
        visibility,
        monochrome_lighting,
        lighting,
    };
    validate_references(&map, source, brush_list.is_some())?;
    Ok(map)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn build_bsp(lumps: &[(&str, Vec<u8>)]) -> Vec<u8> {
        let mut data = Vec::new();
        data.extend_from_slice(&Q1_BSP_VERSION.to_le_bytes());
        let mut offset = 124i32;
        let mut directory = Vec::new();
        let empty = Vec::new();
        for name in LUMP_NAMES {
            let bytes = lumps
                .iter()
                .find(|(n, _)| *n == name)
                .map(|(_, bytes)| bytes)
                .unwrap_or(&empty);
            if bytes.is_empty() {
                directory.extend_from_slice(&0i32.to_le_bytes());
                directory.extend_from_slice(&0i32.to_le_bytes());
            } else {
                directory.extend_from_slice(&offset.to_le_bytes());
                directory.extend_from_slice(&(bytes.len() as i32).to_le_bytes());
                offset += bytes.len() as i32;
            }
        }
        assert_eq!(directory.len(), 120);
        data.extend_from_slice(&directory);
        for name in LUMP_NAMES {
            if let Some((_, bytes)) = lumps.iter().find(|(n, _)| *n == name) {
                data.extend_from_slice(bytes);
            }
        }
        data
    }

    fn minimal_bsp() -> Vec<u8> {
        // 1 plane (24 bytes)
        let mut planes = Vec::new();
        planes.extend_from_slice(&1.0f32.to_le_bytes());
        planes.extend_from_slice(&0.0f32.to_le_bytes());
        planes.extend_from_slice(&0.0f32.to_le_bytes());
        planes.extend_from_slice(&64.0f32.to_le_bytes());
        planes.extend_from_slice(&0i32.to_le_bytes());
        planes.extend_from_slice(&0i32.to_le_bytes());
        // 1 leaf (28 bytes): contents -1, visoff -1, bounds 12, faces 4, ambient 4
        let mut leaves = Vec::new();
        leaves.extend_from_slice(&(-1i32).to_le_bytes());
        leaves.extend_from_slice(&(-1i32).to_le_bytes());
        for _ in 0..3 {
            leaves.extend_from_slice(&0i32.to_le_bytes());
        }
        leaves.extend_from_slice(&0u16.to_le_bytes());
        leaves.extend_from_slice(&0u16.to_le_bytes());
        leaves.extend_from_slice(&[0u8; 4]);
        // empty texture lump (count 0)
        let textures = vec![0u8; 4];
        // 1 model (64 bytes): bounds 24, origin 12, headnodes 16, visible 4, faces 8
        let mut models = Vec::new();
        for _ in 0..9 {
            models.extend_from_slice(&0i32.to_le_bytes());
        }
        models.extend_from_slice(&(-1i32).to_le_bytes());
        models.extend_from_slice(&(-1i32).to_le_bytes());
        models.extend_from_slice(&(-1i32).to_le_bytes());
        models.extend_from_slice(&(-1i32).to_le_bytes());
        models.extend_from_slice(&0i32.to_le_bytes());
        models.extend_from_slice(&0i32.to_le_bytes());
        models.extend_from_slice(&0i32.to_le_bytes());
        assert_eq!(models.len(), 64);
        build_bsp(&[
            ("planes", planes),
            ("leaves", leaves),
            ("textures", textures),
            ("models", models),
        ])
    }

    #[test]
    fn reads_minimal_bsp() {
        let data = minimal_bsp();
        let map = read_q1_bsp(&data, "test.bsp").unwrap();
        assert_eq!(map.planes.len(), 1);
        assert_eq!(map.leaves.len(), 1);
        assert_eq!(map.models.len(), 1);
        assert_eq!(map.format, Q1BspFormat::Bsp29);
    }

    #[test]
    fn rejects_bad_version_and_truncation() {
        assert!(read_q1_bsp(b"XXXX", "test.bsp").is_err());
        assert!(read_q1_bsp(&[0u8; 40], "test.bsp").is_err());
    }

    #[test]
    fn select_lighting_variants() {
        // monochrome passthrough
        let lighting = select_lighting(&[1, 2, 3], None, None, None).unwrap();
        assert!(matches!(lighting, BspLighting::Luminance8 { .. }));
        // .lit honored when it matches the sample count
        let mut lit = Vec::new();
        lit.extend_from_slice(b"QLIT");
        lit.extend_from_slice(&1u32.to_le_bytes());
        lit.extend_from_slice(&[9, 8, 7]);
        let mut big_lit = Vec::new();
        big_lit.extend_from_slice(b"QLIT");
        big_lit.extend_from_slice(&1u32.to_le_bytes());
        big_lit.extend_from_slice(&[9, 8, 7, 6, 5, 4, 3, 2, 1]);
        let lighting = select_lighting(&[1, 2, 3], None, Some(&big_lit), None).unwrap();
        match lighting {
            BspLighting::Rgb8 { source, samples } => {
                assert_eq!(source, "lit");
                assert_eq!(samples, [9, 8, 7, 6, 5, 4, 3, 2, 1]);
            }
            _ => panic!("expected rgb8"),
        }
        // mismatched .lit falls back to monochrome
        let mut bad_lit = Vec::new();
        bad_lit.extend_from_slice(b"QLIT");
        bad_lit.extend_from_slice(&1u32.to_le_bytes());
        bad_lit.extend_from_slice(&[9, 8, 7, 6, 5, 4]);
        let lighting = select_lighting(&[1, 2, 3], None, Some(&bad_lit), None).unwrap();
        assert!(matches!(lighting, BspLighting::Luminance8 { .. }));
        // Quake64 packed unpacking
        let lighting = select_lighting(&[], None, None, Some(&[0xff, 0xff])).unwrap();
        match lighting {
            BspLighting::Rgb8 { samples, .. } => assert_eq!(samples, [0xf8, 0xe6, 0xfc]),
            _ => panic!("expected rgb8"),
        }
    }
}
