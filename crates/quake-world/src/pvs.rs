// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 PVS/PHS visibility (`formats/q1-map/queries.ts`,
//! `world/collision/q1/index.ts` visibility + clusterVisible).

use quake_contracts::scene::Q1WorldGeometry;
use std::collections::HashMap;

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
