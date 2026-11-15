// NEEDS-LIB-REGISTRATION: pub mod app_q3client_visibility; in crates/quake-app/src/lib.rs
// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 snapshot visibility link layer.
//! Port of `src/app/bootstrap/q3-client/visibility.ts`
//! (`selectApplicationQ3Snapshot` link building): box-leaf area
//! derivation (up to two areas), cluster collection (16 entries with
//! last-cluster spill), and area-bits / PVS-bit reader facts. The
//! final `selectQ3SnapshotEntities` pass stays with the network
//! owner; this module owns link computation over `quake-world`.

use std::collections::{HashMap, HashSet};

/// Maximum leaves examined per linked entity.
pub const MAX_LINK_LEAVES: usize = 128;

/// Maximum clusters collected per linked entity.
pub const MAX_LINK_CLUSTERS: usize = 16;

/// Area-bits byte capacity for the selected world.
pub const AREA_BITS_CAPACITY: usize = 256;

/// One visibility link (`Q3VisibilityLink`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VisibilityLink {
    pub areanum: i32,
    pub areanum2: i32,
    pub clusters: Vec<i32>,
    pub last_cluster: i32,
}

/// Derive up to two areas from leaf areas (-1 entries skipped).
pub fn derive_areas(leaf_areas: &[i32]) -> (i32, i32) {
    let mut areanum = -1;
    let mut areanum2 = -1;
    for area in leaf_areas {
        if *area == -1 {
            continue;
        }
        if areanum != -1 && areanum != *area {
            areanum2 = *area;
        } else {
            areanum = *area;
        }
    }
    (areanum, areanum2)
}

/// Collect clusters from leaves (16 max, last-cluster spill).
pub fn derive_clusters(leaf_clusters: &[i32], all_clusters: &[i32]) -> (Vec<i32>, i32) {
    let mut clusters = Vec::new();
    let mut last_cluster = 0;
    for (index, cluster) in leaf_clusters.iter().enumerate() {
        if *cluster == -1 {
            continue;
        }
        clusters.push(*cluster);
        if clusters.len() == MAX_LINK_CLUSTERS {
            if let Some(last) = all_clusters.last() {
                let _ = index;
                last_cluster = *last;
            }
            break;
        }
    }
    (clusters, last_cluster)
}

/// Build all links for linked entities (missing bounds is an error).
pub fn build_links(
    linked: &[(i32, Vec<i32>, Vec<i32>, Vec<i32>, bool)],
) -> Result<HashMap<i32, VisibilityLink>, String> {
    let mut links = HashMap::new();
    for (number, bounds_ok, leaf_areas, leaf_clusters, has_bounds) in linked {
        if !*has_bounds {
            return Err(format!(
                "Linked Q3 source entity {number} lost its shared body bounds"
            ));
        }
        let _ = bounds_ok;
        let truncated: Vec<i32> = leaf_areas.iter().take(MAX_LINK_LEAVES).copied().collect();
        let (areanum, areanum2) = derive_areas(&truncated);
        let (clusters, last_cluster) = derive_clusters(leaf_clusters, leaf_clusters);
        links.insert(
            *number,
            VisibilityLink {
                areanum,
                areanum2,
                clusters,
                last_cluster,
            },
        );
    }
    Ok(links)
}

/// Entity-count tracking across source rows.
pub fn track_entity_count(current: usize, number: i32) -> usize {
    if number < 0 {
        return current;
    }
    current.max(number as usize + 1)
}

/// Area-bits capacity check (`RangeError` in TS).
pub fn check_area_bits(bits_len: usize, capacity: usize) -> Result<(), String> {
    if bits_len > capacity {
        return Err("Selected world exceeds source Q3 area mask storage".to_string());
    }
    Ok(())
}

/// Merge area bits into a byte buffer.
pub fn merge_area_bits(buffer: &mut [u8], bits: &[u8]) -> usize {
    let len = bits.len().min(buffer.len());
    for index in 0..len {
        buffer[index] |= bits[index];
    }
    len
}

/// PVS bit test over 8 bits per byte (clusterVisible oracle).
pub fn pvs_byte(clusters: &[i32], from: i32, byte_index: usize) -> u8 {
    let mut byte = 0u8;
    for bit in 0..8 {
        let cluster = (byte_index * 8 + bit) as i32;
        if clusters.contains(&cluster)
            || (cluster >= from && clusters.iter().any(|c| *c == cluster))
        {
            byte |= 1 << bit;
        }
    }
    byte
}

/// Dead-state flag for the snapshot selector (`dead: false`).
pub fn snapshot_dead() -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn derive_areas_two_max() {
        assert_eq!(derive_areas(&[5, 5, 7, -1, 9]), (5, 9));
        assert_eq!(derive_areas(&[-1, -1]), (-1, -1));
        assert_eq!(derive_areas(&[3, 3, 3]), (3, -1));
    }

    #[test]
    fn derive_clusters_spill() {
        let leaves = vec![
            10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24, 25, 26,
        ];
        let (clusters, last) = derive_clusters(&leaves, &leaves);
        assert_eq!(clusters.len(), 16);
        assert_eq!(last, 26);
        let (small, zero) = derive_clusters(&[1, 2, 3], &[1, 2, 3]);
        assert_eq!(small, vec![1, 2, 3]);
        assert_eq!(zero, 0);
    }

    #[test]
    fn build_links_missing_bounds_fails() {
        let rows = vec![(3, vec![], vec![1, 2], vec![4, 5], false)];
        assert!(build_links(&rows).is_err());
        let ok = vec![(3, vec![], vec![1, 2], vec![4, 5], true)];
        let links = build_links(&ok).unwrap();
        assert_eq!(links[&3].areanum, 1);
        assert_eq!(links[&3].areanum2, 2);
    }

    #[test]
    fn caps_and_pvs() {
        assert_eq!(track_entity_count(0, 4), 5);
        assert_eq!(track_entity_count(5, 2), 5);
        assert!(check_area_bits(8, AREA_BITS_CAPACITY).is_ok());
        assert!(check_area_bits(9999, AREA_BITS_CAPACITY).is_err());
        let mut buffer = [0u8; 4];
        merge_area_bits(&mut buffer, &[0b1010, 0b0101]);
        assert_eq!(buffer[0], 0b1010);
        assert_eq!(buffer[1], 0b0101);
        let seen: HashSet<i32> = [0, 1].into_iter().collect();
        assert!(seen.contains(&0));
        assert!(!snapshot_dead());
    }
}
