// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 BSP lump decoding.
//! Port of `src/formats/q2-map/reader.ts` (`readQ2Bsp`): 19-lump split,
//! record readers for planes/vertices/nodes/faces/brushes/models, leaf
//! cluster nullable indices, and the visibility header.

use std::ops::Range;

/// Lump offset/length.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Q2Lump {
    pub offset: usize,
    pub length: usize,
}

/// Source plane.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BspPlane {
    pub normal: [f32; 3],
    pub distance: f32,
    pub plane_type: i32,
    pub signbits: u8,
}

/// Node child.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BspChild {
    Leaf { index: u32 },
    Node { index: u32 },
}

fn child(value: i32) -> BspChild {
    if value < 0 {
        BspChild::Leaf {
            index: (-1 - value) as u32,
        }
    } else {
        BspChild::Node {
            index: value as u32,
        }
    }
}

/// Index range (first, count).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IndexRange {
    pub first: i32,
    pub count: i32,
}

/// Node record.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BspNode {
    pub plane: i32,
    pub children: [BspChild; 2],
    pub bounds: [[f32; 3]; 2],
    pub faces: IndexRange,
}

/// Texture record (raw plus resolved material).
#[derive(Clone, Debug, PartialEq)]
pub struct Q2TextureInfo {
    pub s: [f32; 4],
    pub t: [f32; 4],
    pub flags: i32,
    pub value: i32,
    pub name: String,
    pub next: i32,
    pub material: String,
}

/// Face record (raw, with draw flags and lighting offset).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Q2Face {
    pub plane: i32,
    pub draw_flags: i32,
    pub edges: IndexRange,
    pub texture_info: i32,
    pub styles: [u8; 4],
    pub lighting_offset: i32,
}

/// Leaf record.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Q2Leaf {
    pub contents: i32,
    pub cluster: i32,
    pub area: i32,
    pub bounds: [[f32; 3]; 2],
    pub faces: IndexRange,
    pub brushes: IndexRange,
}

/// Brush record.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Q2Brush {
    pub sides: IndexRange,
    pub contents: i32,
}

/// Brush side record.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Q2BrushSide {
    pub plane: i32,
    pub texture_info: i32,
}

/// World model record.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Q2WorldModel {
    pub bounds: [[f32; 3]; 2],
    pub origin: [f32; 3],
    pub headnode: i32,
    pub faces: IndexRange,
}

/// Area record.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Q2Area {
    pub portals: IndexRange,
}

/// Area portal record.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Q2AreaPortal {
    pub portal: i32,
    pub other_area: i32,
}

/// Visibility: per-cluster PVS/PHS offsets plus compressed data.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2Visibility {
    pub clusters: Vec<(i32, i32)>,
    pub compressed: Vec<u8>,
}

/// Decoded Q2 BSP (raw lump records, before geometry synthesis).
#[derive(Clone, Debug, PartialEq)]
pub struct Q2Bsp {
    pub format: String,
    pub lumps: Vec<Q2Lump>,
    pub entities: String,
    pub entity_bytes: Vec<u8>,
    pub planes: Vec<BspPlane>,
    pub vertices: Vec<[f32; 3]>,
    pub edges: Vec<[i32; 2]>,
    pub surface_edges: Vec<i32>,
    pub nodes: Vec<BspNode>,
    pub leaves: Vec<Q2Leaf>,
    pub leaf_faces: Vec<i32>,
    pub leaf_brushes: Vec<i32>,
    pub texture_info: Vec<Q2TextureInfo>,
    pub faces: Vec<Q2Face>,
    pub brushes: Vec<Q2Brush>,
    pub brush_sides: Vec<Q2BrushSide>,
    pub models: Vec<Q2WorldModel>,
    pub areas: Vec<Q2Area>,
    pub area_portals: Vec<Q2AreaPortal>,
    pub visibility: Option<Q2Visibility>,
    pub lighting: Vec<u8>,
    pub pop: Vec<u8>,
    pub bspx: Option<crate::q2_bspx::Q2BspxDirectory>,
    pub diagnostics: Vec<String>,
}

struct Row<'a> {
    bytes: &'a [u8],
    offset: usize,
    end: usize,
    source: &'a str,
}

impl<'a> Row<'a> {
    fn new(bytes: &'a [u8], range: Range<usize>, source: &'a str) -> Self {
        Self {
            bytes,
            offset: range.start,
            end: range.end,
            source,
        }
    }

    fn error(&self, message: &str) -> String {
        format!("{}: {}", self.source, message)
    }

    fn take(&mut self, count: usize) -> Result<&'a [u8], String> {
        if self.offset + count > self.end {
            return Err(self.error("record exceeds lump"));
        }
        let start = self.offset;
        self.offset += count;
        Ok(&self.bytes[start..start + count])
    }

    fn i32(&mut self) -> Result<i32, String> {
        Ok(i32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }

    fn u32(&mut self) -> Result<u32, String> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }

    fn i16(&mut self) -> Result<i16, String> {
        Ok(i16::from_le_bytes(self.take(2)?.try_into().unwrap()))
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

    fn short_vec3(&mut self) -> Result<[f32; 3], String> {
        Ok([self.i16()? as f32, self.i16()? as f32, self.i16()? as f32])
    }

    fn vec4(&mut self) -> Result<[f32; 4], String> {
        Ok([self.f32()?, self.f32()?, self.f32()?, self.f32()?])
    }

    fn bounds(&mut self, extended: bool) -> Result<[[f32; 3]; 2], String> {
        if extended {
            Ok([self.vec3()?, self.vec3()?])
        } else {
            Ok([self.short_vec3()?, self.short_vec3()?])
        }
    }

    fn index(&mut self, extended: bool) -> Result<i32, String> {
        if extended {
            self.u32().map(|value| value as i32)
        } else {
            self.u16().map(|value| value as i32)
        }
    }

    fn nullable_index(&mut self, extended: bool) -> Result<i32, String> {
        let value = self.index(extended)?;
        if value == if extended { -1 } else { 0xffff } {
            Ok(-1)
        } else {
            Ok(value)
        }
    }

    fn range(&mut self, extended: bool) -> Result<IndexRange, String> {
        Ok(IndexRange {
            first: self.index(extended)?,
            count: self.index(extended)?,
        })
    }

    fn fixed_string(&mut self, length: usize) -> Result<String, String> {
        let bytes = self.take(length)?;
        let end = bytes
            .iter()
            .position(|&byte| byte == 0)
            .unwrap_or(bytes.len());
        String::from_utf8(bytes[..end].to_vec()).map_err(|_| self.error("invalid fixed string"))
    }
}

fn records<T>(
    bytes: &[u8],
    lump: Q2Lump,
    stride: usize,
    source: &str,
    mut read: impl FnMut(&mut Row<'_>) -> Result<T, String>,
) -> Result<Vec<T>, String> {
    if !lump.length.is_multiple_of(stride) {
        return Err(format!("{source}: lump length is not a record multiple"));
    }
    let mut row = Row::new(bytes, lump.offset..lump.offset + lump.length, source);
    let mut result = Vec::with_capacity(lump.length / stride);
    while row.offset < row.end {
        result.push(read(&mut row)?);
    }
    Ok(result)
}

fn read_visibility(
    bytes: &[u8],
    lump: Q2Lump,
    source: &str,
) -> Result<Option<Q2Visibility>, String> {
    if lump.length == 0 {
        return Ok(None);
    }
    let mut row = Row::new(bytes, lump.offset..lump.offset + lump.length, source);
    let count = row.u32()? as usize;
    if 4 + count * 8 > lump.length {
        return Err(row.error("visibility header exceeds lump"));
    }
    let mut clusters = Vec::with_capacity(count);
    for _ in 0..count {
        let pvs = row.i32()?;
        let phs = row.i32()?;
        for offset in [pvs, phs] {
            if offset != -1
                && ((offset as usize) < 4 + count * 8 || (offset as usize) >= lump.length)
            {
                return Err(row.error("visibility offset is outside compressed data"));
            }
        }
        clusters.push((pvs, phs));
    }
    Ok(Some(Q2Visibility {
        clusters,
        compressed: bytes[lump.offset..lump.offset + lump.length].to_vec(),
    }))
}

/// `readQ2Bsp`: decode the raw lump records of an IBSP/QBSP v38 map.
pub fn read_q2_bsp(bytes: &[u8], source: &str) -> Result<Q2Bsp, String> {
    if bytes.len() < 8 {
        return Err(format!("{source}: truncated Q2 map header"));
    }
    let magic = std::str::from_utf8(&bytes[0..4]).unwrap_or("");
    if magic != "IBSP" && magic != "QBSP" {
        return Err(format!("{source}: unsupported Q2 map identifier {magic}"));
    }
    let version = u32::from_le_bytes(bytes[4..8].try_into().unwrap());
    if version != 38 {
        return Err(format!("{source}: unsupported Q2 BSP version {version}"));
    }
    let extended = magic == "QBSP";
    let mut lumps = Vec::with_capacity(19);
    let mut diagnostics = Vec::new();
    let mut cursor = 8usize;
    for number in 0..19 {
        if cursor + 8 > bytes.len() {
            return Err(format!("{source}: truncated lump table"));
        }
        let offset = u32::from_le_bytes(bytes[cursor..cursor + 4].try_into().unwrap()) as usize;
        let mut length =
            u32::from_le_bytes(bytes[cursor + 4..cursor + 8].try_into().unwrap()) as usize;
        cursor += 8;
        if number == 0 && offset < bytes.len() && length > bytes.len() - offset {
            length = bytes.len() - offset;
            diagnostics.push("Clamped entity lump to the end of the file".to_string());
        }
        if offset > bytes.len() || offset + length > bytes.len() {
            return Err(format!("{source}: lump {number} is out of range"));
        }
        lumps.push(Q2Lump { offset, length });
    }
    let lump = |number: usize| lumps[number];
    let entity_bytes = bytes[lump(0).offset..lump(0).offset + lump(0).length].to_vec();
    let entities = std::str::from_utf8(&entity_bytes)
        .map(str::to_string)
        .unwrap_or_else(|_| "invalid entity lump".to_string());
    if entities.contains('\0') && std::str::from_utf8(&entity_bytes).is_err() {
        return Err(format!("{source}: invalid entity lump"));
    }
    let planes = records(bytes, lump(1), 20, source, |row| {
        let normal = row.vec3()?;
        let distance = row.f32()?;
        let plane_type = row.i32()?;
        let signbits = ((normal[0] < 0.0) as u8)
            | (((normal[1] < 0.0) as u8) << 1)
            | (((normal[2] < 0.0) as u8) << 2);
        Ok(BspPlane {
            normal,
            distance,
            plane_type,
            signbits,
        })
    })?;
    let vertices = records(bytes, lump(2), 12, source, |row: &mut Row<'_>| row.vec3())?;
    let visibility = read_visibility(bytes, lump(3), source)?;
    let nodes = records(
        bytes,
        lump(4),
        if extended { 44 } else { 28 },
        source,
        |row| {
            Ok(BspNode {
                plane: row.i32()?,
                children: [child(row.i32()?), child(row.i32()?)],
                bounds: row.bounds(extended)?,
                faces: row.range(extended)?,
            })
        },
    )?;
    let texture_info = records(bytes, lump(5), 76, source, |row| {
        let s = row.vec4()?;
        let t = row.vec4()?;
        let flags = row.i32()?;
        let value = row.i32()?;
        let name = row.fixed_string(32)?;
        let next = row.i32()?;
        Ok(Q2TextureInfo {
            s,
            t,
            flags,
            value,
            name,
            next,
            material: String::new(),
        })
    })?;
    let faces = records(
        bytes,
        lump(6),
        if extended { 28 } else { 20 },
        source,
        |row| {
            let plane = row.index(extended)?;
            let draw_flags = row.index(extended)?;
            let first = row.u32()? as i32;
            let count = row.index(extended)?;
            let texture_info = row.index(extended)?;
            let styles = [row.u8()?, row.u8()?, row.u8()?, row.u8()?];
            let lighting_offset = row.i32()?;
            Ok(Q2Face {
                plane,
                draw_flags,
                edges: IndexRange { first, count },
                texture_info,
                styles,
                lighting_offset,
            })
        },
    )?;
    let lighting = bytes[lump(7).offset..lump(7).offset + lump(7).length].to_vec();
    let leaves = records(
        bytes,
        lump(8),
        if extended { 52 } else { 28 },
        source,
        |row| {
            Ok(Q2Leaf {
                contents: row.i32()?,
                cluster: row.nullable_index(extended)?,
                area: row.index(extended)?,
                bounds: row.bounds(extended)?,
                faces: row.range(extended)?,
                brushes: row.range(extended)?,
            })
        },
    )?;
    let leaf_faces = records(
        bytes,
        lump(9),
        if extended { 4 } else { 2 },
        source,
        |row| row.index(extended),
    )?;
    let leaf_brushes = records(
        bytes,
        lump(10),
        if extended { 4 } else { 2 },
        source,
        |row| row.index(extended),
    )?;
    let edges = records(
        bytes,
        lump(11),
        if extended { 8 } else { 4 },
        source,
        |row| Ok([row.index(extended)?, row.index(extended)?]),
    )?;
    let surface_edges = records(bytes, lump(12), 4, source, |row| row.i32())?;
    let models = records(bytes, lump(13), 48, source, |row| {
        Ok(Q2WorldModel {
            bounds: row.bounds(true)?,
            origin: row.vec3()?,
            headnode: row.i32()?,
            faces: row.range(true)?,
        })
    })?;
    let brushes = records(bytes, lump(14), 12, source, |row| {
        Ok(Q2Brush {
            sides: row.range(true)?,
            contents: row.i32()?,
        })
    })?;
    let brush_sides = records(
        bytes,
        lump(15),
        if extended { 8 } else { 4 },
        source,
        |row| {
            Ok(Q2BrushSide {
                plane: row.index(extended)?,
                texture_info: row.nullable_index(extended)?,
            })
        },
    )?;
    let pop = bytes[lump(16).offset..lump(16).offset + lump(16).length].to_vec();
    let areas = records(bytes, lump(17), 8, source, |row| {
        let first = row.u32()? as i32;
        let count = row.u32()? as i32;
        Ok(Q2Area {
            portals: IndexRange { first, count },
        })
    })?;
    let area_portals = records(bytes, lump(18), 8, source, |row| {
        Ok(Q2AreaPortal {
            portal: row.u32()? as i32,
            other_area: row.u32()? as i32,
        })
    })?;
    let end_of_lumps = lumps
        .iter()
        .map(|lump| lump.offset + lump.length)
        .max()
        .unwrap_or(160);
    let bspx = crate::q2_bspx::read_q2_bspx(bytes, end_of_lumps);
    let map = Q2Bsp {
        format: if extended {
            "qbsp".to_string()
        } else {
            "ibsp38".to_string()
        },
        lumps,
        entities,
        entity_bytes,
        planes,
        vertices,
        edges,
        surface_edges,
        nodes,
        leaves,
        leaf_faces,
        leaf_brushes,
        texture_info,
        faces,
        brushes,
        brush_sides,
        models,
        areas,
        area_portals,
        visibility,
        lighting,
        pop,
        bspx,
        diagnostics,
    };
    validate_q2_bsp(&map)?;
    Ok(map)
}

/// Assembled face (BspFace with merged lighting/material).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Q2WorldFace {
    pub plane: i32,
    pub back: bool,
    pub edges: IndexRange,
    pub texture_info: i32,
    pub styles: [u8; 4],
    pub lighting_offset: Option<i64>,
}

/// Assembled leaf (contents merged across brushes).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Q2WorldLeaf {
    pub contents: i32,
    pub merged_contents: i32,
    pub cluster: i32,
    pub area: i32,
    pub bounds: [[f32; 3]; 2],
    pub faces: IndexRange,
    pub brushes: IndexRange,
}

/// Assembled world geometry (`toQ2WorldGeometry`/`decodeQ2Map`).
#[derive(Clone, Debug, PartialEq)]
pub struct Q2WorldGeometry {
    pub format: String,
    pub entities: String,
    pub planes: Vec<BspPlane>,
    pub vertices: Vec<[f32; 3]>,
    pub edges: Vec<[i32; 2]>,
    pub surface_edges: Vec<i32>,
    pub nodes: Vec<BspNode>,
    pub leaves: Vec<Q2WorldLeaf>,
    pub leaf_faces: Vec<i32>,
    pub leaf_brushes: Vec<i32>,
    pub texture_info: Vec<Q2TextureInfo>,
    pub faces: Vec<Q2WorldFace>,
    pub brushes: Vec<Q2Brush>,
    pub brush_sides: Vec<Q2BrushSide>,
    pub models: Vec<Q2WorldModel>,
    pub areas: Vec<Q2Area>,
    pub area_portals: Vec<Q2AreaPortal>,
    pub visibility: Option<Q2Visibility>,
    pub lighting: Vec<u8>,
    pub decoupled_lightmaps: Option<Vec<crate::q2_bspx::DecoupledLightmap>>,
    pub lightgrid: Option<crate::q2_bspx::Q2Lightgrid>,
    pub face_normals: Option<crate::q2_bspx::Q2FaceNormals>,
    pub diagnostics: Vec<String>,
}

fn valid_material(material: &str) -> bool {
    !material.is_empty()
        && material
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

/// `toQ2WorldGeometry`.
pub fn to_q2_world_geometry(
    map: &Q2Bsp,
    read_material: Option<&dyn Fn(&str) -> Option<Vec<u8>>>,
) -> Result<Q2WorldGeometry, String> {
    let mut diagnostics = map.diagnostics.clone();
    let mut decoupled_lightmaps = None;
    let mut lightgrid = None;
    let mut face_normals = None;
    if let Some(decoupled) = map
        .bspx
        .as_ref()
        .and_then(|bspx| bspx.lumps.get("DECOUPLED_LM"))
    {
        match crate::q2_bspx::read_q2_decoupled_lightmaps(
            decoupled,
            map.faces.len(),
            map.lighting.len(),
        ) {
            Ok((faces, notes)) => {
                decoupled_lightmaps = Some(faces);
                diagnostics.extend(notes);
            }
            Err(message) => diagnostics.push(message),
        }
    }
    if let Some(octree) = map
        .bspx
        .as_ref()
        .and_then(|bspx| bspx.lumps.get("LIGHTGRID_OCTREE"))
    {
        match crate::q2_bspx::read_q2_lightgrid(octree) {
            Ok(grid) => lightgrid = Some(grid),
            Err(message) => diagnostics.push(message),
        }
    }
    if let Some(normals) = map
        .bspx
        .as_ref()
        .and_then(|bspx| bspx.lumps.get("FACENORMALS"))
    {
        let corners: usize = map.faces.iter().map(|face| face.edges.count as usize).sum();
        match crate::q2_bspx::read_q2_face_normals(normals, corners) {
            Ok(parsed) => face_normals = Some(parsed),
            Err(message) => diagnostics.push(message),
        }
    }
    let mut leaves = Vec::with_capacity(map.leaves.len());
    for (index, leaf) in map.leaves.iter().enumerate() {
        let mut merged_contents = leaf.contents;
        if index != 0 {
            for offset in leaf.brushes.first..leaf.brushes.first + leaf.brushes.count {
                let brush_index = map.leaf_brushes.get(offset as usize).copied();
                let Some(brush_index) = brush_index else {
                    return Err("invalid leaf brush reference".to_string());
                };
                let Some(brush) = map.brushes.get(brush_index as usize) else {
                    return Err("invalid leaf brush reference".to_string());
                };
                merged_contents |= brush.contents;
            }
        }
        leaves.push(Q2WorldLeaf {
            contents: leaf.contents,
            merged_contents,
            cluster: if leaf.cluster != -1 && map.visibility.is_none() {
                0
            } else {
                leaf.cluster
            },
            area: leaf.area,
            bounds: leaf.bounds,
            faces: leaf.faces,
            brushes: leaf.brushes,
        });
    }
    let faces = map
        .faces
        .iter()
        .enumerate()
        .map(|(index, face)| {
            let lightmap = decoupled_lightmaps
                .as_ref()
                .and_then(|lightmaps| lightmaps.get(index));
            let lighting_offset = match lightmap {
                Some(lightmap) => lightmap.lighting_offset,
                None => {
                    if face.lighting_offset == -1 || map.lighting.is_empty() {
                        None
                    } else {
                        Some(face.lighting_offset as i64)
                    }
                }
            };
            Q2WorldFace {
                plane: face.plane,
                back: face.draw_flags & 1 != 0,
                edges: face.edges,
                texture_info: face.texture_info,
                styles: face.styles,
                lighting_offset,
            }
        })
        .collect();
    // Texture materials through the caller's content mount.
    let mut materials: std::collections::HashMap<String, String> = std::collections::HashMap::new();
    let mut texture_info = Vec::with_capacity(map.texture_info.len());
    for texture in &map.texture_info {
        let name = texture.name.chars().take(31).collect::<String>();
        let key = name.to_lowercase();
        let material = if let Some(cached) = materials.get(&key) {
            cached.clone()
        } else {
            let path = format!("textures/{name}.mat");
            let bytes = read_material.and_then(|read| read(&path));
            let mut material = match bytes {
                Some(bytes) => String::from_utf8_lossy(&bytes[..bytes.len().min(15)]).into_owned(),
                None => String::new(),
            };
            if !material.is_empty() && !valid_material(&material) {
                diagnostics.push(format!("Invalid material in {path}"));
                material = String::new();
            }
            materials.insert(key, material.clone());
            material
        };
        let mut texture = texture.clone();
        texture.material = material;
        texture_info.push(texture);
    }
    let models = map
        .models
        .iter()
        .map(|model| Q2WorldModel {
            bounds: [
                [
                    model.bounds[0][0] - 1.0,
                    model.bounds[0][1] - 1.0,
                    model.bounds[0][2] - 1.0,
                ],
                [
                    model.bounds[1][0] + 1.0,
                    model.bounds[1][1] + 1.0,
                    model.bounds[1][2] + 1.0,
                ],
            ],
            origin: model.origin,
            headnode: model.headnode,
            faces: model.faces,
        })
        .collect();
    Ok(Q2WorldGeometry {
        format: map.format.clone(),
        entities: map.entities.clone(),
        planes: map.planes.clone(),
        vertices: map.vertices.clone(),
        edges: map.edges.clone(),
        surface_edges: map.surface_edges.clone(),
        nodes: map.nodes.clone(),
        leaves,
        leaf_faces: map.leaf_faces.clone(),
        leaf_brushes: map.leaf_brushes.clone(),
        texture_info,
        faces,
        brushes: map.brushes.clone(),
        brush_sides: map.brush_sides.clone(),
        models,
        areas: map.areas.clone(),
        area_portals: map.area_portals.clone(),
        visibility: map.visibility.clone(),
        lighting: map.lighting.clone(),
        decoupled_lightmaps,
        lightgrid,
        face_normals,
        diagnostics,
    })
}

/// `decodeQ2Map`.
pub fn decode_q2_map(
    bytes: &[u8],
    source: &str,
    read_material: Option<&dyn Fn(&str) -> Option<Vec<u8>>>,
) -> Result<Q2WorldGeometry, String> {
    let map = read_q2_bsp(bytes, source)?;
    to_q2_world_geometry(&map, read_material)
}

/// `decompressQ2Visibility`: one row of the PVS/PHS bitfield.
/// Zero runs expand to zero bytes; -1 clusters and missing data read all-ones.
pub fn decompress_q2_visibility(
    visibility: Option<&Q2Visibility>,
    cluster: i32,
    phs: bool,
    cluster_count: usize,
) -> Result<Vec<u8>, String> {
    let count = visibility
        .map(|v| v.clusters.len())
        .unwrap_or(cluster_count);
    let mut row = vec![0u8; count.div_ceil(8)];
    if cluster == -1 {
        return Ok(row);
    }
    let Some(visibility) = visibility else {
        row.fill(0xff);
        return Ok(row);
    };
    let Some(entry) = visibility.clusters.get(cluster as usize) else {
        return Err(format!("Invalid Q2 visibility cluster {cluster}"));
    };
    let offset = if phs { entry.1 } else { entry.0 };
    if offset == -1 {
        row.fill(0xff);
        return Ok(row);
    }
    if (offset as usize) > visibility.compressed.len() {
        return Err("visibility offset is out of range".to_string());
    }
    let mut reader = offset as usize;
    let mut output = 0usize;
    while output < row.len() {
        let value = *visibility
            .compressed
            .get(reader)
            .ok_or_else(|| "truncated visibility data".to_string())?;
        reader += 1;
        if value != 0 {
            row[output] = value;
            output += 1;
            continue;
        }
        let run = *visibility
            .compressed
            .get(reader)
            .ok_or_else(|| "truncated visibility run".to_string())? as usize;
        reader += 1;
        if run == 0 || run > row.len() - output {
            return Err("invalid visibility zero run".to_string());
        }
        output += run;
    }
    Ok(row)
}

fn reference(value: i32, count: usize, label: &str) -> Result<(), String> {
    if value < 0 || (value as usize) >= count {
        return Err(format!("Invalid {label} index {value} for {count} records"));
    }
    Ok(())
}

fn span(value: IndexRange, count: usize, label: &str) -> Result<(), String> {
    let out_of_range = value.first < 0
        || value.count < 0
        || (value.first as usize)
            .checked_add(value.count as usize)
            .is_none_or(|end| end > count);
    if out_of_range {
        return Err(format!("Invalid {label} range"));
    }
    Ok(())
}

/// `validateQ2Bsp`.
pub fn validate_q2_bsp(map: &Q2Bsp) -> Result<(), String> {
    if map.models.is_empty() || map.nodes.is_empty() || map.leaves.is_empty() {
        return Err("Map must contain models, nodes and leaves".to_string());
    }
    if map.leaves[0].contents != 1 {
        return Err("Map leaf 0 is not CONTENTS_SOLID".to_string());
    }
    for edge in &map.edges {
        for vertex in edge {
            reference(*vertex, map.vertices.len(), "vertex")?;
        }
    }
    for edge in &map.surface_edges {
        let magnitude = edge.unsigned_abs();
        if (magnitude as usize) >= map.edges.len() {
            return Err(format!(
                "Invalid surface edge index {magnitude} for {} records",
                map.edges.len()
            ));
        }
    }
    for face in &map.faces {
        reference(face.plane, map.planes.len(), "face plane")?;
        reference(face.texture_info, map.texture_info.len(), "face texture")?;
        span(face.edges, map.surface_edges.len(), "face edges")?;
        if face.edges.count < 3 {
            return Err("Face has fewer than three edges".to_string());
        }
        if face.lighting_offset < -1
            || (!map.lighting.is_empty()
                && face.lighting_offset as i64 >= map.lighting.len() as i64)
        {
            return Err("Invalid face lighting offset".to_string());
        }
    }
    for texture in &map.texture_info {
        if texture.next > 0 {
            reference(texture.next, map.texture_info.len(), "animated texture")?;
        }
    }
    for brush in &map.brushes {
        span(brush.sides, map.brush_sides.len(), "brush sides")?;
    }
    for side in &map.brush_sides {
        reference(side.plane, map.planes.len(), "brush plane")?;
        if side.texture_info != -1 {
            reference(side.texture_info, map.texture_info.len(), "brush texture")?;
        }
    }
    for brush in &map.leaf_brushes {
        reference(*brush, map.brushes.len(), "leaf brush")?;
    }
    for face in &map.leaf_faces {
        reference(*face, map.faces.len(), "leaf face")?;
    }
    for leaf in &map.leaves {
        span(leaf.faces, map.leaf_faces.len(), "leaf faces")?;
        span(leaf.brushes, map.leaf_brushes.len(), "leaf brushes")?;
        reference(leaf.area, map.areas.len(), "leaf area")?;
        if let Some(visibility) = map.visibility.as_ref().filter(|_| leaf.cluster != -1) {
            reference(leaf.cluster, visibility.clusters.len(), "leaf cluster")?;
        }
    }
    fn node_reference(map: &Q2Bsp, child: BspChild) -> Result<(), String> {
        match child {
            BspChild::Node { index } => reference(index as i32, map.nodes.len(), "node"),
            BspChild::Leaf { index } => reference(index as i32, map.leaves.len(), "leaf"),
        }
    }
    for node in &map.nodes {
        reference(node.plane, map.planes.len(), "node plane")?;
        span(node.faces, map.faces.len(), "node faces")?;
        for child in node.children {
            node_reference(map, child)?;
        }
    }
    for model in &map.models {
        node_reference(map, child(model.headnode))?;
        span(model.faces, map.faces.len(), "model faces")?;
    }
    for area in &map.areas {
        span(area.portals, map.area_portals.len(), "area portals")?;
    }
    for portal in &map.area_portals {
        reference(portal.other_area, map.areas.len(), "portal area")?;
        reference(portal.portal, map.area_portals.len(), "portal")?;
    }
    // Iterative traversal also accepts the deep trees in Call of the Machine.
    let mut complete = vec![false; map.nodes.len()];
    let mut active = vec![false; map.nodes.len()];
    for model in &map.models {
        let mut pending: Vec<(BspChild, bool)> = vec![(child(model.headnode), false)];
        while let Some((current, leaving)) = pending.pop() {
            let BspChild::Node { index } = current else {
                continue;
            };
            let number = index as usize;
            if number >= map.nodes.len() {
                return Err("Invalid BSP node".to_string());
            }
            if leaving {
                active[number] = false;
                complete[number] = true;
                continue;
            }
            if active[number] {
                return Err("Cycle in BSP nodes".to_string());
            }
            if complete[number] {
                continue;
            }
            active[number] = true;
            pending.push((current, true));
            let node = &map.nodes[number];
            pending.push((node.children[1], false));
            pending.push((node.children[0], false));
        }
    }
    Ok(())
}

/// Adapt a decoded Q2 BSP to the contracts full geometry shape
/// (`DecodedWorld::Q2`), mirroring `adapt_q3_bsp_full`: assembly goes
/// through [`to_q2_world_geometry`] (merged leaf contents, decoupled
/// lightmap offsets, material resolution), then records convert to
/// the contracts shapes. This is the production path the renderer's
/// `WorldScene::from_decoded_q2` and visibility consume.
pub fn adapt_q2_bsp_full(
    map: &Q2Bsp,
    read_material: Option<&dyn Fn(&str) -> Option<Vec<u8>>>,
) -> Result<quake_contracts::scene::Q2WorldGeometryFull, String> {
    use quake_contracts::math::{Plane as CPlane, Vec3 as CVec3, Vec4 as CVec4};
    use quake_contracts::scene as cs;
    fn v3(v: [f32; 3]) -> CVec3 {
        CVec3 {
            x: v[0],
            y: v[1],
            z: v[2],
        }
    }
    fn bounds(b: [[f32; 3]; 2]) -> quake_contracts::math::Bounds {
        quake_contracts::math::Bounds {
            min: v3(b[0]),
            max: v3(b[1]),
        }
    }
    fn range(r: IndexRange) -> cs::IndexRange {
        cs::IndexRange {
            first: r.first,
            count: r.count,
        }
    }
    fn child(c: BspChild) -> cs::BspChild {
        match c {
            BspChild::Node { index } => cs::BspChild::Node { index },
            BspChild::Leaf { index } => cs::BspChild::Leaf { index },
        }
    }
    let geometry = to_q2_world_geometry(map, read_material)?;
    Ok(cs::Q2WorldGeometryFull {
        format: if geometry.format.eq_ignore_ascii_case("qbsp") {
            cs::Q2WorldFormat::Qbsp
        } else {
            cs::Q2WorldFormat::Ibsp38
        },
        entities: geometry.entities,
        planes: geometry
            .planes
            .iter()
            .map(|p| cs::BspPlane {
                plane: CPlane {
                    normal: v3(p.normal),
                    distance: p.distance,
                },
                plane_type: p.plane_type,
                signbits: p.signbits as i32,
            })
            .collect(),
        vertices: geometry.vertices.iter().map(|v| v3(*v)).collect(),
        edges: geometry
            .edges
            .iter()
            .map(|e| cs::BspEdge { vertices: *e })
            .collect(),
        surface_edges: geometry.surface_edges,
        nodes: geometry
            .nodes
            .iter()
            .map(|n| cs::BspNodeFull {
                plane: n.plane,
                children: [child(n.children[0]), child(n.children[1])],
                bounds: bounds(n.bounds),
                faces: range(n.faces),
            })
            .collect(),
        leaves: geometry
            .leaves
            .iter()
            .map(|leaf| cs::Q2LeafFull {
                contents: leaf.contents,
                merged_contents: leaf.merged_contents,
                cluster: leaf.cluster,
                area: leaf.area,
                bounds: bounds(leaf.bounds),
                faces: range(leaf.faces),
                brushes: range(leaf.brushes),
            })
            .collect(),
        leaf_faces: geometry.leaf_faces,
        leaf_brushes: geometry.leaf_brushes,
        texture_info: geometry
            .texture_info
            .iter()
            .map(|info| cs::Q2TextureInfoFull {
                name: info.name.clone(),
                flags: info.flags,
                value: info.value,
                material: info.material.clone(),
                projection: cs::TextureProjection {
                    s: CVec4 {
                        x: info.s[0],
                        y: info.s[1],
                        z: info.s[2],
                        w: info.s[3],
                    },
                    t: CVec4 {
                        x: info.t[0],
                        y: info.t[1],
                        z: info.t[2],
                        w: info.t[3],
                    },
                },
                next: if info.next < 0 { None } else { Some(info.next) },
            })
            .collect(),
        faces: geometry
            .faces
            .iter()
            .map(|face| cs::BspFace {
                plane: face.plane,
                back: face.back,
                edges: range(face.edges),
                texture_info: face.texture_info,
                styles: face.styles.iter().map(|s| *s as i32).collect(),
                lighting_offset: face.lighting_offset.map(|offset| offset as i32),
            })
            .collect(),
        brushes: geometry
            .brushes
            .iter()
            .map(|brush| cs::Q2BrushFull {
                sides: range(brush.sides),
                contents: brush.contents,
            })
            .collect(),
        brush_sides: geometry
            .brush_sides
            .iter()
            .map(|side| cs::Q2BrushSide {
                plane: side.plane,
                texture_info: side.texture_info,
            })
            .collect(),
        models: geometry
            .models
            .iter()
            .map(|model| cs::Q2WorldModelFull {
                bounds: bounds(model.bounds),
                origin: v3(model.origin),
                headnode: model.headnode,
                faces: range(model.faces),
            })
            .collect(),
        areas: geometry
            .areas
            .iter()
            .map(|area| cs::Q2AreaFull {
                portals: range(area.portals),
            })
            .collect(),
        area_portals: geometry
            .area_portals
            .iter()
            .map(|portal| cs::Q2AreaPortal {
                portal: portal.portal,
                other_area: portal.other_area,
            })
            .collect(),
        visibility: geometry.visibility.map(|vis| cs::Q2Visibility {
            clusters: vis.clusters,
            compressed: vis.compressed,
        }),
        lighting: cs::BspLighting::Rgb8 {
            samples: geometry.lighting,
            source: "bsp".to_string(),
        },
        lightgrid: geometry.lightgrid.map(|grid| {
            fn grid_child(c: crate::q2_bspx::LightgridChild) -> cs::Q2LightgridChild {
                match c {
                    crate::q2_bspx::LightgridChild::Occluded => cs::Q2LightgridChild::Occluded,
                    crate::q2_bspx::LightgridChild::Leaf { index } => cs::Q2LightgridChild::Leaf {
                        index: index as i32,
                    },
                    crate::q2_bspx::LightgridChild::Node { index } => cs::Q2LightgridChild::Node {
                        index: index as i32,
                    },
                }
            }
            cs::Q2Lightgrid {
                spacing: v3(grid.spacing),
                scale: v3(grid.scale),
                min: v3(grid.min),
                size: CVec3 {
                    x: grid.size[0] as f32,
                    y: grid.size[1] as f32,
                    z: grid.size[2] as f32,
                },
                style_count: grid.style_count as i32,
                root: grid_child(grid.root),
                nodes: grid
                    .nodes
                    .into_iter()
                    .map(|node| cs::Q2LightgridNode {
                        point: CVec3 {
                            x: node.point[0] as f32,
                            y: node.point[1] as f32,
                            z: node.point[2] as f32,
                        },
                        children: [
                            grid_child(node.children[0]),
                            grid_child(node.children[1]),
                            grid_child(node.children[2]),
                            grid_child(node.children[3]),
                            grid_child(node.children[4]),
                            grid_child(node.children[5]),
                            grid_child(node.children[6]),
                            grid_child(node.children[7]),
                        ],
                    })
                    .collect(),
                leaves: grid
                    .leaves
                    .into_iter()
                    .map(|leaf| cs::Q2LightgridLeaf {
                        min: CVec3 {
                            x: leaf.min[0] as f32,
                            y: leaf.min[1] as f32,
                            z: leaf.min[2] as f32,
                        },
                        size: CVec3 {
                            x: leaf.size[0] as f32,
                            y: leaf.size[1] as f32,
                            z: leaf.size[2] as f32,
                        },
                        first_sample: leaf.first_sample as i32,
                        point_count: leaf.point_count as i32,
                    })
                    .collect(),
                samples: grid
                    .samples
                    .into_iter()
                    .map(|sample| cs::Q2LightgridSample {
                        style: sample.style as i32,
                        rgb: CVec3 {
                            x: sample.rgb[0] as f32,
                            y: sample.rgb[1] as f32,
                            z: sample.rgb[2] as f32,
                        },
                    })
                    .collect(),
            }
        }),
        decoupled_lightmaps: geometry.decoupled_lightmaps.map(|list| {
            list.into_iter()
                .map(|entry| cs::DecoupledLightmap {
                    width: entry.width as i32,
                    height: entry.height as i32,
                    lighting_offset: entry.lighting_offset.map(|v| v as i32),
                    axes: [v3(entry.axes[0]), v3(entry.axes[1])],
                    offset: quake_contracts::math::Vec2 {
                        x: entry.offset[0],
                        y: entry.offset[1],
                    },
                })
                .collect()
        }),
        extensions: map
            .bspx
            .as_ref()
            .map(|bspx| {
                let mut names: Vec<&String> = bspx.lumps.keys().collect();
                names.sort();
                names
                    .into_iter()
                    .map(|name| cs::BspExtension {
                        name: name.clone(),
                        bytes: bspx.lumps[name].clone(),
                    })
                    .collect()
            })
            .unwrap_or_default(),
    })
}

/// `decodeQ2World` full shape: parse then [`adapt_q2_bsp_full`].
pub fn decode_q2_world_full(
    data: &[u8],
    source: &str,
    read_material: Option<&dyn Fn(&str) -> Option<Vec<u8>>>,
) -> Result<quake_contracts::scene::Q2WorldGeometryFull, String> {
    adapt_q2_bsp_full(&read_q2_bsp(data, source)?, read_material)
}
