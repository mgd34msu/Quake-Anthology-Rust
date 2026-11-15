// SPDX-License-Identifier: GPL-2.0-or-later
//! Source ladder-only geometry compaction. Port of
//! `bots/navigation/aas-optimize.ts`.
//!
//! Source arrays and routing metadata remain immutable.

use std::collections::HashMap;

use quake_contracts::math::Vec3;

use super::aas::{AasArea, AasAsset, AasFace, AasReach};
use super::at;

/// Source ladder-only geometry compaction; source arrays and
/// routing metadata remain immutable.
pub fn optimize_aas(asset: &AasAsset) -> AasAsset {
    let mut vertices: Vec<Vec3> = Vec::new();
    let mut edges: Vec<[i32; 2]> = vec![[0, 0]];
    let mut faces: Vec<AasFace> = vec![AasFace {
        plane: 0,
        flags: 0,
        edge_count: 0,
        first_edge: 0,
        front_area: 0,
        back_area: 0,
    }];
    let mut edge_indexes: Vec<i32> = Vec::new();
    let mut face_indexes: Vec<i32> = Vec::new();
    let mut vertex_map: HashMap<i32, i32> = HashMap::new();
    let mut edge_map: HashMap<i32, i32> = HashMap::new();
    let mut face_map: HashMap<i32, i32> = HashMap::new();

    fn vertex(
        asset: &AasAsset,
        vertices: &mut Vec<Vec3>,
        map: &mut HashMap<i32, i32>,
        number: i32,
    ) -> i32 {
        let mapped = map.get(&number).copied().unwrap_or(0);
        // Preserve source zero sentinel behavior, including
        // duplication of output vertex zero.
        if mapped != 0 {
            return mapped;
        }
        let result = vertices.len() as i32;
        vertices.push(*at(&asset.vertices, number as usize).expect("vertex"));
        map.insert(number, result);
        result
    }

    fn edge(
        asset: &AasAsset,
        edges: &mut Vec<[i32; 2]>,
        vertices: &mut Vec<Vec3>,
        vertex_map: &mut HashMap<i32, i32>,
        edge_map: &mut HashMap<i32, i32>,
        number: i32,
    ) -> i32 {
        let source = *at(&asset.edges, number.abs() as usize).expect("edge");
        let result = match edge_map.get(&(number.abs())) {
            Some(result) => *result,
            None => {
                let result = edges.len() as i32;
                let mapped = [
                    vertex(asset, vertices, vertex_map, source[0]),
                    vertex(asset, vertices, vertex_map, source[1]),
                ];
                edges.push(mapped);
                edge_map.insert(number.abs(), result);
                result
            }
        };
        if number > 0 {
            result
        } else {
            -result
        }
    }

    fn face(
        asset: &AasAsset,
        faces: &mut Vec<AasFace>,
        edges: &mut Vec<[i32; 2]>,
        vertices: &mut Vec<Vec3>,
        vertex_map: &mut HashMap<i32, i32>,
        edge_map: &mut HashMap<i32, i32>,
        face_map: &mut HashMap<i32, i32>,
        edge_indexes: &mut Vec<i32>,
        number: i32,
    ) -> i32 {
        let source = *at(&asset.faces, number.abs() as usize).expect("face");
        if (source.flags & 2) == 0 {
            return 0;
        }
        let result = match face_map.get(&(number.abs())) {
            Some(result) => *result,
            None => {
                let first_edge = edge_indexes.len() as i32;
                for index in 0..source.edge_count {
                    let mapped = edge(
                        asset,
                        edges,
                        vertices,
                        vertex_map,
                        edge_map,
                        *at(&asset.edge_indexes, (source.first_edge + index) as usize)
                            .expect("edge index"),
                    );
                    edge_indexes.push(mapped);
                }
                let result = faces.len() as i32;
                faces.push(AasFace {
                    edge_count: (edge_indexes.len() as i32) - first_edge,
                    first_edge,
                    ..source
                });
                face_map.insert(number.abs(), result);
                result
            }
        };
        if number > 0 {
            result
        } else {
            -result
        }
    }

    let areas: Vec<AasArea> = asset
        .areas
        .iter()
        .enumerate()
        .map(|(number, area)| {
            if number == 0 {
                return AasArea {
                    number: 0,
                    face_count: 0,
                    first_face: 0,
                    bounds: quake_contracts::math::bounds(
                        quake_contracts::math::vec3(0.0, 0.0, 0.0),
                        quake_contracts::math::vec3(0.0, 0.0, 0.0),
                    ),
                    center: quake_contracts::math::vec3(0.0, 0.0, 0.0),
                };
            }
            let first_face = face_indexes.len() as i32;
            for index in 0..area.face_count {
                let mapped = face(
                    asset,
                    &mut faces,
                    &mut edges,
                    &mut vertices,
                    &mut vertex_map,
                    &mut edge_map,
                    &mut face_map,
                    &mut edge_indexes,
                    *at(&asset.face_indexes, (area.first_face + index) as usize)
                        .expect("face index"),
                );
                if mapped != 0 {
                    face_indexes.push(mapped);
                }
            }
            AasArea {
                first_face,
                face_count: (face_indexes.len() as i32) - first_face,
                ..*area
            }
        })
        .collect();
    fn remap(number: i32, map: &HashMap<i32, i32>) -> i32 {
        let signal = if number < 0 { -1 } else { 1 };
        signal * map.get(&(number.abs())).copied().unwrap_or(0)
    }
    let reachability: Vec<AasReach> = asset
        .reachability
        .iter()
        .map(|reach| {
            let travel = reach.travel_type & 0xffffff;
            if travel == 11 || travel == 18 || travel == 19 {
                return *reach;
            }
            AasReach {
                face: remap(reach.face, &face_map),
                edge: remap(reach.edge, &edge_map),
                ..*reach
            }
        })
        .collect();
    let mut out = asset.clone();
    out.lumps = Vec::new();
    out.vertices = vertices;
    out.edges = edges;
    out.edge_indexes = edge_indexes;
    out.faces = faces;
    out.face_indexes = face_indexes;
    out.areas = areas;
    out.reachability = reachability;
    out
}

#[cfg(test)]
mod tests;
