// SPDX-License-Identifier: GPL-2.0-or-later
//! AAS v4/v5 asset records, BSP point/area queries, and client
//! bbox traces.
//! Port of `bots/navigation/aas.ts`.
//!
//! AAS v4/v5 records and BSP sampling from id Software's
//! aasfile.h, be_aas_file.c, be_aas_sample.c.
//! Copyright (C) 1999-2005 Id Software, Inc.

use quake_contracts::math::{bounds, vec3, Bounds, Vec3};
use quake_core::math::{add3, dot3, length3, normalize3, scale3, sub3};
use quake_foundation::reader::{BinaryError, BinaryReader};

/// Parsed AAS asset (BSP area tree + reachability + lumps).
#[derive(Clone, Debug, PartialEq)]
pub struct AasAsset {
    pub source: String,
    pub version: i32,
    pub bsp_checksum: i32,
    pub lumps: Vec<(i32, i32)>,
    pub bboxes: Vec<AasBbox>,
    pub vertices: Vec<Vec3>,
    pub planes: Vec<AasPlane>,
    pub edges: Vec<[i32; 2]>,
    pub edge_indexes: Vec<i32>,
    pub faces: Vec<AasFace>,
    pub face_indexes: Vec<i32>,
    pub areas: Vec<AasArea>,
    pub settings: Vec<AasSetting>,
    pub reachability: Vec<AasReach>,
    pub nodes: Vec<AasNode>,
    pub portals: Vec<AasPortal>,
    pub portal_indexes: Vec<i32>,
    pub clusters: Vec<AasCluster>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AasBbox {
    pub presence: i32,
    pub flags: i32,
    pub bounds: Bounds,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AasPlane {
    pub normal: Vec3,
    pub distance: f32,
    pub plane_type: i32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AasFace {
    pub plane: i32,
    pub flags: i32,
    pub edge_count: i32,
    pub first_edge: i32,
    pub front_area: i32,
    pub back_area: i32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AasArea {
    pub number: i32,
    pub face_count: i32,
    pub first_face: i32,
    pub bounds: Bounds,
    pub center: Vec3,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AasSetting {
    pub contents: i32,
    pub flags: i32,
    pub presence: i32,
    pub cluster: i32,
    pub cluster_area: i32,
    pub reach_count: i32,
    pub first_reach: i32,
}

/// `AasWorld` (`aas-reachability-types.ts`): the parsed AAS asset
/// as a reachability world payload.
pub type AasWorld = AasAsset;

/// `AasAreaSettings` (`aas-reachability-types.ts`): the mutable
/// area-settings record (TS `-readonly [K in keyof ...]`).
pub type AasAreaSettings = AasSetting;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AasReach {
    pub area: i32,
    pub face: i32,
    pub edge: i32,
    pub start: Vec3,
    pub end: Vec3,
    pub travel_type: i32,
    pub travel_time: u16,
    pub padding: u16,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AasNode {
    pub plane: i32,
    pub children: [i32; 2],
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AasPortal {
    pub area: i32,
    pub front_cluster: i32,
    pub back_cluster: i32,
    pub cluster_areas: [i32; 2],
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AasCluster {
    pub area_count: i32,
    pub reachability_area_count: i32,
    pub portal_count: i32,
    pub first_portal: i32,
}

fn vector(r: &mut BinaryReader) -> Result<Vec3, BinaryError> {
    Ok(vec3(r.finite_f32()?, r.finite_f32()?, r.finite_f32()?))
}

fn bounds_of(r: &mut BinaryReader) -> Result<Bounds, BinaryError> {
    let min = vector(r)?;
    let max = vector(r)?;
    Ok(bounds(min, max))
}

fn pair(r: &mut BinaryReader) -> Result<[i32; 2], BinaryError> {
    Ok([r.i32()?, r.i32()?])
}

fn index(value: i32, count: i32, name: &str) -> Result<(), String> {
    if value < 0 || value >= count {
        return Err(format!("AAS {} index {} exceeds {}", name, value, count));
    }
    Ok(())
}

fn range(first: i32, count: i32, length: i32, name: &str) -> Result<(), String> {
    if first < 0 || count < 0 || first > length - count {
        return Err(format!(
            "AAS {} range {}+{} exceeds {}",
            name, first, count, length
        ));
    }
    Ok(())
}

/// Parses an AAS v4/v5 blob. `expected_bsp_checksum` mirrors the TS
/// `expectedBspChecksum | 0` gate.
pub fn parse_aas(
    bytes: &[u8],
    source: &str,
    expected_bsp_checksum: Option<i32>,
) -> Result<AasAsset, String> {
    let mut r = BinaryReader::with_source(bytes, source);
    if r.u32().map_err(|e| e.to_string())? != 0x5341_4145 {
        return Err(BinaryError::new(source, 0, "expected EAAS magic").to_string());
    }
    let version = r.i32().map_err(|e| e.to_string())?;
    if version != 4 && version != 5 {
        return Err(match version {
            _ => BinaryError::new(source, 4, format!("unsupported AAS version {}", version))
                .to_string(),
        });
    }
    let mut decoded = r.bytes(116).map_err(|e| e.to_string())?.to_vec();
    if version == 5 {
        for (offset, byte) in decoded.iter_mut().enumerate() {
            *byte ^= ((offset * 119) & 255) as u8;
        }
    }
    let header_source = format!("{}:header", source);
    let mut header = BinaryReader::with_source(&decoded, &header_source);
    let bsp_checksum = header.i32().map_err(|e| e.to_string())?;
    if let Some(expected) = expected_bsp_checksum {
        if bsp_checksum != expected {
            return Err(
                BinaryError::new(source, 8, "AAS belongs to a different BSP checksum").to_string(),
            );
        }
    }
    let mut lumps: Vec<(i32, i32)> = Vec::with_capacity(14);
    for lump in 0..14 {
        let offset = header.i32().map_err(|e| e.to_string())?;
        let length = header.i32().map_err(|e| e.to_string())?;
        if length < 0 || (length > 0 && (offset < 124 || offset > bytes.len() as i32 - length)) {
            return Err(
                BinaryError::new(source, 12 + lump * 8, "invalid AAS lump range").to_string(),
            );
        }
        lumps.push((offset, length));
    }
    fn read<T, F: FnMut(&mut BinaryReader) -> Result<T, BinaryError>>(
        r: &BinaryReader,
        lumps: &[(i32, i32)],
        lump: usize,
        stride: usize,
        mut record: F,
    ) -> Result<Vec<T>, String> {
        let (offset, length) = lumps[lump];
        if length == 0 {
            return Ok(Vec::new());
        }
        let mut data = r
            .records(offset as usize, length as usize, stride)
            .map_err(|e| e.to_string())?;
        let mut values = Vec::new();
        while data.remaining() > 0 {
            values.push(record(&mut data).map_err(|e| e.to_string())?);
        }
        Ok(values)
    }
    let bboxes = read(&r, &lumps, 0, 32, |data| {
        Ok(AasBbox {
            presence: data.i32()?,
            flags: data.i32()?,
            bounds: bounds_of(data)?,
        })
    })?;
    let vertices = read(&r, &lumps, 1, 12, vector)?;
    let planes = read(&r, &lumps, 2, 20, |data| {
        Ok(AasPlane {
            normal: vector(data)?,
            distance: data.finite_f32()?,
            plane_type: data.i32()?,
        })
    })?;
    let edges = read(&r, &lumps, 3, 8, |data| Ok(pair(data)?))?;
    let edge_indexes = read(&r, &lumps, 4, 4, |data| data.i32())?;
    let faces = read(&r, &lumps, 5, 24, |data| {
        Ok(AasFace {
            plane: data.i32()?,
            flags: data.i32()?,
            edge_count: data.i32()?,
            first_edge: data.i32()?,
            front_area: data.i32()?,
            back_area: data.i32()?,
        })
    })?;
    let face_indexes = read(&r, &lumps, 6, 4, |data| data.i32())?;
    let areas = read(&r, &lumps, 7, 48, |data| {
        Ok(AasArea {
            number: data.i32()?,
            face_count: data.i32()?,
            first_face: data.i32()?,
            bounds: bounds_of(data)?,
            center: vector(data)?,
        })
    })?;
    let settings = read(&r, &lumps, 8, 28, |data| {
        Ok(AasSetting {
            contents: data.i32()?,
            flags: data.i32()?,
            presence: data.i32()?,
            cluster: data.i32()?,
            cluster_area: data.i32()?,
            reach_count: data.i32()?,
            first_reach: data.i32()?,
        })
    })?;
    let reachability = read(&r, &lumps, 9, 44, |data| {
        Ok(AasReach {
            area: data.i32()?,
            face: data.i32()?,
            edge: data.i32()?,
            start: vector(data)?,
            end: vector(data)?,
            travel_type: data.i32()?,
            travel_time: data.u16()?,
            padding: data.u16()?,
        })
    })?;
    let nodes = read(&r, &lumps, 10, 12, |data| {
        Ok(AasNode {
            plane: data.i32()?,
            children: pair(data)?,
        })
    })?;
    let portals = read(&r, &lumps, 11, 20, |data| {
        Ok(AasPortal {
            area: data.i32()?,
            front_cluster: data.i32()?,
            back_cluster: data.i32()?,
            cluster_areas: pair(data)?,
        })
    })?;
    let portal_indexes = read(&r, &lumps, 12, 4, |data| data.i32())?;
    let clusters = read(&r, &lumps, 13, 16, |data| {
        Ok(AasCluster {
            area_count: data.i32()?,
            reachability_area_count: data.i32()?,
            portal_count: data.i32()?,
            first_portal: data.i32()?,
        })
    })?;
    if areas.len() != settings.len() {
        return Err(BinaryError::new(source, 0, "AAS area/settings counts differ").to_string());
    }
    // AAS_OptimizeAlloc reserves a cleared edge zero even when all vertices are pruned.
    for (number, edge) in edges.iter().enumerate() {
        if number == 0 && edge[0] == 0 && edge[1] == 0 {
            continue;
        }
        for vertex in edge {
            index(*vertex, vertices.len() as i32, "vertex")?;
        }
    }
    for edge in &edge_indexes {
        index(edge.abs(), edges.len() as i32, "edge")?;
    }
    for face in &faces {
        index(face.plane, planes.len() as i32, "face plane")?;
        range(
            face.first_edge,
            face.edge_count,
            edge_indexes.len() as i32,
            "face edges",
        )?;
        index(face.front_area, areas.len() as i32, "front area")?;
        index(face.back_area, areas.len() as i32, "back area")?;
    }
    for face in &face_indexes {
        index(face.abs(), faces.len() as i32, "face")?;
    }
    for (number, area) in areas.iter().enumerate() {
        if number as i32 != area.number {
            return Err(
                BinaryError::new(source, 0, "AAS area ordinal differs from stored number")
                    .to_string(),
            );
        }
        range(
            area.first_face,
            area.face_count,
            face_indexes.len() as i32,
            "area faces",
        )?;
    }
    for setting in &settings {
        range(
            setting.first_reach,
            setting.reach_count,
            reachability.len() as i32,
            "reachability",
        )?;
    }
    for reach in &reachability {
        index(reach.area, areas.len() as i32, "reachable area")?;
    }
    if nodes.len() < 2 {
        return Err(BinaryError::new(source, 0, "AAS has no BSP root node").to_string());
    }
    // A tree gives each node one parent and never re-enters the root; a DAG would make area queries exponential.
    let mut parented = vec![0u8; nodes.len()];
    for (number, node) in nodes.iter().enumerate() {
        if number == 0 {
            continue;
        }
        index(node.plane, planes.len() as i32, "node plane")?;
        for child in node.children {
            index(
                child.abs(),
                if child > 0 {
                    nodes.len() as i32
                } else {
                    areas.len() as i32
                },
                "node child",
            )?;
            if child <= 0 {
                continue;
            }
            if child == 1 || parented[child as usize] == 1 {
                return Err(
                    BinaryError::new(source, 0, "AAS BSP node has more than one parent")
                        .to_string(),
                );
            }
            parented[child as usize] = 1;
        }
    }
    let mut claimed = vec![0u8; reachability.len()];
    for setting in &settings {
        for reach in setting.first_reach..setting.first_reach + setting.reach_count {
            let reach = reach as usize;
            if claimed[reach] == 1 {
                return Err(
                    BinaryError::new(source, 0, "AAS area reachability ranges overlap").to_string(),
                );
            }
            claimed[reach] = 1;
        }
    }
    for (number, setting) in settings.iter().enumerate() {
        if number == 0 {
            continue;
        }
        if setting.cluster > 0 {
            index(setting.cluster, clusters.len() as i32, "area cluster")?;
            if setting.cluster_area < 0 {
                return Err(BinaryError::new(source, 0, "AAS cluster area is negative").to_string());
            }
        } else if setting.cluster < 0 {
            index(-setting.cluster, portals.len() as i32, "area portal")?;
        }
    }
    for portal in &portals {
        if portal.cluster_areas[0] < 0 || portal.cluster_areas[1] < 0 {
            return Err(
                BinaryError::new(source, 0, "AAS portal cluster area is negative").to_string(),
            );
        }
        index(portal.area, areas.len() as i32, "portal area")?;
        index(portal.front_cluster, clusters.len() as i32, "front cluster")?;
        index(portal.back_cluster, clusters.len() as i32, "back cluster")?;
    }
    for portal in &portal_indexes {
        index(*portal, portals.len() as i32, "portal")?;
    }
    for cluster in &clusters {
        range(
            cluster.first_portal,
            cluster.portal_count,
            portal_indexes.len() as i32,
            "cluster portals",
        )?;
    }
    Ok(AasAsset {
        source: source.to_string(),
        version,
        bsp_checksum,
        lumps,
        bboxes,
        vertices,
        planes,
        edges,
        edge_indexes,
        faces,
        face_indexes,
        areas,
        settings,
        reachability,
        nodes,
        portals,
        portal_indexes,
        clusters,
    })
}

fn plane_distance(plane: &AasPlane, point: Vec3) -> f32 {
    let t = (point.x * plane.normal.x) + (point.y * plane.normal.y);
    (t + point.z * plane.normal.z) - plane.distance
}

/// Walks the BSP from node 1 to the leaf containing `point`; the
/// return is the (positive) area number.
pub fn aas_point_area(asset: &AasAsset, point: Vec3) -> Result<i32, String> {
    let mut number: i32 = 1;
    for visits in 0.. {
        if visits >= asset.nodes.len() {
            return Err("Cyclic AAS BSP tree".to_string());
        }
        let node = asset.nodes.get(number as usize);
        let plane = node.and_then(|n| asset.planes.get(n.plane as usize));
        let (node, plane) = match (node, plane) {
            (Some(n), Some(p)) => (n, p),
            _ => return Err("Missing AAS BSP node/plane".to_string()),
        };
        number = if plane_distance(plane, point) > 0.0 {
            node.children[0]
        } else {
            node.children[1]
        };
        if number <= 0 {
            return Ok(-number);
        }
    }
    unreachable!("BSP walk only exits via return")
}

/// One area crossed by the segment `start -> end`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AasAreaCrossing {
    pub area: i32,
    pub point: Vec3,
}

/// AAS_TraceAreas: split near side first; solid leaves do not stop area enumeration.
pub fn aas_trace_areas(
    asset: &AasAsset,
    start: Vec3,
    end: Vec3,
    maximum: i64,
) -> Result<Vec<AasAreaCrossing>, String> {
    if maximum < 0 {
        return Err("Invalid AAS area limit".to_string());
    }
    let maximum = maximum as usize;
    struct Frame {
        node: i32,
        start: Vec3,
        end: Vec3,
        depth: usize,
    }
    let mut output: Vec<AasAreaCrossing> = Vec::new();
    let mut stack = vec![Frame {
        node: 1,
        start,
        end,
        depth: 0,
    }];
    while let Some(frame) = stack.pop() {
        if output.len() >= maximum {
            break;
        }
        if frame.node <= 0 {
            if frame.node < 0 {
                output.push(AasAreaCrossing {
                    area: -frame.node,
                    point: frame.start,
                });
            }
            continue;
        }
        if frame.depth >= asset.nodes.len() {
            return Err("Cyclic AAS BSP tree".to_string());
        }
        let node = asset.nodes.get(frame.node as usize);
        let plane = node.and_then(|n| asset.planes.get(n.plane as usize));
        let (node, plane) = match (node, plane) {
            (Some(n), Some(p)) => (n, p),
            _ => return Err("Missing AAS BSP node/plane".to_string()),
        };
        let front = plane_distance(plane, frame.start);
        let back = plane_distance(plane, frame.end);
        let depth = frame.depth + 1;
        if front > 0.0 && back > 0.0 {
            stack.push(Frame {
                node: node.children[0],
                start: frame.start,
                end: frame.end,
                depth,
            });
            continue;
        }
        if front <= 0.0 && back <= 0.0 {
            stack.push(Frame {
                node: node.children[1],
                start: frame.start,
                end: frame.end,
                depth,
            });
            continue;
        }
        let fraction = (front / (front - back)).clamp(0.0, 1.0);
        let interpolate = |a: f32, b: f32| a + (b - a) * fraction;
        let middle = vec3(
            interpolate(frame.start.x, frame.end.x),
            interpolate(frame.start.y, frame.end.y),
            interpolate(frame.start.z, frame.end.z),
        );
        let (near, far) = if front < 0.0 {
            (node.children[1], node.children[0])
        } else {
            (node.children[0], node.children[1])
        };
        stack.push(Frame {
            node: far,
            start: middle,
            end: frame.end,
            depth,
        });
        stack.push(Frame {
            node: near,
            start: frame.start,
            end: middle,
            depth,
        });
    }
    Ok(output)
}

/// AAS_BBoxAreas uses BSP planes, including oblique area boundaries; each area appears once.
pub fn aas_bbox_areas(
    asset: &AasAsset,
    big_bounds: Bounds,
    maximum: i64,
) -> Result<Vec<i32>, String> {
    if maximum < 0 {
        return Err("Invalid AAS area limit".to_string());
    }
    let maximum = maximum as usize;
    struct Frame {
        node: i32,
        depth: usize,
    }
    let mut found: Vec<i32> = Vec::new();
    let mut stack = vec![Frame { node: 1, depth: 0 }];
    while let Some(frame) = stack.pop() {
        if frame.node <= 0 {
            if frame.node < 0 && !found.contains(&-frame.node) {
                found.push(-frame.node);
            }
            continue;
        }
        if frame.depth >= asset.nodes.len() {
            return Err("Cyclic AAS BSP tree".to_string());
        }
        let node = asset.nodes.get(frame.node as usize);
        let plane = node.and_then(|n| asset.planes.get(n.plane as usize));
        let (node, plane) = match (node, plane) {
            (Some(n), Some(p)) => (n, p),
            _ => return Err("Missing AAS BSP node/plane".to_string()),
        };
        let front = vec3(
            if plane.normal.x < 0.0 {
                big_bounds.min.x
            } else {
                big_bounds.max.x
            },
            if plane.normal.y < 0.0 {
                big_bounds.min.y
            } else {
                big_bounds.max.y
            },
            if plane.normal.z < 0.0 {
                big_bounds.min.z
            } else {
                big_bounds.max.z
            },
        );
        let back = vec3(
            if plane.normal.x < 0.0 {
                big_bounds.max.x
            } else {
                big_bounds.min.x
            },
            if plane.normal.y < 0.0 {
                big_bounds.max.y
            } else {
                big_bounds.min.y
            },
            if plane.normal.z < 0.0 {
                big_bounds.max.z
            } else {
                big_bounds.min.z
            },
        );
        if plane_distance(plane, front) >= 0.0 {
            stack.push(Frame {
                node: node.children[0],
                depth: frame.depth + 1,
            });
        }
        if plane_distance(plane, back) < 0.0 {
            stack.push(Frame {
                node: node.children[1],
                depth: frame.depth + 1,
            });
        }
    }
    found.reverse();
    found.truncate(maximum);
    Ok(found)
}

/// Result of `aasTraceClientBBox`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AasTrace {
    pub start_solid: bool,
    pub fraction: f32,
    pub end: Vec3,
    pub entity_num: i32,
    pub last_area: i32,
    pub area: i32,
    pub plane: i32,
}

fn trace_at<T>(values: &[T], index: i32) -> Result<T, String>
where
    T: Copy,
{
    values
        .get(index as usize)
        .copied()
        .ok_or_else(|| format!("Missing AAS trace record {}", index))
}

fn trace_same(a: Vec3, b: Vec3) -> bool {
    a.x == b.x && a.y == b.y && a.z == b.z
}

fn trace_advance(start: Vec3, amount: f32, direction: Vec3) -> Vec3 {
    add3(start, scale3(direction, amount))
}

struct TracePiece {
    start: Vec3,
    end: Vec3,
    node: i32,
    plane: i32,
}

/// AAS_TraceClientBBox: a walk down the area tree that stops at the
/// first leaf not admitting `presence`. It sees no entities, so a
/// mover linked over the floor does not stop it, unlike a BSP trace.
pub fn aas_trace_client_bbox(
    asset: &AasAsset,
    start: Vec3,
    end: Vec3,
    presence: i32,
    print: &mut dyn FnMut(&str),
) -> Result<AasTrace, String> {
    for point in [start, end] {
        if ![point.x, point.y, point.z].iter().all(|v| v.is_finite()) {
            return Err("Non-finite AAS trace point".to_string());
        }
    }
    let mut stack: Vec<TracePiece> = vec![TracePiece {
        start,
        end,
        node: 1,
        plane: 0,
    }];
    let mut last_area = 0;
    fn push(stack: &mut Vec<TracePiece>, piece: TracePiece, print: &mut dyn FnMut(&str)) -> bool {
        stack.push(piece);
        if stack.len() < 127 {
            return true;
        }
        print("AAS_TraceBoundingBox: stack overflow\n");
        false
    }
    let overflow = |last_area: i32| AasTrace {
        start_solid: false,
        fraction: 0.0,
        end: vec3(0.0, 0.0, 0.0),
        entity_num: 0,
        last_area,
        area: 0,
        plane: 0,
    };
    while let Some(piece) = stack.pop() {
        if piece.node <= 0 {
            if piece.node == 0 || (trace_at(&asset.settings, -piece.node)?.presence & presence) == 0
            {
                let start_solid = trace_same(piece.start, start);
                let direction = if start_solid {
                    vec3(0.0, 0.0, 0.0)
                } else {
                    normalize3(sub3(end, start))
                };
                let fraction = if start_solid {
                    0.0
                } else {
                    length3(sub3(piece.start, start)) / length3(sub3(end, start))
                };
                let hit_end = if start_solid {
                    piece.start
                } else {
                    trace_advance(piece.start, -0.125, direction)
                };
                let plane = if dot3(direction, trace_at(&asset.planes, piece.plane)?.normal) > 0.0 {
                    piece.plane ^ 1
                } else {
                    piece.plane
                };
                return Ok(AasTrace {
                    start_solid,
                    fraction,
                    end: hit_end,
                    entity_num: 0,
                    last_area,
                    area: if piece.node == 0 { 0 } else { -piece.node },
                    plane,
                });
            }
            last_area = -piece.node;
            continue;
        }
        let node = trace_at(&asset.nodes, piece.node)?;
        let plane = trace_at(&asset.planes, node.plane)?;
        let mut front = dot3(piece.start, plane.normal) - plane.distance;
        let back = dot3(piece.end, plane.normal) - plane.distance;
        if front >= 0.0 && back >= 0.0 {
            if !push(
                &mut stack,
                TracePiece {
                    start: piece.start,
                    end: piece.end,
                    node: node.children[0],
                    plane: piece.plane,
                },
                print,
            ) {
                return Ok(overflow(last_area));
            }
        } else if front < 0.0 && back < 0.0 {
            if !push(
                &mut stack,
                TracePiece {
                    start: piece.start,
                    end: piece.end,
                    node: node.children[1],
                    plane: piece.plane,
                },
                print,
            ) {
                return Ok(overflow(last_area));
            }
        } else {
            if front == back {
                front -= 0.001;
            }
            let mut fraction = (front + if front < 0.0 { 0.125 } else { -0.125 }) / (front - back);
            if fraction < 0.0 {
                fraction = 0.001;
            } else if fraction > 1.0 {
                fraction = 0.999;
            }
            let middle = trace_advance(piece.start, fraction, sub3(piece.end, piece.start));
            let side = if front < 0.0 { 1 } else { 0 };
            if !push(
                &mut stack,
                TracePiece {
                    start: middle,
                    end: piece.end,
                    node: node.children[if side == 0 { 1 } else { 0 }],
                    plane: node.plane,
                },
                print,
            ) {
                return Ok(overflow(last_area));
            }
            if !push(
                &mut stack,
                TracePiece {
                    start: piece.start,
                    end: middle,
                    node: node.children[side],
                    plane: piece.plane,
                },
                print,
            ) {
                return Ok(overflow(last_area));
            }
        }
    }
    Ok(AasTrace {
        start_solid: false,
        fraction: 1.0,
        end,
        entity_num: 0,
        last_area,
        area: 0,
        plane: 0,
    })
}

#[cfg(test)]
mod tests;
