// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 BSP queries.
//! Port of `src/formats/q1-map/queries.ts`
//! (`decompressQ1Pvs`, `q1LeafPvs`, `findQ1Leaf`,
//! `q1FaceVertices`, `q1FaceAtContact`): Quake model traversal
//! and visibility RLE, adapted from id Software `model.c`.
//! Copyright (C) 1996 Id Software, Inc. GPL-2.0-or-later.

use quake_contracts::math::Vec3;
use quake_contracts::scene::{BspChild, Q1WorldGeometry};

fn dot(a: Vec3, b: Vec3) -> f32 {
    a.x * b.x + a.y * b.y + a.z * b.z
}

/// Quake PVS RLE decompression.
pub fn decompress_q1_pvs(
    data: &[u8],
    offset: Option<usize>,
    visible_leaves: usize,
) -> Result<Vec<u8>, String> {
    let mut output = vec![0u8; visible_leaves.div_ceil(8)];
    let Some(offset) = offset else {
        return Ok(vec![255u8; output.len()]);
    };
    let slice = data
        .get(offset..)
        .ok_or(format!("Quake PVS offset {offset} out of range"))?;
    let mut position = 0;
    let mut cursor = 0;
    while position < output.len() {
        let value = *slice
            .get(cursor)
            .ok_or("Quake PVS truncated run".to_string())?;
        cursor += 1;
        if value != 0 {
            output[position] = value;
            position += 1;
            continue;
        }
        let count = *slice
            .get(cursor)
            .ok_or("Quake PVS truncated run".to_string())? as usize;
        cursor += 1;
        if count == 0 || count > output.len() - position {
            return Err(format!("Quake PVS invalid zero run {count}"));
        }
        position += count;
    }
    output[position..].fill(0);
    Ok(output)
}

/// PVS bit zero denotes leaf one. The shared solid leaf zero
/// sees every leaf.
pub fn q1_leaf_pvs(map: &Q1WorldGeometry, leaf_index: usize) -> Result<Vec<u8>, String> {
    if leaf_index >= map.leaves.len() {
        return Err(format!("Quake PVS leaf {leaf_index} out of range"));
    }
    let leaf = &map.leaves[leaf_index];
    let world = map.models.first();
    let count = world
        .map(|world| world.visible_leaves.max(0) as usize)
        .unwrap_or_else(|| map.leaves.len().saturating_sub(1));
    let offset = if leaf_index == 0 {
        None
    } else {
        leaf.visibility_offset.map(|value| value as usize)
    };
    decompress_q1_pvs(&map.visibility, offset, count)
}

/// Finds the leaf containing `point` in model `model_index`.
pub fn find_q1_leaf(
    map: &Q1WorldGeometry,
    point: Vec3,
    model_index: usize,
) -> Result<usize, String> {
    if model_index >= map.models.len() {
        return Err(format!("Quake model {model_index} out of range"));
    }
    let model = &map.models[model_index];
    let root = model.headnodes.first().copied().unwrap_or(-1);
    let mut next = root;
    for _ in 0..=map.nodes.len() {
        if next < 0 {
            let leaf = (-1 - next) as usize;
            if leaf >= map.leaves.len() {
                return Err(format!("Quake leaf {leaf} out of range"));
            }
            return Ok(leaf);
        }
        let node = map
            .nodes
            .get(next as usize)
            .ok_or(format!("Missing Quake node {next}"))?;
        let plane = map
            .planes
            .get(node.plane as usize)
            .ok_or(format!("Missing Quake plane {}", node.plane))?;
        let distance = dot(point, plane.plane.normal) - plane.plane.distance;
        let child = node.children[if distance > 0.0 { 0 } else { 1 }];
        match child {
            BspChild::Leaf { index } => return Ok(index as usize),
            BspChild::Node { index } => next = index as i32,
        }
    }
    Err("Cycle in Quake BSP nodes".to_string())
}

/// Ordered vertices of one face.
pub fn q1_face_vertices(map: &Q1WorldGeometry, face_index: usize) -> Result<Vec<Vec3>, String> {
    if face_index >= map.faces.len() {
        return Err(format!("Quake face {face_index} out of range"));
    }
    let face = &map.faces[face_index];
    let mut vertices = Vec::new();
    for i in 0..face.edges.1 {
        let edge_index = map
            .surface_edges
            .get((face.edges.0 + i) as usize)
            .copied()
            .ok_or("Missing Quake surface edge".to_string())?;
        let edge = map
            .edges
            .get(edge_index.unsigned_abs() as usize)
            .ok_or("Missing Quake edge".to_string())?;
        let vertex = map
            .vertices
            .get(if edge_index >= 0 {
                edge.0 as usize
            } else {
                edge.1 as usize
            })
            .copied()
            .ok_or("Missing Quake vertex".to_string())?;
        vertices.push(vertex);
    }
    Ok(vertices)
}

/// Identify an authored face at an existing hull-zero contact,
/// without retracing.
pub fn q1_face_at_contact(
    map: &Q1WorldGeometry,
    candidates: &[usize],
    point: Vec3,
    plane: quake_contracts::math::Plane,
) -> Result<Option<usize>, String> {
    let normal = plane.normal;
    let distance = (dot(point, normal) - plane.distance) / dot(normal, normal);
    let projected = Vec3 {
        x: point.x - normal.x * distance,
        y: point.y - normal.y * distance,
        z: point.z - normal.z * distance,
    };
    for face_index in candidates {
        let vertices = q1_face_vertices(map, *face_index)?;
        let mut positive = false;
        let mut negative = false;
        for i in 0..vertices.len() {
            let a = vertices[i];
            let b = vertices[(i + 1) % vertices.len()];
            let edge = Vec3 {
                x: b.x - a.x,
                y: b.y - a.y,
                z: b.z - a.z,
            };
            let offset = Vec3 {
                x: projected.x - a.x,
                y: projected.y - a.y,
                z: projected.z - a.z,
            };
            let side = (edge.y * offset.z - edge.z * offset.y) * normal.x
                + (edge.z * offset.x - edge.x * offset.z) * normal.y
                + (edge.x * offset.y - edge.y * offset.x) * normal.z;
            positive |= side > 0.0;
            negative |= side < 0.0;
            if positive && negative {
                break;
            }
        }
        if vertices.len() >= 3 && !(positive && negative) {
            return Ok(Some(*face_index));
        }
    }
    Ok(None)
}
