// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 PVS/PHS visibility (`formats/q1-map/queries.ts`,
//! `world/collision/q1/index.ts` visibility + clusterVisible).

use quake_contracts::scene::Q1WorldGeometry;
use std::collections::HashMap;

#[path = "pvs_goldens.rs"]
#[allow(dead_code)]
mod pvs_goldens;

/// `decompressQ1Pvs` in `src/formats/q1-map/queries.ts`.
///
/// Returns `None` on corrupt data (invalid zero run / truncated): the
/// caller degrades to "everything visible", as tolerant source ports do.
pub fn decompress_q1_pvs(data: &[u8], offset: Option<i32>, visible_leaves: i32) -> Option<Vec<u8>> {
    if visible_leaves < 0 {
        panic!("Invalid visible leaf count");
    }
    let mut output = vec![0u8; (visible_leaves as usize).div_ceil(8)];
    let Some(offset) = offset else {
        return Some(vec![255; output.len()]);
    };
    if data.is_empty() {
        return Some(vec![255; output.len()]);
    }
    let mut cursor = offset as usize;
    let mut position = 0usize;
    while position < output.len() {
        let value = *data.get(cursor)?;
        cursor += 1;
        if value != 0 {
            output[position] = value;
            position += 1;
            continue;
        }
        let count = *data.get(cursor)?;
        cursor += 1;
        if count == 0 || count as usize > output.len() - position {
            return None;
        }
        position += count as usize;
    }
    Some(output)
}

/// `q1LeafPvs` in `src/formats/q1-map/queries.ts`. PVS bit zero denotes leaf
/// one. The shared solid leaf zero sees every leaf.
pub fn q1_leaf_pvs(geometry: &Q1WorldGeometry, leaf_index: usize) -> Vec<u8> {
    let leaf = geometry
        .leaves
        .get(leaf_index)
        .unwrap_or_else(|| panic!("Missing Quake leaf"));
    let count = geometry
        .models
        .first()
        .map(|model| model.visible_leaves)
        .unwrap_or_else(|| (geometry.leaves.len().saturating_sub(1)) as i32);
    let offset = if leaf_index == 0 {
        None
    } else {
        leaf.visibility_offset
    };
    match decompress_q1_pvs(&geometry.visibility, offset, count) {
        Some(row) => row,
        None => vec![255; (count as usize).div_ceil(8)],
    }
}

/// PVS/PHS row cache (`Q1Collision.visibility` in
/// `src/world/collision/q1/index.ts`).
#[derive(Default)]
pub struct Q1Visibility {
    pvs: HashMap<usize, Vec<u8>>,
    phs: HashMap<usize, Vec<u8>>,
}

impl Q1Visibility {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn row(&mut self, geometry: &Q1WorldGeometry, leaf: usize, phs: bool) -> Vec<u8> {
        let cache = if phs { &self.phs } else { &self.pvs };
        if let Some(row) = cache.get(&leaf) {
            return row.clone();
        }
        let mut row = q1_leaf_pvs(geometry, leaf);
        if phs {
            let source = row.clone();
            for i in 1..geometry.leaves.len() {
                let bit = source.get((i - 1) >> 3).copied().unwrap_or(0) & (1 << ((i - 1) & 7));
                if bit == 0 {
                    continue;
                }
                let visible = self.row(geometry, i, false);
                for (j, slot) in row.iter_mut().enumerate() {
                    *slot |= visible.get(j).copied().unwrap_or(0);
                }
            }
        }
        (if phs { &mut self.phs } else { &mut self.pvs }).insert(leaf, row.clone());
        row
    }

    /// `clusterVisible` in `src/world/collision/q1/index.ts`.
    pub fn cluster_visible(
        &mut self,
        geometry: &Q1WorldGeometry,
        from: i32,
        to: i32,
        phs: bool,
    ) -> bool {
        if to < 0 {
            return false;
        }
        if from < 0 {
            return true;
        }
        let row = self.row(geometry, (from + 1) as usize, phs);
        row.get((to as usize) >> 3).copied().unwrap_or(0) & (1 << (to & 7)) != 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use quake_contracts::math::{vec3, Bounds};
    use quake_contracts::scene::{BspChild, BspNode, BspPlane, Q1Leaf, Q1WorldModel};

    /// Oracle geometry from `/tmp/pvs_golden.ts`: leaf 0 solid, leaves 1..9
    /// empty, visibleLeaves=9, hand-crafted visibility rows (valid, RLE,
    /// corrupt, truncated).
    fn geometry() -> Q1WorldGeometry {
        let leaf = |contents, visibility_offset| Q1Leaf {
            contents,
            visibility_offset,
        };
        Q1WorldGeometry {
            planes: vec![BspPlane {
                plane: quake_contracts::math::Plane {
                    normal: vec3(1.0, 0.0, 0.0),
                    distance: 0.0,
                },
                plane_type: 0,
                signbits: 0,
            }],
            nodes: vec![BspNode {
                plane: 0,
                children: [BspChild::Leaf { index: 0 }, BspChild::Leaf { index: 1 }],
            }],
            leaves: vec![
                leaf(-2, None),
                leaf(-1, Some(0)),
                leaf(-1, Some(3)),
                leaf(-1, Some(5)),
                leaf(-1, Some(7)),
                leaf(-1, None),
                leaf(-1, None),
                leaf(-1, None),
                leaf(-1, None),
                leaf(-1, None),
            ],
            models: vec![Q1WorldModel {
                bounds: Bounds {
                    min: vec3(-8.0, -8.0, -8.0),
                    max: vec3(8.0, 8.0, 8.0),
                },
                headnodes: vec![0, 0, 0, 0],
                faces: (0, 0),
                visible_leaves: 9,
            }],
            vertices: Vec::new(),
            edges: Vec::new(),
            surface_edges: Vec::new(),
            faces: Vec::new(),
            textures: Vec::new(),
            texture_info: Vec::new(),
            visibility: vec![
                0xab, 0x00, 0x01, // leaf 1: literal + one zero byte
                0x00, 0x02, // leaf 2: two zero bytes
                0x00, 0x00, // leaf 3: invalid zero run (count 0)
                0xab, // leaf 4: truncated (row needs 2 bytes)
            ],
            brush_list: None,
            clipnodes: Vec::new(),
        }
    }

    fn hex(bytes: &[u8]) -> String {
        bytes
            .iter()
            .map(|b| format!("{:02x}", b))
            .collect::<Vec<_>>()
            .join(",")
    }

    #[test]
    fn pvs_match_oracle() {
        let geometry = geometry();
        let mut out = Vec::new();
        for leaf in 0..=1 {
            out.push((
                format!("row-leaf{}", leaf),
                hex(&q1_leaf_pvs(&geometry, leaf)),
            ));
        }
        for leaf in [2, 3, 4, 5] {
            let key = if leaf == 5 {
                "row-leaf5-null-offset".to_string()
            } else {
                format!("row-leaf{}", leaf)
            };
            out.push((key, hex(&q1_leaf_pvs(&geometry, leaf))));
        }
        out.push((
            "row-empty-data".to_string(),
            hex(&decompress_q1_pvs(&[], None, 9).unwrap()),
        ));
        out.push((
            "row-zero-leaves".to_string(),
            hex(&decompress_q1_pvs(&[0xab], Some(0), 0).unwrap()),
        ));
        let mut visibility = Q1Visibility::new();
        let mut cv = |from: i32, to: i32, phs: bool| {
            visibility
                .cluster_visible(&geometry, from, to, phs)
                .to_string()
        };
        out.push(("cv-pvs-0-0".to_string(), cv(0, 0, false)));
        out.push(("cv-pvs-0-1".to_string(), cv(0, 1, false)));
        out.push(("cv-pvs-0-7".to_string(), cv(0, 7, false)));
        out.push(("cv-pvs-0-8".to_string(), cv(0, 8, false)));
        out.push(("cv-pvs-1-0".to_string(), cv(1, 0, false)));
        out.push(("cv-pvs-3-8".to_string(), cv(3, 8, false)));
        out.push(("cv-from-negative".to_string(), cv(-1, 5, false)));
        out.push(("cv-to-negative".to_string(), cv(0, -1, false)));
        out.push(("cv-phs-0-0".to_string(), cv(0, 0, true)));
        out.push(("cv-phs-0-2".to_string(), cv(0, 2, true)));
        out.push(("cv-phs-1-1".to_string(), cv(1, 1, true)));
        let expected: Vec<(String, String)> = pvs_goldens::PVS_CASES[0]
            .obs
            .iter()
            .map(|obs| (obs.key.to_string(), obs.value.to_string()))
            .collect();
        assert_eq!(out, expected, "pvs case");
    }
}
