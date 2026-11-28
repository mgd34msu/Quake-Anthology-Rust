// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 BSP29/BSP2 top-level reader.
//! Port of `readQ1Bsp` and `selectLighting` from
//! `src/formats/q1-map/index.ts`. Record decoding lives in
//! `q1_bsp_records.rs` / `q1_bsp_extensions.rs`.

use crate::q1_bsp_extensions::{
    bspx_data, read_brush_list, read_bspx, read_bspx_metadata, read_decoupled_lightmaps,
    Q1BspxLump, Q1BspxMetadata, Q1Lump,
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
        Q1_BSP_VERSION | Q1_QUAKE64_VERSION => Ok(Q1BspFormat::Bsp29),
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
        if let Ok(samples) = read_q1_lit(
            lit,
            if sample_count > 0 {
                Some(sample_count)
            } else {
                None
            },
        ) {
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
            check_index(
                vertex as i64,
                map.vertices.len(),
                &format!("{source}:edge vertex"),
            )?;
        }
    }
    for edge in &map.surface_edges {
        check_index(
            edge.unsigned_abs() as i64,
            map.edges.len(),
            &format!("{source}:surface edge"),
        )?;
    }
    for face in &map.leaf_faces {
        check_index(
            *face as i64,
            map.faces.len(),
            &format!("{source}:leaf face"),
        )?;
    }
    for info in &map.texture_info {
        if !map.textures.textures.is_empty() {
            check_index(
                info.texture as i64,
                map.textures.textures.len(),
                &format!("{source}:miptex"),
            )?;
        }
    }
    let lighting_count = std::cmp::max(
        map.monochrome_lighting.len(),
        match &map.lighting {
            BspLighting::Rgb8 { samples, .. } => samples.len() / 3,
            BspLighting::Luminance8 { samples } => samples.len(),
        },
    );
    let lighting_count = std::cmp::max(
        lighting_count,
        map.bspx_metadata.hdr_lighting.as_ref().map_or(0, Vec::len),
    );
    for face in &map.faces {
        check_index(
            face.plane as i64,
            map.planes.len(),
            &format!("{source}:face plane"),
        )?;
        check_index(
            face.texture_info as i64,
            map.texture_info.len(),
            &format!("{source}:face texture info"),
        )?;
        check_range(
            face.edges.first as i64,
            face.edges.count as i64,
            map.surface_edges.len(),
            &format!("{source}:face edges"),
        )?;
        if let Some(offset) = face.lighting_offset {
            if lighting_count > 0 {
                check_index(
                    offset as i64,
                    lighting_count,
                    &format!("{source}:face lighting"),
                )?;
            }
        }
    }
    for leaf in &map.leaves {
        check_range(
            leaf.faces.first as i64,
            leaf.faces.count as i64,
            map.leaf_faces.len(),
            &format!("{source}:leaf faces"),
        )?;
        if let Some(offset) = leaf.visibility_offset {
            if !map.visibility.is_empty() {
                check_index(
                    offset as i64,
                    map.visibility.len(),
                    &format!("{source}:leaf visibility"),
                )?;
            }
        }
    }
    for node in &map.nodes {
        check_index(
            node.plane as i64,
            map.planes.len(),
            &format!("{source}:node plane"),
        )?;
        check_range(
            node.faces.first as i64,
            node.faces.count as i64,
            map.faces.len(),
            &format!("{source}:node faces"),
        )?;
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
        check_index(
            node.plane as i64,
            map.planes.len(),
            &format!("{source}:clipnode plane"),
        )?;
        for child in &node.children {
            if let crate::q1_bsp_records::Q1ClipChild::ClipNode { index } = child {
                check_index(
                    *index as i64,
                    map.clipnodes.len(),
                    &format!("{source}:clipnode child"),
                )?;
            }
        }
    }
    for model in &map.models {
        check_range(
            model.faces.first as i64,
            model.faces.count as i64,
            map.faces.len(),
            &format!("{source}:model faces"),
        )?;
        check_range(
            0,
            model.visible_leaves as i64,
            map.leaves.len().saturating_sub(1),
            &format!("{source}:model visible leaves"),
        )?;
        for (hull, headnode) in model.headnodes.iter().enumerate() {
            if hull == 0 {
                if *headnode >= 0 {
                    check_index(
                        *headnode as i64,
                        map.nodes.len(),
                        &format!("{source}:model headnode"),
                    )?;
                } else {
                    check_index(
                        (-1 - headnode) as i64,
                        map.leaves.len(),
                        &format!("{source}:model head leaf"),
                    )?;
                }
            } else if hull < 3
                && *headnode >= 0
                && (!map.clipnodes.is_empty() || !brush_list_present)
            {
                check_index(
                    *headnode as i64,
                    map.clipnodes.len(),
                    &format!("{source}:model clip headnode"),
                )?;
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
    require_acyclic(
        &drawing_roots,
        |node| {
            map.nodes
                .get(node)
                .map(|entry| {
                    entry
                        .children
                        .iter()
                        .filter_map(|child| match child {
                            crate::q1_bsp_records::BspChild::Node { index } => {
                                Some(*index as usize)
                            }
                            _ => None,
                        })
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default()
        },
        &format!("{source}:drawing nodes"),
    )?;
    require_acyclic(
        &clip_roots,
        |node| {
            map.clipnodes
                .get(node)
                .map(|entry| {
                    entry
                        .children
                        .iter()
                        .filter_map(|child| match child {
                            crate::q1_bsp_records::Q1ClipChild::ClipNode { index } => {
                                Some(*index as usize)
                            }
                            _ => None,
                        })
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default()
        },
        &format!("{source}:clipnodes"),
    )?;
    Ok(())
}

fn require_acyclic(
    roots: &[usize],
    successors: impl Fn(usize) -> Vec<usize>,
    source: &str,
) -> Result<(), String> {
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
    read_q1_bsp_with_sidecars(data, source, None, None)
}

/// `readQ1Bsp` with optional `.lit` colored-lightmap and `.ent` entity sidecars.
pub fn read_q1_bsp_with_sidecars(
    data: &[u8],
    source: &str,
    lit: Option<&[u8]>,
    ent_override: Option<&str>,
) -> Result<Q1Map, String> {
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
        let offset = directory.i32().map_err(|error| error.message.clone())?;
        let length = directory.i32().map_err(|error| error.message.clone())?;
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
    let is_quake64 = version == Q1_QUAKE64_VERSION;
    let texture_data = read_textures(
        &mut BinaryReader::with_source(lump("textures")?, source),
        is_quake64,
    )?;
    let mut faces = read_faces(&mut LumpReader::new(lump("faces")?), layout);
    if is_quake64 {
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
    let entities = match ent_override {
        Some(ent_str) if !ent_str.trim().is_empty() => {
            crate::entities::parse_q1_entities(ent_str)?;
            ent_str.as_bytes().to_vec()
        }
        _ => lump("entities")?.to_vec(),
    };
    let surface_edges: Vec<i32> = {
        let mut reader = LumpReader::new(lump("surfaceEdges")?);
        let mut out = Vec::new();
        while reader.remaining() >= 4 {
            out.push(reader.i32());
        }
        out
    };
    let leaf_faces: Vec<i32> = {
        // Marksurface indices are u16 in BSP29, i32 in BSP2/2PSB.
        let mut reader = LumpReader::new(lump("leafFaces")?);
        let mut out = Vec::new();
        if layout == Q1BspFormat::Bsp29 {
            while reader.remaining() >= 2 {
                out.push(reader.u16() as i32);
            }
        } else {
            while reader.remaining() >= 4 {
                out.push(reader.i32());
            }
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
    let monochrome_lighting = if is_quake64 {
        Vec::new()
    } else {
        stored_lighting.clone()
    };
    let packed_lighting = if is_quake64 {
        Some(stored_lighting.as_slice())
    } else {
        None
    };
    let lighting = select_lighting(
        &monochrome_lighting,
        bspx_metadata.rgb_lighting.as_deref(),
        lit,
        packed_lighting,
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

/// Adapt a decoded Q1 BSP to the contracts full geometry shape
/// (`DecodedWorld::Q1`), mirroring `adapt_q3_bsp_full`: every codec
/// field including textures, BSPX decoupled lightmaps/brush list, and
/// extension lumps. This is the production path the renderer's
/// `WorldScene::from_decoded_q1` and visibility consume.
pub fn adapt_q1_bsp_full(map: &Q1Map) -> quake_contracts::scene::Q1WorldGeometryFull {
    use quake_contracts::math::{Plane as CPlane, Vec2 as CVec2, Vec3 as CVec3, Vec4 as CVec4};
    use quake_contracts::scene as cs;
    fn v3(v: crate::q1_bsp_records::Vec3) -> CVec3 {
        CVec3 {
            x: v.x,
            y: v.y,
            z: v.z,
        }
    }
    fn bounds(b: crate::q1_bsp_records::Bounds) -> quake_contracts::math::Bounds {
        quake_contracts::math::Bounds {
            min: v3(b.min),
            max: v3(b.max),
        }
    }
    fn plane(p: crate::q1_bsp_records::Plane) -> CPlane {
        CPlane {
            normal: v3(p.normal),
            distance: p.distance,
        }
    }
    fn range(r: crate::q1_bsp_records::IndexRange) -> cs::IndexRange {
        cs::IndexRange {
            first: r.first,
            count: r.count,
        }
    }
    fn child(c: crate::q1_bsp_records::BspChild) -> cs::BspChild {
        match c {
            crate::q1_bsp_records::BspChild::Node { index } => cs::BspChild::Node { index },
            crate::q1_bsp_records::BspChild::Leaf { index } => cs::BspChild::Leaf { index },
        }
    }
    let decoupled_lightmaps =
        read_decoupled_lightmaps(bspx_data(&map.bspx, "DECOUPLED_LM"), map.faces.len())
            .ok()
            .flatten()
            .map(|list| {
                list.into_iter()
                    .map(|entry| cs::DecoupledLightmap {
                        width: entry.width as i32,
                        height: entry.height as i32,
                        lighting_offset: entry.lighting_offset.map(|v| v as i32),
                        axes: entry.axes,
                        offset: CVec2 {
                            x: entry.offset.0,
                            y: entry.offset.1,
                        },
                    })
                    .collect()
            });
    let brush_list = read_brush_list(bspx_data(&map.bspx, "BRUSHLIST"), map.models.len())
        .ok()
        .flatten()
        .map(|list| {
            list.into_iter()
                .map(|model| cs::Q1BrushListModel {
                    model: model.model as i32,
                    brushes: model
                        .brushes
                        .into_iter()
                        .map(|brush| cs::Q1Brush {
                            bounds: bounds(brush.bounds),
                            contents: brush.contents as i32,
                            planes: brush.planes.into_iter().map(plane).collect(),
                        })
                        .collect(),
                })
                .collect()
        });
    cs::Q1WorldGeometryFull {
        format: match map.format {
            Q1BspFormat::Bsp29 => cs::Q1WorldFormat::Bsp29,
            Q1BspFormat::Bsp2 => cs::Q1WorldFormat::Bsp2,
            Q1BspFormat::TwoPsb => cs::Q1WorldFormat::TwoPsc,
        },
        entities: String::from_utf8_lossy(&map.entities).into_owned(),
        planes: map
            .planes
            .iter()
            .map(|p| cs::BspPlane {
                plane: plane(p.plane),
                plane_type: p.plane_type,
                signbits: p.signbits,
            })
            .collect(),
        vertices: map
            .vertices
            .iter()
            .map(|v| CVec3 {
                x: v[0],
                y: v[1],
                z: v[2],
            })
            .collect(),
        edges: map
            .edges
            .iter()
            .map(|e| cs::BspEdge {
                vertices: [e.vertices[0] as i32, e.vertices[1] as i32],
            })
            .collect(),
        surface_edges: map.surface_edges.clone(),
        nodes: map
            .nodes
            .iter()
            .map(|n| cs::BspNodeFull {
                plane: n.plane,
                children: [child(n.children[0]), child(n.children[1])],
                bounds: bounds(n.bounds),
                faces: range(n.faces),
            })
            .collect(),
        leaves: map
            .leaves
            .iter()
            .map(|leaf| cs::Q1LeafFull {
                contents: leaf.contents,
                visibility_offset: leaf.visibility_offset,
                bounds: bounds(leaf.bounds),
                faces: range(leaf.faces),
                ambient_sound: [
                    leaf.ambient_sound[0] as i32,
                    leaf.ambient_sound[1] as i32,
                    leaf.ambient_sound[2] as i32,
                    leaf.ambient_sound[3] as i32,
                ],
            })
            .collect(),
        leaf_faces: map.leaf_faces.clone(),
        textures: map
            .textures
            .textures
            .iter()
            .map(|texture| {
                texture.as_ref().map(|texture| match texture {
                    crate::q1_textures::Q1MipTexture::External {
                        name,
                        width,
                        height,
                    } => cs::Q1MipTexture::External {
                        name: name.clone(),
                        width: *width as i32,
                        height: *height as i32,
                    },
                    crate::q1_textures::Q1MipTexture::Embedded {
                        name,
                        width,
                        height,
                        levels,
                        ..
                    } => cs::Q1MipTexture::Embedded {
                        name: name.clone(),
                        width: *width as i32,
                        height: *height as i32,
                        levels: levels.clone(),
                    },
                })
            })
            .collect(),
        texture_info: map
            .texture_info
            .iter()
            .map(|info| cs::Q1TextureInfoFull {
                projection: cs::TextureProjection {
                    s: CVec4 {
                        x: info.s.x,
                        y: info.s.y,
                        z: info.s.z,
                        w: info.s.w,
                    },
                    t: CVec4 {
                        x: info.t.x,
                        y: info.t.y,
                        z: info.t.z,
                        w: info.t.w,
                    },
                },
                texture: info.texture,
                flags: info.flags,
            })
            .collect(),
        faces: map
            .faces
            .iter()
            .map(|face| cs::BspFace {
                plane: face.plane as i32,
                back: face.back,
                edges: range(face.edges),
                texture_info: face.texture_info as i32,
                styles: face.styles.iter().map(|s| *s as i32).collect(),
                lighting_offset: face.lighting_offset,
            })
            .collect(),
        models: map
            .models
            .iter()
            .map(|model| cs::Q1WorldModelFull {
                bounds: bounds(model.bounds),
                origin: v3(model.origin),
                headnodes: model.headnodes.to_vec(),
                visible_leaves: model.visible_leaves,
                faces: range(model.faces),
            })
            .collect(),
        clipnodes: map
            .clipnodes
            .iter()
            .map(|node| cs::Q1ClipNode {
                plane: node.plane,
                children: [
                    match node.children[0] {
                        crate::q1_bsp_records::Q1ClipChild::ClipNode { index } => {
                            cs::Q1ClipChild::ClipNode { index }
                        }
                        crate::q1_bsp_records::Q1ClipChild::Contents { value } => {
                            cs::Q1ClipChild::Contents { value }
                        }
                    },
                    match node.children[1] {
                        crate::q1_bsp_records::Q1ClipChild::ClipNode { index } => {
                            cs::Q1ClipChild::ClipNode { index }
                        }
                        crate::q1_bsp_records::Q1ClipChild::Contents { value } => {
                            cs::Q1ClipChild::Contents { value }
                        }
                    },
                ],
            })
            .collect(),
        visibility: map.visibility.clone(),
        lighting: match &map.lighting {
            BspLighting::Rgb8 { source, samples } => cs::BspLighting::Rgb8 {
                samples: samples.clone(),
                source: source.clone(),
            },
            BspLighting::Luminance8 { samples } => cs::BspLighting::Luminance8 {
                samples: samples.clone(),
            },
        },
        decoupled_lightmaps,
        brush_list,
        extensions: map
            .bspx
            .iter()
            .map(|lump| cs::BspExtension {
                name: lump.name.clone(),
                bytes: lump.data.clone(),
            })
            .collect(),
    }
}

/// `decodeQ1World` full shape: parse then [`adapt_q1_bsp_full`].
pub fn decode_q1_world_full(
    data: &[u8],
    source: &str,
) -> Result<quake_contracts::scene::Q1WorldGeometryFull, String> {
    decode_q1_world_full_with_sidecars(data, source, None, None)
}

/// `decodeQ1World` full shape with optional `.lit` colored-lightmap and `.ent`
/// entity sidecars (used by Q1 Rerelease colored lightmaps and CTF `.ent` files).
pub fn decode_q1_world_full_with_sidecars(
    data: &[u8],
    source: &str,
    lit: Option<&[u8]>,
    ent_override: Option<&str>,
) -> Result<quake_contracts::scene::Q1WorldGeometryFull, String> {
    let map = read_q1_bsp_with_sidecars(data, source, lit, ent_override)?;
    let mut world = adapt_q1_bsp_full(&map);
    if let Some(ent_str) = ent_override {
        if !ent_str.trim().is_empty() {
            world.entities = ent_str.to_string();
        }
    }
    Ok(world)
}

#[cfg(test)]
mod sidecar_tests {
    use super::*;

    fn build_minimal_q1_bsp(entities: &[u8], lighting: &[u8]) -> Vec<u8> {
        let mut out = vec![0u8; 124];
        out[0..4].copy_from_slice(&Q1_BSP_VERSION.to_le_bytes());

        // Minimal valid leaf (28 bytes: contents=-1, vis=-1, mins[3], maxs[3], first_mark=0, num_mark=0, ambient[4])
        let mut leaves = vec![0u8; 28];
        leaves[0..4].copy_from_slice(&(-1i32).to_le_bytes());
        leaves[4..8].copy_from_slice(&(-1i32).to_le_bytes());

        // Minimal valid model (64 bytes: mins[3], maxs[3], origin[3], headnodes=[-1, -1, -1, -1], visleafs=0, firstface=0, numfaces=0)
        let mut models = vec![0u8; 64];
        for i in 0..4 {
            let start = 36 + i * 4;
            models[start..start + 4].copy_from_slice(&(-1i32).to_le_bytes());
        }

        let lumps: [&[u8]; 15] = [
            entities,
            &[],
            &[],
            &[],
            &[],
            &[],
            &[],
            &[],
            lighting,
            &[],
            &leaves,
            &[],
            &[],
            &[],
            &models,
        ];
        for (index, lump_bytes) in lumps.iter().enumerate() {
            let offset = out.len() as i32;
            let length = lump_bytes.len() as i32;
            let dir = 4 + index * 8;
            out[dir..dir + 4].copy_from_slice(&offset.to_le_bytes());
            out[dir + 4..dir + 8].copy_from_slice(&length.to_le_bytes());
            out.extend_from_slice(lump_bytes);
        }
        out
    }

    #[test]
    fn decode_q1_world_full_with_sidecars_applies_lit_and_ent_override() {
        let base_ent = b"{\n\"classname\" \"worldspawn\"\n\"message\" \"Old\"\n}\n\0";
        let mono = [128u8, 64u8];
        let bsp = build_minimal_q1_bsp(base_ent, &mono);

        let mut lit = Vec::from(&b"QLIT"[..]);
        lit.extend_from_slice(&1i32.to_le_bytes());
        lit.extend_from_slice(&[255, 10, 20, 30, 40, 50]);

        let override_ent = "{\n\"classname\" \"worldspawn\"\n\"message\" \"CTF Sidecar\"\n}\n";
        let decoded = decode_q1_world_full_with_sidecars(
            &bsp,
            "maps/e1m1.bsp",
            Some(&lit),
            Some(override_ent),
        )
        .expect("sidecar decode");

        assert_eq!(decoded.entities, override_ent);
        assert_eq!(
            decoded.lighting,
            quake_contracts::scene::BspLighting::Rgb8 {
                source: "lit".to_string(),
                samples: vec![255, 10, 20, 30, 40, 50],
            }
        );
    }
}
