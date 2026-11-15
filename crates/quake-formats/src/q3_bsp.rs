// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 BSP map parsing.
//! Port of `parseQ3Bsp` from `src/formats/q3-map/decode.ts` and
//! `normalizeQ3Bsp` from `src/formats/q3-map/ibsp44.ts`.

use quake_foundation::reader::{BinaryError, BinaryReader};

/// Original `MAX_MAP_AREAS` is 256; collision allocates areas squared.
pub const MAX_MAP_AREAS: usize = 1024;
/// `HEADER_SIZE`.
pub const HEADER_SIZE: usize = 8 + 17 * 8;
/// Lightmap width.
pub const Q3_LIGHTMAP_WIDTH: usize = 128;
/// Lightmap height.
pub const Q3_LIGHTMAP_HEIGHT: usize = 128;
/// Lightmap bytes.
pub const Q3_LIGHTMAP_BYTES: usize = Q3_LIGHTMAP_WIDTH * Q3_LIGHTMAP_HEIGHT * 3;

fn err(source: &str, offset: usize, message: impl Into<String>) -> BinaryError {
    BinaryError::new(source, offset, message)
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Vec2 {
    pub x: f32,
    pub y: f32,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Vec3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Vec4 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub w: f32,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Bounds {
    pub min: Vec3,
    pub max: Vec3,
}

/// `BspShader`.
#[derive(Clone, Debug, PartialEq)]
pub struct BspShader {
    pub name: String,
    pub surface_flags: i32,
    pub content_flags: i32,
}

/// `BspPlane`.
#[derive(Clone, Debug, PartialEq)]
pub struct BspPlane {
    pub normal: Vec3,
    pub distance: f32,
}

/// `BspNode`.
#[derive(Clone, Debug, PartialEq)]
pub struct BspNode {
    pub plane: i32,
    pub children: [i32; 2],
    pub bounds: Bounds,
}

/// `BspLeaf`.
#[derive(Clone, Debug, PartialEq)]
pub struct BspLeaf {
    pub cluster: i32,
    pub area: i32,
    pub bounds: Bounds,
    pub first_surface: i32,
    pub surface_count: i32,
    pub first_brush: i32,
    pub brush_count: i32,
}

/// `BspModel`.
#[derive(Clone, Debug, PartialEq)]
pub struct BspModel {
    pub bounds: Bounds,
    pub first_surface: i32,
    pub surface_count: i32,
    pub first_brush: i32,
    pub brush_count: i32,
}

/// `BspBrush`.
#[derive(Clone, Debug, PartialEq)]
pub struct BspBrush {
    pub first_side: i32,
    pub side_count: i32,
    pub shader: i32,
}

/// `BspBrushSide`.
#[derive(Clone, Debug, PartialEq)]
pub struct BspBrushSide {
    pub plane: i32,
    pub shader: i32,
}

/// `BspVertex`.
#[derive(Clone, Debug, PartialEq)]
pub struct BspVertex {
    pub position: Vec3,
    pub tex_coord: Vec2,
    pub lightmap_coord: Vec2,
    pub normal: Vec3,
    pub color: Vec4,
}

/// `BspFog`.
#[derive(Clone, Debug, PartialEq)]
pub struct BspFog {
    pub shader: String,
    pub brush: i32,
    pub visible_side: i32,
}

/// Surface kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SurfaceType {
    Planar,
    Patch,
    Triangles,
    Flare,
}

/// `BspSurface`.
#[derive(Clone, Debug, PartialEq)]
pub struct BspSurface {
    pub shader: i32,
    pub fog: i32,
    pub kind: SurfaceType,
    pub first_vertex: i32,
    pub vertex_count: i32,
    pub first_index: i32,
    pub index_count: i32,
    pub lightmap: i32,
    pub lightmap_x: i32,
    pub lightmap_y: i32,
    pub lightmap_width: i32,
    pub lightmap_height: i32,
    pub lightmap_origin: Vec3,
    pub lightmap_vectors: [Vec3; 3],
    pub patch_width: i32,
    pub patch_height: i32,
}

/// `BspLightGridPoint`.
#[derive(Clone, Debug, PartialEq)]
pub struct BspLightGridPoint {
    pub ambient: Vec3,
    pub directed: Vec3,
    pub lat_long: Vec2,
}

/// `BspVisibility`.
#[derive(Clone, Debug, PartialEq)]
pub struct BspVisibility {
    pub cluster_count: i32,
    pub bytes_per_cluster: i32,
    pub bits: Vec<u8>,
}

/// `BspMap`.
#[derive(Clone, Debug, PartialEq)]
pub struct BspMap {
    pub entities: String,
    pub entity_records: Vec<Vec<(String, String)>>,
    pub shaders: Vec<BspShader>,
    pub planes: Vec<BspPlane>,
    pub nodes: Vec<BspNode>,
    pub leaves: Vec<BspLeaf>,
    pub leaf_surfaces: Vec<i32>,
    pub leaf_brushes: Vec<i32>,
    pub models: Vec<BspModel>,
    pub brushes: Vec<BspBrush>,
    pub brush_sides: Vec<BspBrushSide>,
    pub vertices: Vec<BspVertex>,
    pub indices: Vec<i32>,
    pub fogs: Vec<BspFog>,
    pub surfaces: Vec<BspSurface>,
    pub lightmaps: Vec<Vec<u8>>,
    pub light_grid: Vec<BspLightGridPoint>,
    pub visibility: Option<BspVisibility>,
}


fn cvec(v: &Vec3) -> quake_contracts::math::Vec3 {
    quake_contracts::math::Vec3 { x: v.x, y: v.y, z: v.z }
}

fn cbounds(b: &Bounds) -> quake_contracts::math::Bounds {
    quake_contracts::math::Bounds { min: cvec(&b.min), max: cvec(&b.max) }
}

fn child(value: i32) -> quake_contracts::scene::BspChild {
    if value < 0 {
        quake_contracts::scene::BspChild::Leaf {
            index: value.unsigned_abs() - 1,
        }
    } else {
        quake_contracts::scene::BspChild::Node { index: value as u32 }
    }
}

fn cplane(value: &BspPlane) -> quake_contracts::scene::BspPlane {
    let n = &value.normal;
    let plane_type = if n.x == 1.0 {
        0
    } else if n.y == 1.0 {
        1
    } else if n.z == 1.0 {
        2
    } else {
        3
    };
    let signbits = (if n.x < 0.0 { 1 } else { 0 })
        | (if n.y < 0.0 { 2 } else { 0 })
        | (if n.z < 0.0 { 4 } else { 0 });
    quake_contracts::scene::BspPlane {
        plane: quake_contracts::math::Plane {
            normal: cvec(n),
            distance: value.distance,
        },
        plane_type,
        signbits,
    }
}

/// `adaptQ3Bsp` in `formats/q3-map/world.ts` (collision subset; fogs,
/// lightmaps, and lightgrid have no contracts consumer yet).
pub fn adapt_q3_bsp(map: &BspMap) -> quake_contracts::scene::Q3WorldGeometry {
    quake_contracts::scene::Q3WorldGeometry {
        entities: map.entities.clone(),
        shaders: map
            .shaders
            .iter()
            .map(|shader| quake_contracts::scene::Q3BspShader {
                name: shader.name.clone(),
                surface_flags: shader.surface_flags,
                content_flags: shader.content_flags,
            })
            .collect(),
        planes: map.planes.iter().map(cplane).collect(),
        nodes: map
            .nodes
            .iter()
            .map(|node| quake_contracts::scene::BspNode {
                plane: node.plane,
                children: [child(node.children[0]), child(node.children[1])],
            })
            .collect(),
        leaves: map
            .leaves
            .iter()
            .map(|leaf| quake_contracts::scene::Q3BspLeaf {
                cluster: leaf.cluster,
                area: leaf.area,
                bounds: cbounds(&leaf.bounds),
                surfaces: (leaf.first_surface, leaf.surface_count),
                brushes: (leaf.first_brush, leaf.brush_count),
            })
            .collect(),
        leaf_surfaces: map.leaf_surfaces.clone(),
        leaf_brushes: map.leaf_brushes.clone(),
        models: map
            .models
            .iter()
            .map(|model| quake_contracts::scene::Q3BspModel {
                bounds: cbounds(&model.bounds),
                surfaces: (model.first_surface, model.surface_count),
                brushes: (model.first_brush, model.brush_count),
            })
            .collect(),
        brushes: map
            .brushes
            .iter()
            .map(|brush| quake_contracts::scene::Q3BspBrush {
                sides: (brush.first_side, brush.side_count),
                shader: brush.shader,
            })
            .collect(),
        brush_sides: map
            .brush_sides
            .iter()
            .map(|side| quake_contracts::scene::Q3BspBrushSide {
                plane: side.plane,
                shader: side.shader,
            })
            .collect(),
        vertices: map
            .vertices
            .iter()
            .map(|vertex| quake_contracts::scene::Q3BspVertex {
                position: cvec(&vertex.position),
            })
            .collect(),
        indices: map.indices.clone(),
        surfaces: map
            .surfaces
            .iter()
            .map(|surface| quake_contracts::scene::Q3BspSurface {
                shader: surface.shader,
                fog: surface.fog,
                vertices: (surface.first_vertex, surface.vertex_count),
                indices: (surface.first_index, surface.index_count),
                kind: match surface.kind {
                    SurfaceType::Planar => quake_contracts::scene::Q3BspSurfaceKind::Planar,
                    SurfaceType::Triangles => {
                        quake_contracts::scene::Q3BspSurfaceKind::Triangles
                    }
                    SurfaceType::Flare => quake_contracts::scene::Q3BspSurfaceKind::Flare,
                    SurfaceType::Patch => quake_contracts::scene::Q3BspSurfaceKind::Patch,
                },
                width: surface.patch_width,
                height: surface.patch_height,
            })
            .collect(),
        visibility: map.visibility.as_ref().map(|value| {
            quake_contracts::scene::Q3BspVisibility {
                cluster_count: value.cluster_count,
                bytes_per_cluster: value.bytes_per_cluster,
                bits: value.bits.clone(),
            }
        }),
    }
}

/// `decodeQ3World`: parse then adapt.
pub fn decode_q3_world(data: &[u8], source: &str) -> Result<quake_contracts::scene::Q3WorldGeometry, BinaryError> {
    Ok(adapt_q3_bsp(&parse_q3_bsp(data, source)?))
}

fn cvec2(v: &Vec2) -> quake_contracts::math::Vec2 {
    quake_contracts::math::Vec2 { x: v.x, y: v.y }
}

fn cvec4(v: &Vec4) -> quake_contracts::math::Vec4 {
    quake_contracts::math::Vec4 { x: v.x, y: v.y, z: v.z, w: v.w }
}

/// `adaptQ3Bsp` full shape in `formats/q3-map/world.ts`: every codec
/// field including fogs, lightmaps, lightgrid, vertex
/// texcoords/normals/colors, bounds, and index ranges.
/// The collision subset above ([`adapt_q3_bsp`]) stays for
/// collision callers; render/material callers use this full shape.
pub fn adapt_q3_bsp_full(map: &BspMap) -> quake_contracts::scene::Q3WorldGeometryFull {
    fn range(first: i32, count: i32) -> quake_contracts::scene::IndexRange {
        quake_contracts::scene::IndexRange { first, count }
    }
    quake_contracts::scene::Q3WorldGeometryFull {
        entities: map.entities.clone(),
        shaders: map
            .shaders
            .iter()
            .map(|shader| quake_contracts::scene::Q3BspShader {
                name: shader.name.clone(),
                surface_flags: shader.surface_flags,
                content_flags: shader.content_flags,
            })
            .collect(),
        planes: map.planes.iter().map(cplane).collect(),
        nodes: map
            .nodes
            .iter()
            .map(|node| quake_contracts::scene::Q3BspNode {
                plane: node.plane,
                children: [child(node.children[0]), child(node.children[1])],
                bounds: cbounds(&node.bounds),
            })
            .collect(),
        leaves: map
            .leaves
            .iter()
            .map(|leaf| quake_contracts::scene::Q3BspLeafFull {
                cluster: leaf.cluster,
                area: leaf.area,
                bounds: cbounds(&leaf.bounds),
                surfaces: range(leaf.first_surface, leaf.surface_count),
                brushes: range(leaf.first_brush, leaf.brush_count),
            })
            .collect(),
        leaf_surfaces: map.leaf_surfaces.clone(),
        leaf_brushes: map.leaf_brushes.clone(),
        models: map
            .models
            .iter()
            .map(|model| quake_contracts::scene::Q3BspModelFull {
                bounds: cbounds(&model.bounds),
                surfaces: range(model.first_surface, model.surface_count),
                brushes: range(model.first_brush, model.brush_count),
            })
            .collect(),
        brushes: map
            .brushes
            .iter()
            .map(|brush| quake_contracts::scene::Q3BspBrushFull {
                sides: range(brush.first_side, brush.side_count),
                shader: brush.shader,
            })
            .collect(),
        brush_sides: map
            .brush_sides
            .iter()
            .map(|side| quake_contracts::scene::Q3BspBrushSideFull {
                plane: side.plane,
                shader: side.shader,
            })
            .collect(),
        vertices: map
            .vertices
            .iter()
            .map(|vertex| quake_contracts::scene::Q3BspVertexFull {
                position: cvec(&vertex.position),
                tex_coord: cvec2(&vertex.tex_coord),
                lightmap_coord: cvec2(&vertex.lightmap_coord),
                normal: cvec(&vertex.normal),
                color: cvec4(&vertex.color),
            })
            .collect(),
        indices: map.indices.clone(),
        fogs: map
            .fogs
            .iter()
            .map(|fog| quake_contracts::scene::Q3BspFog {
                shader: fog.shader.clone(),
                brush: fog.brush,
                visible_side: fog.visible_side,
            })
            .collect(),
        surfaces: map
            .surfaces
            .iter()
            .map(|surface| quake_contracts::scene::Q3BspSurfaceFull {
                shader: surface.shader,
                fog: surface.fog,
                vertices: range(surface.first_vertex, surface.vertex_count),
                indices: range(surface.first_index, surface.index_count),
                lightmap: quake_contracts::scene::Q3BspLightmap {
                    image: surface.lightmap,
                    x: surface.lightmap_x,
                    y: surface.lightmap_y,
                    width: surface.lightmap_width,
                    height: surface.lightmap_height,
                    origin: cvec(&surface.lightmap_origin),
                    vectors: [
                        cvec(&surface.lightmap_vectors[0]),
                        cvec(&surface.lightmap_vectors[1]),
                        cvec(&surface.lightmap_vectors[2]),
                    ],
                },
                kind: match surface.kind {
                    SurfaceType::Planar => quake_contracts::scene::Q3BspSurfaceKind::Planar,
                    SurfaceType::Triangles => {
                        quake_contracts::scene::Q3BspSurfaceKind::Triangles
                    }
                    SurfaceType::Flare => quake_contracts::scene::Q3BspSurfaceKind::Flare,
                    SurfaceType::Patch => quake_contracts::scene::Q3BspSurfaceKind::Patch,
                },
                width: surface.patch_width,
                height: surface.patch_height,
            })
            .collect(),
        lightmaps: map.lightmaps.clone(),
        light_grid: map
            .light_grid
            .iter()
            .map(|point| quake_contracts::scene::Q3LightGridPoint {
                ambient: cvec(&point.ambient),
                directed: cvec(&point.directed),
                lat_long: cvec2(&point.lat_long),
            })
            .collect(),
        visibility: map.visibility.as_ref().map(|value| {
            quake_contracts::scene::Q3BspVisibility {
                cluster_count: value.cluster_count,
                bytes_per_cluster: value.bytes_per_cluster,
                bits: value.bits.clone(),
            }
        }),
    }
}

/// `decodeQ3World` full shape: parse then [`adapt_q3_bsp_full`].
pub fn decode_q3_world_full(
    data: &[u8],
    source: &str,
) -> Result<quake_contracts::scene::Q3WorldGeometryFull, BinaryError> {
    Ok(adapt_q3_bsp_full(&parse_q3_bsp(data, source)?))
}

fn vec2(reader: &mut BinaryReader<'_>) -> Result<Vec2, BinaryError> {
    Ok(Vec2 { x: reader.finite_f32()?, y: reader.finite_f32()? })
}

fn vec3(reader: &mut BinaryReader<'_>) -> Result<Vec3, BinaryError> {
    Ok(Vec3 { x: reader.finite_f32()?, y: reader.finite_f32()?, z: reader.finite_f32()? })
}

fn int_vec3(reader: &mut BinaryReader<'_>) -> Result<Vec3, BinaryError> {
    Ok(Vec3 { x: reader.i32()? as f32, y: reader.i32()? as f32, z: reader.i32()? as f32 })
}

fn byte_vec3(reader: &mut BinaryReader<'_>) -> Result<Vec3, BinaryError> {
    Ok(Vec3 { x: reader.u8()? as f32, y: reader.u8()? as f32, z: reader.u8()? as f32 })
}

#[derive(Clone, Copy)]
struct Lump {
    offset: i64,
    length: i64,
}

fn read_surface(reader: &mut BinaryReader<'_>, source: &str) -> Result<BspSurface, BinaryError> {
    let shader = reader.i32()?;
    let fog = reader.i32()?;
    let type_offset = reader.offset();
    let kind = reader.i32()?;
    let kind = match kind {
        1 => SurfaceType::Planar,
        2 => SurfaceType::Patch,
        3 => SurfaceType::Triangles,
        4 => SurfaceType::Flare,
        other => return Err(err(source, type_offset, format!("unknown BSP surface type {other}"))),
    };
    let first_vertex = reader.i32()?;
    let vertex_count = reader.i32()?;
    let first_index = reader.i32()?;
    let index_count = reader.i32()?;
    let lightmap = reader.i32()?;
    let lightmap_x = reader.i32()?;
    let lightmap_y = reader.i32()?;
    let lightmap_width = reader.i32()?;
    let lightmap_height = reader.i32()?;
    let lightmap_origin = vec3(reader)?;
    let lightmap_vectors = [vec3(reader)?, vec3(reader)?, vec3(reader)?];
    let patch_width = reader.i32()?;
    let patch_height = reader.i32()?;
    Ok(BspSurface {
        shader,
        fog,
        kind,
        first_vertex,
        vertex_count,
        first_index,
        index_count,
        lightmap,
        lightmap_x,
        lightmap_y,
        lightmap_width,
        lightmap_height,
        lightmap_origin,
        lightmap_vectors,
        patch_width,
        patch_height,
    })
}

/// `parseQ3Bsp` in `src/formats/q3-map/decode.ts`.
pub fn parse_q3_bsp(data: &[u8], source: &str) -> Result<BspMap, BinaryError> {
    let data = normalize_q3_bsp(data, source)?;
    let data_ref: &[u8] = &data;
    parse_q3_bsp_v46(data_ref, source)
}

/// `parseQ3Bsp` on already-v46 data.
pub fn parse_q3_bsp_v46(data: &[u8], source: &str) -> Result<BspMap, BinaryError> {
    let mut reader = BinaryReader::with_source(data, source);
    if reader.u32()? != 0x5053_4249 {
        return Err(err(source, 0, "expected IBSP magic"));
    }
    if reader.i32()? != 46 {
        return Err(err(source, 4, "expected BSP version 46"));
    }
    let mut lumps = Vec::with_capacity(17);
    for index in 0..17 {
        let offset = reader.i32()? as i64;
        let length = reader.i32()? as i64;
        if offset < 0
            || length < 0
            || offset > data.len() as i64 - length
            || (length > 0 && offset < HEADER_SIZE as i64)
        {
            return Err(err(
                source,
                8 + index * 8,
                format!("invalid lump {index} range {offset}+{length}"),
            ));
        }
        lumps.push(Lump { offset, length });
    }
    let lump = |index: usize| lumps[index];
    fn records<T, F: FnMut(&mut BinaryReader<'_>, &str) -> Result<T, BinaryError>>(
        data: &[u8],
        source: &str,
        section: Lump,
        index: usize,
        stride: usize,
        mut read: F,
    ) -> Result<Vec<T>, BinaryError> {
        if section.length % stride as i64 != 0 {
            return Err(err(
                source,
                section.offset as usize,
                format!("lump {index} length {} is not a multiple of {stride}", section.length),
            ));
        }
        let mut cursor = BinaryReader::with_source(data, source);
        cursor.seek(section.offset as usize)?;
        let mut result = Vec::new();
        for _ in 0..section.length as usize / stride {
            result.push(read(&mut cursor, source)?);
        }
        Ok(result)
    }
    let entities = {
        let mut cursor = BinaryReader::with_source(data, source);
        cursor.seek(lump(0).offset as usize)?;
        cursor.fixed_byte_string(lump(0).length as usize)?
    };
    let shaders = records::<BspShader, _>(data, source, lump(1), 1, 72, |r, _| {
        Ok(BspShader { name: r.fixed_byte_string(64)?, surface_flags: r.i32()?, content_flags: r.i32()? })
    })?;
    let planes = records::<BspPlane, _>(data, source, lump(2), 2, 16, |r, _| {
        Ok(BspPlane { normal: vec3(r)?, distance: r.finite_f32()? })
    })?;
    let nodes = records::<BspNode, _>(data, source, lump(3), 3, 36, |r, _| {
        Ok(BspNode {
            plane: r.i32()?,
            children: [r.i32()?, r.i32()?],
            bounds: Bounds { min: int_vec3(r)?, max: int_vec3(r)? },
        })
    })?;
    let leaves = records::<BspLeaf, _>(data, source, lump(4), 4, 48, |r, _| {
        Ok(BspLeaf {
            cluster: r.i32()?,
            area: r.i32()?,
            bounds: Bounds { min: int_vec3(r)?, max: int_vec3(r)? },
            first_surface: r.i32()?,
            surface_count: r.i32()?,
            first_brush: r.i32()?,
            brush_count: r.i32()?,
        })
    })?;
    let leaf_surfaces = records::<i32, _>(data, source, lump(5), 5, 4, |r, _| r.i32())?;
    let leaf_brushes = records::<i32, _>(data, source, lump(6), 6, 4, |r, _| r.i32())?;
    let models = records::<BspModel, _>(data, source, lump(7), 7, 40, |r, _| {
        Ok(BspModel {
            bounds: Bounds { min: vec3(r)?, max: vec3(r)? },
            first_surface: r.i32()?,
            surface_count: r.i32()?,
            first_brush: r.i32()?,
            brush_count: r.i32()?,
        })
    })?;
    let brushes = records::<BspBrush, _>(data, source, lump(8), 8, 12, |r, _| {
        Ok(BspBrush { first_side: r.i32()?, side_count: r.i32()?, shader: r.i32()? })
    })?;
    let brush_sides = records::<BspBrushSide, _>(data, source, lump(9), 9, 8, |r, _| {
        Ok(BspBrushSide { plane: r.i32()?, shader: r.i32()? })
    })?;
    let vertices = records::<BspVertex, _>(data, source, lump(10), 10, 44, |r, _| {
        Ok(BspVertex {
            position: vec3(r)?,
            tex_coord: vec2(r)?,
            lightmap_coord: Vec2 { x: r.f32()?, y: r.f32()? },
            normal: vec3(r)?,
            color: Vec4 { x: r.u8()? as f32, y: r.u8()? as f32, z: r.u8()? as f32, w: r.u8()? as f32 },
        })
    })?;
    let indices = records::<i32, _>(data, source, lump(11), 11, 4, |r, _| r.i32())?;
    let fogs = records::<BspFog, _>(data, source, lump(12), 12, 72, |r, _| {
        Ok(BspFog { shader: r.fixed_byte_string(64)?, brush: r.i32()?, visible_side: r.i32()? })
    })?;
    let surfaces = records::<BspSurface, _>(data, source, lump(13), 13, 104, |r, src| read_surface(r, src))?;
    let lightmaps = records::<Vec<u8>, _>(data, source, lump(14), 14, Q3_LIGHTMAP_BYTES, |r, _| {
        Ok(r.bytes(Q3_LIGHTMAP_BYTES)?.to_vec())
    })?;
    let light_grid = records::<BspLightGridPoint, _>(data, source, lump(15), 15, 8, |r, _| {
        Ok(BspLightGridPoint {
            ambient: byte_vec3(r)?,
            directed: byte_vec3(r)?,
            lat_long: Vec2 { x: r.u8()? as f32, y: r.u8()? as f32 },
        })
    })?;
    let visibility_lump = lump(16);
    let visibility = if visibility_lump.length != 0 {
        let mut cursor = BinaryReader::with_source(data, source);
        cursor.seek(visibility_lump.offset as usize)?;
        if visibility_lump.length < 8 {
            return Err(err(source, cursor.offset(), "truncated visibility header"));
        }
        let cluster_count = cursor.i32()?;
        let bytes_per_cluster = cursor.i32()?;
        if cluster_count < 0
            || bytes_per_cluster < (cluster_count + 7) / 8
            || cluster_count as i64 * bytes_per_cluster as i64 != visibility_lump.length - 8
        {
            return Err(err(source, visibility_lump.offset as usize, "invalid visibility dimensions"));
        }
        Some(BspVisibility {
            cluster_count,
            bytes_per_cluster,
            bits: cursor.bytes((visibility_lump.length - 8) as usize)?.to_vec(),
        })
    } else {
        None
    };
    validate_bsp(&lumps, source, &shaders, &planes, &nodes, &leaves, &leaf_surfaces, &leaf_brushes, &models, &brushes, &brush_sides, &vertices, &indices, &fogs, &surfaces, &lightmaps, &visibility)?;
    let entity_records = match quake_core::common_parse::parse_entities_named(
        &entities,
        &format!("{source}:entities"),
    ) {
        Ok(records) => records,
        Err(error) => {
            let text_source = error.source_name.clone();
            return Err(err(&text_source, 0, error.message()));
        }
    };
    Ok(BspMap {
        entities,
        entity_records,
        shaders,
        planes,
        nodes,
        leaves,
        leaf_surfaces,
        leaf_brushes,
        models,
        brushes,
        brush_sides,
        vertices,
        indices,
        fogs,
        surfaces,
        lightmaps,
        light_grid,
        visibility,
    })
}

#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
fn validate_bsp(
    lumps: &[Lump],
    source: &str,
    shaders: &[BspShader],
    planes: &[BspPlane],
    nodes: &[BspNode],
    leaves: &[BspLeaf],
    leaf_surfaces: &[i32],
    leaf_brushes: &[i32],
    models: &[BspModel],
    brushes: &[BspBrush],
    brush_sides: &[BspBrushSide],
    vertices: &[BspVertex],
    indices: &[i32],
    fogs: &[BspFog],
    surfaces: &[BspSurface],
    lightmaps: &[Vec<u8>],
    visibility: &Option<BspVisibility>,
) -> Result<(), BinaryError> {
    let fail = |offset: usize, message: &str| -> BinaryError { err(source, offset, message) };
    let reference = |value: i32, count: usize, offset: usize, name: &str| -> Result<(), BinaryError> {
        if value < 0 || value as usize >= count {
            return Err(fail(offset, &format!("{name} index {value} outside 0..{}", count.saturating_sub(1))));
        }
        Ok(())
    };
    let range = |first: i32, count: i32, total: usize, offset: usize, name: &str| -> Result<(), BinaryError> {
        if first < 0 || count < 0 || first as i64 > total as i64 - count as i64 {
            return Err(fail(offset, &format!("{name} range {first}+{count} exceeds {total}")));
        }
        Ok(())
    };
    for (index, node) in nodes.iter().enumerate() {
        let offset = lumps[3].offset as usize + index * 36;
        reference(node.plane, planes.len(), offset, "node plane")?;
        for (side, child) in node.children.iter().enumerate() {
            let target = if *child < 0 {
                child.unsigned_abs() - 1
            } else {
                *child as u32
            };
            let count = if *child < 0 { leaves.len() } else { nodes.len() };
            if (target as usize) >= count {
                return Err(fail(
                    offset + 4 + side * 4,
                    &format!("node child index {target} outside 0..{}", count.saturating_sub(1)),
                ));
            }
        }
    }
    let mut visited = vec![0u8; nodes.len()];
    let mut stack: Vec<(usize, bool)> = Vec::new();
    for root in 0..nodes.len() {
        if visited[root] == 2 {
            continue;
        }
        stack.push((root, false));
        while let Some((current, exiting)) = stack.pop() {
            if exiting {
                visited[current] = 2;
                continue;
            }
            if visited[current] == 1 {
                return Err(fail(lumps[3].offset as usize + current * 36, "cycle in BSP nodes"));
            }
            if visited[current] == 2 {
                continue;
            }
            visited[current] = 1;
            let node = match nodes.get(current) {
                Some(node) => node,
                None => return Err(fail(lumps[3].offset as usize, "missing BSP node")),
            };
            stack.push((current, true));
            for child in node.children {
                if child >= 0 {
                    stack.push((child as usize, false));
                }
            }
        }
    }
    for (index, leaf) in leaves.iter().enumerate() {
        let offset = lumps[4].offset as usize + index * 48;
        if leaf.cluster < -1 || (visibility.is_some() && leaf.cluster >= visibility.as_ref().unwrap().cluster_count) {
            return Err(fail(offset, "invalid leaf cluster"));
        }
        if leaf.area < -1 || leaf.area as usize >= MAX_MAP_AREAS {
            return Err(fail(offset + 4, "invalid leaf area"));
        }
        range(leaf.first_surface, leaf.surface_count, leaf_surfaces.len(), offset + 32, "leaf surfaces")?;
        range(leaf.first_brush, leaf.brush_count, leaf_brushes.len(), offset + 40, "leaf brushes")?;
    }
    for (index, value) in leaf_surfaces.iter().enumerate() {
        reference(*value, surfaces.len(), lumps[5].offset as usize + index * 4, "leaf surface")?;
    }
    for (index, value) in leaf_brushes.iter().enumerate() {
        reference(*value, brushes.len(), lumps[6].offset as usize + index * 4, "leaf brush")?;
    }
    for (index, model) in models.iter().enumerate() {
        let offset = lumps[7].offset as usize + index * 40;
        range(model.first_surface, model.surface_count, surfaces.len(), offset + 24, "model surfaces")?;
        range(model.first_brush, model.brush_count, brushes.len(), offset + 32, "model brushes")?;
    }
    for (index, brush) in brushes.iter().enumerate() {
        let offset = lumps[8].offset as usize + index * 12;
        range(brush.first_side, brush.side_count, brush_sides.len(), offset, "brush sides")?;
        reference(brush.shader, shaders.len(), offset + 8, "brush shader")?;
    }
    for (index, side) in brush_sides.iter().enumerate() {
        reference(side.plane, planes.len(), lumps[9].offset as usize + index * 8, "brush side plane")?;
        reference(side.shader, shaders.len(), lumps[9].offset as usize + index * 8 + 4, "brush side shader")?;
    }
    for (index, fog) in fogs.iter().enumerate() {
        let offset = lumps[12].offset as usize + index * 72;
        reference(fog.brush, brushes.len(), offset + 64, "fog brush")?;
        let brush = match brushes.get(fog.brush as usize) {
            Some(brush) => brush,
            None => return Err(fail(offset + 64, "missing fog brush")),
        };
        if fog.visible_side != -1 {
            reference(fog.visible_side, brush.side_count as usize, offset + 68, "fog visible side")?;
        }
    }
    let mut lightmap_use = vec![0u8; vertices.len()];
    let mut surface_work = 0usize;
    for (index, item) in surfaces.iter().enumerate() {
        let offset = lumps[13].offset as usize + index * 104;
        reference(item.shader, shaders.len(), offset, "surface shader")?;
        let retail_flare_fog = item.kind == SurfaceType::Flare && item.fog == 0 && fogs.is_empty();
        if item.fog != -1 && !retail_flare_fog {
            reference(item.fog, fogs.len(), offset + 4, "surface fog")?;
        }
        range(item.first_vertex, item.vertex_count, vertices.len(), offset + 12, "surface vertices")?;
        range(item.first_index, item.index_count, indices.len(), offset + 20, "surface indices")?;
        surface_work += item.vertex_count.max(0) as usize + item.index_count.max(0) as usize;
        if surface_work > 4 * (vertices.len() + indices.len()) + 65536 {
            return Err(fail(offset + 12, "surface ranges overlap excessively"));
        }
        let uses_lightmap = (item.kind == SurfaceType::Planar || item.kind == SurfaceType::Patch)
            && item.lightmap >= 0
            && (item.lightmap as usize) < lightmaps.len();
        if item.kind == SurfaceType::Planar || item.kind == SurfaceType::Patch {
            if item.lightmap < -4 {
                return Err(fail(offset + 28, "invalid lightmap sentinel"));
            }
        }
        for vertex_index in item.first_vertex..item.first_vertex + item.vertex_count {
            if uses_lightmap {
                lightmap_use[vertex_index as usize] = 2;
            } else if lightmap_use[vertex_index as usize] != 2 {
                lightmap_use[vertex_index as usize] = 1;
            }
        }
        if item.kind == SurfaceType::Patch {
            if item.patch_width < 3
                || item.patch_height < 3
                || item.patch_width % 2 != 1
                || item.patch_height % 2 != 1
                || item.patch_width * item.patch_height != item.vertex_count
            {
                return Err(fail(offset + 96, "invalid patch control grid"));
            }
        }
        if (item.kind == SurfaceType::Planar || item.kind == SurfaceType::Triangles) && item.index_count % 3 != 0 {
            return Err(fail(offset + 24, "triangle index count is not a multiple of 3"));
        }
        for vertex_index in item.first_index..item.first_index + item.index_count {
            let value = match indices.get(vertex_index as usize) {
                Some(value) => *value,
                None => return Err(fail(lumps[11].offset as usize + vertex_index as usize * 4, "missing surface index")),
            };
            reference(value, item.vertex_count as usize, lumps[11].offset as usize + vertex_index as usize * 4, "surface local vertex")?;
        }
    }
    for (index, vertex) in vertices.iter().enumerate() {
        if lightmap_use[index] == 1 {
            continue;
        }
        if !vertex.lightmap_coord.x.is_finite() {
            return Err(fail(lumps[10].offset as usize + index * 44 + 20, "non-finite lightmap coordinate"));
        }
        if !vertex.lightmap_coord.y.is_finite() {
            return Err(fail(lumps[10].offset as usize + index * 44 + 24, "non-finite lightmap coordinate"));
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// IBSP44 normalization
// ---------------------------------------------------------------------------

struct Writer(Vec<u8>);

impl Writer {
    fn new() -> Self {
        Self(Vec::new())
    }
    fn with_capacity(capacity: usize) -> Self {
        Self(Vec::with_capacity(capacity))
    }
    fn i32(&mut self, value: i32) {
        self.0.extend_from_slice(&value.to_le_bytes());
    }
    fn u32(&mut self, value: u32) {
        self.0.extend_from_slice(&value.to_le_bytes());
    }
    fn bytes(&mut self, value: &[u8]) {
        self.0.extend_from_slice(value);
    }
    fn finish(self) -> Vec<u8> {
        self.0
    }
}

fn load_i32(bytes: &[u8], offset: usize) -> i32 {
    i32::from_le_bytes([bytes[offset], bytes[offset + 1], bytes[offset + 2], bytes[offset + 3]])
}

/// `normalizeQ3Bsp` in `src/formats/q3-map/ibsp44.ts`.
pub fn normalize_q3_bsp(data: &[u8], source: &str) -> Result<Vec<u8>, BinaryError> {
    if data.len() < 8 {
        return Ok(data.to_vec());
    }
    let magic = u32::from_le_bytes([data[0], data[1], data[2], data[3]]);
    let version = load_i32(data, 4);
    if magic != 0x5053_4249 || version != 44 {
        return Ok(data.to_vec());
    }
    let fail = |offset: usize, message: &str| -> BinaryError { err(source, offset, message) };
    if data.len() < 128 {
        return Err(fail(8, "truncated IBSP44 directory"));
    }
    let mut sections: Vec<&[u8]> = Vec::with_capacity(15);
    for index in 0..15 {
        let offset = load_i32(data, 8 + index * 8) as i64;
        let length = load_i32(data, 12 + index * 8) as i64;
        if offset < 0 || length < 0 || offset > data.len() as i64 - length || (length > 0 && offset < 128) {
            return Err(fail(8 + index * 8, "invalid IBSP44 lump range"));
        }
        sections.push(&data[offset as usize..(offset + length) as usize]);
    }
    let section = |index: usize| sections[index];
    let records = |index: usize, stride: usize| -> Result<Vec<&[u8]>, BinaryError> {
        let bytes = section(index);
        if bytes.len() % stride != 0 {
            return Err(fail(8 + index * 8, &format!("invalid IBSP44 record size {stride}")));
        }
        Ok(bytes.chunks_exact(stride).collect())
    };
    let int = |record: &[u8], offset: usize| -> i32 { load_i32(record, offset) };
    fn bytes_at<'x>(record: &'x [u8], offset: usize, length: usize) -> &'x [u8] {
        &record[offset..offset + length]
    }
    fn at<'x>(items: &[&'x [u8]], index: i32, source: &str) -> Result<&'x [u8], BinaryError> {
        if index < 0 || index as usize >= items.len() {
            return Err(err(source, 0, format!("invalid IBSP44 reference {index}")));
        }
        Ok(items[index as usize])
    }
    fn at2<'x>(items: &[&'x [u8]], index: i32, source: &str) -> Result<&'x [u8], BinaryError> {
        at(items, index, source)
    }
    let range = |first: i32, count: i32, length: i32| -> Result<(), BinaryError> {
        if first < 0 || count < 0 || first as i64 > length as i64 - count as i64 {
            return Err(fail(0, "invalid IBSP44 record range"));
        }
        Ok(())
    };
    let planes = records(1, 20)?;
    let nodes = records(2, 36)?;
    let leaves = records(3, 48)?;
    let leaf_surfaces = records(4, 4)?;
    let leaf_brushes = records(5, 4)?;
    let models = records(6, 48)?;
    let brushes = records(7, 12)?;
    let sides = records(8, 8)?;
    let surfaces = records(12, 164)?;
    let fogs = records(13, 68)?;
    let vertex_lump_length = (section(11).len() / 44) as i64;
    let original_indices: Vec<i32> = records(14, 4)?.iter().map(|record| int(record, 0)).collect();
    let mut indices = original_indices.clone();
    let mut side_names: std::collections::HashMap<i32, Vec<u8>> = std::collections::HashMap::new();
    for surface in &surfaces {
        let side = int(surface, 68);
        if side >= 0 {
            at2(&sides, side, source)?;
            side_names.insert(side, bytes_at(surface, 0, 64).to_vec());
        }
    }
    let mut side_contents: std::collections::HashMap<i32, i32> = std::collections::HashMap::new();
    for brush in &brushes {
        let first = int(brush, 0);
        let count = int(brush, 4);
        range(first, count, sides.len() as i32)?;
        for i in first..first + count {
            side_contents.insert(i, int(brush, 8));
        }
    }
    let mut shader_records: Vec<Vec<u8>> = Vec::new();
    let mut shader_ids: std::collections::HashMap<(Vec<u8>, i32, i32), i32> = std::collections::HashMap::new();
    let shader = |shader_records: &mut Vec<Vec<u8>>,
                  shader_ids: &mut std::collections::HashMap<(Vec<u8>, i32, i32), i32>,
                  name: &[u8],
                  flags: i32,
                  contents: i32|
     -> i32 {
        let key = (name.to_vec(), flags, contents);
        if let Some(existing) = shader_ids.get(&key) {
            return *existing;
        }
        let mut writer = Writer::with_capacity(72);
        writer.bytes(name);
        writer.i32(flags);
        writer.i32(contents);
        let id = shader_records.len() as i32;
        shader_records.push(writer.finish());
        shader_ids.insert(key, id);
        id
    };
    let empty_name = vec![0u8; 64];
    let mut brush_records = Vec::with_capacity(brushes.len());
    for brush in &brushes {
        let first = int(brush, 0);
        let mut writer = Writer::with_capacity(12);
        writer.i32(first);
        writer.i32(int(brush, 4));
        let name = side_names.get(&first).unwrap_or(&empty_name);
        writer.i32(shader(&mut shader_records, &mut shader_ids, name, 0, int(brush, 8)));
        brush_records.push(writer.finish());
    }
    let mut side_records = Vec::with_capacity(sides.len());
    for (index, side) in sides.iter().enumerate() {
        let mut writer = Writer::with_capacity(8);
        writer.i32(int(side, 0));
        let name = side_names.get(&(index as i32)).unwrap_or(&empty_name);
        writer.i32(shader(
            &mut shader_records,
            &mut shader_ids,
            name,
            int(side, 4),
            *side_contents.get(&(index as i32)).unwrap_or(&0),
        ));
        side_records.push(writer.finish());
    }
    let mut surface_records = Vec::with_capacity(surfaces.len());
    for surface in &surfaces {
        let side_index = int(surface, 68);
        let flags = if side_index < 0 { 0 } else { int(at2(&sides, side_index, source)?, 4) };
        let patch_width = int(surface, 88);
        let patch_height = int(surface, 92);
        let vertex_count = int(surface, 76);
        let mut first_index = int(surface, 80);
        let mut index_count = int(surface, 84);
        range(first_index, index_count, original_indices.len() as i32)?;
        let kind = if patch_width > 0 && patch_height > 0 {
            2
        } else if index_count > 0 {
            3
        } else {
            1
        };
        if kind == 1 {
            if vertex_count < 3 {
                return Err(fail(0, "IBSP44 polygon has fewer than three vertices"));
            }
            range(int(surface, 72), vertex_count, vertex_lump_length as i32)?;
            first_index = indices.len() as i32;
            for i in 1..vertex_count - 1 {
                indices.push(0);
                indices.push(i);
                indices.push(i + 1);
            }
            index_count = indices.len() as i32 - first_index;
        }
        let mut writer = Writer::with_capacity(104);
        writer.i32(shader(
            &mut shader_records,
            &mut shader_ids,
            bytes_at(surface, 0, 64),
            flags,
            *side_contents.get(&side_index).unwrap_or(&0),
        ));
        writer.i32(int(surface, 64));
        writer.i32(kind);
        writer.i32(int(surface, 72));
        writer.i32(vertex_count);
        writer.i32(first_index);
        writer.i32(index_count);
        writer.bytes(bytes_at(surface, 96, 68));
        writer.i32(patch_width);
        writer.i32(patch_height);
        surface_records.push(writer.finish());
    }
    let mut walked: usize = 0;
    let walk_budget = 4 * (nodes.len() + leaves.len() + leaf_surfaces.len() + leaf_brushes.len()) + 65536;
    let mut model_records = Vec::with_capacity(models.len());
    for model in &models {
        let mut surface_ids = std::collections::BTreeSet::new();
        let mut brush_ids = std::collections::BTreeSet::new();
        let mut visited = std::collections::BTreeSet::new();
        let mut pending = vec![int(model, 36)];
        while let Some(node_id) = pending.pop() {
            if visited.contains(&node_id) {
                continue;
            }
            visited.insert(node_id);
            walked += 1;
            if walked > walk_budget {
                return Err(fail(0, "IBSP44 model node walks overlap excessively"));
            }
            if node_id >= 0 {
                let node = at2(&nodes, node_id, source)?;
                pending.push(int(node, 4));
                pending.push(int(node, 8));
                continue;
            }
            let leaf = at2(&leaves, -node_id - 1, source)?;
            let first_surface = int(leaf, 32);
            let surface_count = int(leaf, 36);
            let first_brush = int(leaf, 40);
            let brush_count = int(leaf, 44);
            range(first_surface, surface_count, leaf_surfaces.len() as i32)?;
            range(first_brush, brush_count, leaf_brushes.len() as i32)?;
            walked += (surface_count + brush_count) as usize;
            if walked > walk_budget {
                return Err(fail(0, "IBSP44 model node walks overlap excessively"));
            }
            for i in first_surface..first_surface + surface_count {
                surface_ids.insert(int(at2(&leaf_surfaces, i, source)?, 0));
            }
            for i in first_brush..first_brush + brush_count {
                brush_ids.insert(int(at2(&leaf_brushes, i, source)?, 0));
            }
        }
        let model_range = |ids: &std::collections::BTreeSet<i32>,
                           output: &mut Vec<Vec<u8>>,
                           originals: usize,
                           missing: &str|
         -> Result<(i32, i32), BinaryError> {
            for id in ids {
                if *id < 0 || *id as usize >= originals {
                    return Err(fail(0, "invalid IBSP44 model member"));
                }
            }
            let sorted: Vec<i32> = ids.iter().copied().collect();
            let first = sorted.first().copied().unwrap_or(0);
            if sorted.iter().enumerate().all(|(index, id)| *id == first + index as i32) {
                return Ok((first, sorted.len() as i32));
            }
            let start = output.len();
            for id in &sorted {
                match output.get(*id as usize) {
                    Some(record) => output.push(record.clone()),
                    None => return Err(fail(0, missing)),
                }
            }
            Ok((start as i32, sorted.len() as i32))
        };
        let (first_surface, surface_count) = model_range(&surface_ids, &mut surface_records, surfaces.len(), "missing IBSP44 model member")?;
        let (first_brush, brush_count) = model_range(&brush_ids, &mut brush_records, brushes.len(), "missing IBSP44 model member")?;
        let mut writer = Writer::with_capacity(40);
        writer.bytes(bytes_at(model, 0, 24));
        writer.i32(first_surface);
        writer.i32(surface_count);
        writer.i32(first_brush);
        writer.i32(brush_count);
        model_records.push(writer.finish());
    }
    let join = |parts: &[Vec<u8>]| -> Vec<u8> {
        let total: usize = parts.iter().map(Vec::len).sum();
        let mut writer = Writer::with_capacity(total);
        for part in parts {
            writer.bytes(part);
        }
        writer.finish()
    };
    let mut index_writer = Writer::with_capacity(indices.len() * 4);
    for index in &indices {
        index_writer.i32(*index);
    }
    let converted_fogs: Vec<Vec<u8>> = fogs
        .iter()
        .map(|fog| {
            let mut writer = Writer::with_capacity(72);
            writer.bytes(bytes_at(fog, 0, 68));
            writer.i32(-1);
            writer.finish()
        })
        .collect();
    let plane_records: Vec<Vec<u8>> = planes.iter().map(|plane| bytes_at(plane, 0, 16).to_vec()).collect();
    let output: Vec<Vec<u8>> = vec![
        section(0).to_vec(),
        join(&shader_records),
        join(&plane_records),
        section(2).to_vec(),
        section(3).to_vec(),
        section(4).to_vec(),
        section(5).to_vec(),
        join(&model_records),
        join(&brush_records),
        join(&side_records),
        section(11).to_vec(),
        index_writer.finish(),
        join(&converted_fogs),
        join(&surface_records),
        section(9).to_vec(),
        Vec::new(),
        section(10).to_vec(),
    ];
    let total: usize = output.iter().map(Vec::len).sum();
    let mut writer = Writer::with_capacity(144 + total);
    writer.u32(0x5053_4249);
    writer.i32(46);
    let mut offset: i32 = 144;
    for part in &output {
        writer.i32(offset);
        writer.i32(part.len() as i32);
        offset += part.len() as i32;
    }
    for part in &output {
        writer.bytes(part);
    }
    Ok(writer.finish())
}

#[cfg(test)]
mod q3_bsp_tests {
    use super::*;

    fn header_with_lumps(lumps: &[(u32, u32); 17]) -> Vec<u8> {
        let mut data = vec![0u8; HEADER_SIZE];
        data[0..4].copy_from_slice(&0x5053_4249u32.to_le_bytes());
        data[4..8].copy_from_slice(&46i32.to_le_bytes());
        for (index, (offset, length)) in lumps.iter().enumerate() {
            data[8 + index * 8..12 + index * 8].copy_from_slice(&offset.to_le_bytes());
            data[12 + index * 8..16 + index * 8].copy_from_slice(&length.to_le_bytes());
        }
        data
    }

    #[test]
    fn empty_map_parses() {
        let data = header_with_lumps(&[(0, 0); 17]);
        let map = parse_q3_bsp_v46(&data, "empty.bsp").unwrap();
        assert!(map.shaders.is_empty());
        assert!(map.planes.is_empty());
        assert!(map.planes.is_empty());
        assert!(map.visibility.is_none());
    }

    #[test]
    fn rejects_bad_magic() {
        let mut data = header_with_lumps(&[(0, 0); 17]);
        data[0] = 0x41;
        assert!(parse_q3_bsp_v46(&data, "bad.bsp").is_err());
    }

    #[test]
    fn rejects_bad_version() {
        let mut data = header_with_lumps(&[(0, 0); 17]);
        data[4..8].copy_from_slice(&44i32.to_le_bytes());
        assert!(parse_q3_bsp_v46(&data, "bad.bsp").is_err());
    }

    #[test]
    fn normalize_passes_v46_through() {
        let data = header_with_lumps(&[(0, 0); 17]);
        assert_eq!(normalize_q3_bsp(&data, "x.bsp").unwrap(), data);
    }

    #[test]
    fn adapt_minimal_map() {
        let map = BspMap {
            entities: "{}".to_string(),
            entity_records: vec![Vec::new()],
            shaders: vec![BspShader {
                name: "textures/test".to_string(),
                surface_flags: 0,
                content_flags: 1,
            }],
            planes: vec![BspPlane {
                normal: Vec3 { x: 1.0, y: 0.0, z: 0.0 },
                distance: 64.0,
            }],
            nodes: vec![BspNode {
                plane: 0,
                children: [0, -1],
                bounds: Bounds {
                    min: Vec3 { x: -64.0, y: 0.0, z: 0.0 },
                    max: Vec3 { x: 64.0, y: 1.0, z: 1.0 },
                },
            }],
            leaves: vec![BspLeaf {
                cluster: 1,
                area: 1,
                bounds: Bounds::default(),
                first_surface: 0,
                surface_count: 1,
                first_brush: 0,
                brush_count: 1,
            }],
            leaf_surfaces: vec![0],
            leaf_brushes: vec![0],
            models: vec![BspModel {
                bounds: Bounds::default(),
                first_surface: 0,
                surface_count: 0,
                first_brush: 0,
                brush_count: 0,
            }],
            brushes: vec![BspBrush { first_side: 0, side_count: 1, shader: 0 }],
            brush_sides: vec![BspBrushSide { plane: 0, shader: 0 }],
            vertices: vec![BspVertex {
                position: Vec3::default(),
                tex_coord: Vec2::default(),
                lightmap_coord: Vec2::default(),
                normal: Vec3::default(),
                color: Vec4::default(),
            }],
            indices: vec![0, 1, 2],
            fogs: Vec::new(),
            surfaces: vec![BspSurface {
                shader: 0,
                fog: -1,
                kind: SurfaceType::Triangles,
                first_vertex: 0,
                vertex_count: 3,
                first_index: 0,
                index_count: 3,
                lightmap: 0,
                lightmap_x: 0,
                lightmap_y: 0,
                lightmap_width: 0,
                lightmap_height: 0,
                lightmap_origin: Vec3::default(),
                lightmap_vectors: std::array::from_fn(|_| Vec3::default()),
                patch_width: 0,
                patch_height: 0,
            }],
            lightmaps: Vec::new(),
            light_grid: Vec::new(),
            visibility: None,
        };
        let geometry = adapt_q3_bsp(&map);
        assert_eq!(geometry.planes[0].plane_type, 0);
        assert_eq!(geometry.planes[0].signbits, 0);
        assert!(matches!(
            geometry.nodes[0].children[1],
            quake_contracts::scene::BspChild::Leaf { index: 0 }
        ));
        assert_eq!(geometry.leaves[0].surfaces, (0, 1));
        assert_eq!(
            geometry.surfaces[0].kind,
            quake_contracts::scene::Q3BspSurfaceKind::Triangles
        );
        assert_eq!(geometry.vertices[0].position, quake_contracts::math::Vec3 { x: 0.0, y: 0.0, z: 0.0 });
    }

    #[test]
    fn adapt_full_carries_fogs_lightmaps_lightgrid() {
        let map = BspMap {
            entities: "{}".to_string(),
            entity_records: Vec::new(),
            shaders: vec![BspShader {
                name: "textures/test".to_string(),
                surface_flags: 0,
                content_flags: 1,
            }],
            planes: Vec::new(),
            nodes: Vec::new(),
            leaves: Vec::new(),
            leaf_surfaces: Vec::new(),
            leaf_brushes: Vec::new(),
            models: Vec::new(),
            brushes: Vec::new(),
            brush_sides: Vec::new(),
            vertices: vec![BspVertex {
                position: Vec3 { x: 1.0, y: 2.0, z: 3.0 },
                tex_coord: Vec2 { x: 0.5, y: 0.25 },
                lightmap_coord: Vec2 { x: 0.1, y: 0.2 },
                normal: Vec3 { x: 0.0, y: 0.0, z: 1.0 },
                color: Vec4 { x: 1.0, y: 1.0, z: 1.0, w: 1.0 },
            }],
            indices: Vec::new(),
            fogs: vec![BspFog { shader: "fog".to_string(), brush: 0, visible_side: 0 }],
            surfaces: vec![BspSurface {
                shader: 0,
                fog: 0,
                kind: SurfaceType::Planar,
                first_vertex: 0,
                vertex_count: 1,
                first_index: 0,
                index_count: 0,
                lightmap: 0,
                lightmap_x: 2,
                lightmap_y: 3,
                lightmap_width: 16,
                lightmap_height: 16,
                lightmap_origin: Vec3 { x: 1.0, y: 2.0, z: 3.0 },
                lightmap_vectors: [
                    Vec3 { x: 1.0, y: 0.0, z: 0.0 },
                    Vec3 { x: 0.0, y: 1.0, z: 0.0 },
                    Vec3 { x: 0.0, y: 0.0, z: 1.0 },
                ],
                patch_width: 0,
                patch_height: 0,
            }],
            lightmaps: vec![vec![7u8; 12]],
            light_grid: vec![BspLightGridPoint {
                ambient: Vec3 { x: 10.0, y: 20.0, z: 30.0 },
                directed: Vec3 { x: 1.0, y: 2.0, z: 3.0 },
                lat_long: Vec2 { x: 0.5, y: 0.25 },
            }],
            visibility: None,
        };
        let full = adapt_q3_bsp_full(&map);
        assert_eq!(full.fogs.len(), 1);
        assert_eq!(full.fogs[0].shader, "fog");
        assert_eq!(full.lightmaps.len(), 1);
        assert_eq!(full.lightmaps[0].len(), 12);
        assert_eq!(full.light_grid.len(), 1);
        assert_eq!(full.light_grid[0].ambient.x, 10.0);
        assert_eq!(full.light_grid[0].lat_long.x, 0.5);
        assert_eq!(full.surfaces[0].lightmap.image, 0);
        assert_eq!(full.surfaces[0].lightmap.x, 2);
        assert_eq!(full.surfaces[0].vertices, quake_contracts::scene::IndexRange { first: 0, count: 1 });
        assert_eq!(full.vertices[0].tex_coord.x, 0.5);
        assert_eq!(full.vertices[0].normal.z, 1.0);
        assert_eq!(full.vertices[0].color.w, 1.0);
    }

    fn map_with_entities(entities: &[u8]) -> Vec<u8> {
        let mut lumps = [(0u32, 0u32); 17];
        let offset = HEADER_SIZE as u32;
        let length = entities.len() as u32;
        lumps[0] = (offset, length);
        let mut data = header_with_lumps(&lumps);
        data.extend_from_slice(entities);
        data
    }

    #[test]
    fn parse_populates_entity_records() {
        let entities = b"{ \"classname\" \"worldspawn\" \"gridsize\" \"64 64 128\" }";
        let map = parse_q3_bsp_v46(&map_with_entities(entities), "q3.bsp").unwrap();
        assert_eq!(map.entities, "{ \"classname\" \"worldspawn\" \"gridsize\" \"64 64 128\" }");
        assert_eq!(map.entity_records.len(), 1);
        assert_eq!(
            map.entity_records[0],
            vec![
                ("classname".to_string(), "worldspawn".to_string()),
                ("gridsize".to_string(), "64 64 128".to_string()),
            ]
        );
        // Empty lump parses to no records.
        let empty = parse_q3_bsp_v46(&map_with_entities(&[]), "q3.bsp").unwrap();
        assert!(empty.entity_records.is_empty());
    }

    #[test]
    fn parse_rejects_bad_entities_and_lumps() {
        // Missing closing brace.
        assert!(parse_q3_bsp_v46(&map_with_entities(b"{ \"a\" \"b\""), "q3.bsp").is_err());
        // Token outside braces.
        assert!(parse_q3_bsp_v46(&map_with_entities(b"not-brace"), "q3.bsp").is_err());
        // Value missing on same line.
        assert!(parse_q3_bsp_v46(&map_with_entities(b"{ key }"), "q3.bsp").is_err());
        // Lump length not a record multiple (shaders stride 72).
        let mut lumps = [(0u32, 0u32); 17];
        lumps[1] = (HEADER_SIZE as u32, 10);
        let mut data = header_with_lumps(&lumps);
        data.extend_from_slice(&vec![0u8; 10]);
        assert!(parse_q3_bsp_v46(&data, "q3.bsp").is_err());
    }

    #[test]
    fn parse_rejects_int_min_node_child_without_panic() {
        // One plane and one node with an INT_MIN child: the target magnitude
        // exceeds the leaf count and must error, not panic on negation.
        let mut lumps = [(0u32, 0u32); 17];
        lumps[2] = (HEADER_SIZE as u32, 16);
        lumps[3] = ((HEADER_SIZE + 16) as u32, 36);
        let mut data = header_with_lumps(&lumps);
        let mut plane = Vec::new();
        plane.extend_from_slice(&1.0f32.to_le_bytes());
        plane.extend_from_slice(&0.0f32.to_le_bytes());
        plane.extend_from_slice(&0.0f32.to_le_bytes());
        plane.extend_from_slice(&0.0f32.to_le_bytes());
        data.extend_from_slice(&plane);
        let mut node = Vec::new();
        node.extend_from_slice(&0i32.to_le_bytes());
        node.extend_from_slice(&i32::MIN.to_le_bytes());
        node.extend_from_slice(&0i32.to_le_bytes());
        node.extend_from_slice(&[0u8; 24]);
        data.extend_from_slice(&node);
        assert!(parse_q3_bsp_v46(&data, "q3.bsp").is_err());
    }
}

