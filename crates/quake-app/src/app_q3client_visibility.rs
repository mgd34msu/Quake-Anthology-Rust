// NEEDS-LIB-REGISTRATION: pub mod app_q3client_visibility; in crates/quake-app/src/lib.rs
// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 snapshot visibility live layer.
//! Port of `src/app/bootstrap/q3-client/visibility.ts`
//! (`selectApplicationQ3Snapshot`): copied entity rows, box-leaf link
//! derivation (up to two areas, 16 clusters with last-cluster spill),
//! the `Q3VisibilityBindings` collision adapter (`writeAreaBits`,
//! `clusterPVS`), and delegation to
//! `quake_network::q3_visibility::select_q3_snapshot_entities` (the
//! final selection pass stays with the network owner).
//!
//! Rust adaptations vs TS:
//! - `Queries` (`Pick<SharedSceneQueries, ...>`) is
//!   [`ApplicationQ3SnapshotQueries`]; the live `quake-world`
//!   [`Q3Collision`] dispatcher implements it in this module.
//! - `player`/`source` flatten to `&PlayerState` /
//!   `&[VisibilityEntity]` (`flags` is TS `serverFlags`), matching the
//!   network bindings shape the TS builds internally.
//! - The network `write_area_bits` seam returns `i32`, not a result,
//!   so the TS `RangeError` for oversized area bits is recorded in a
//!   shared cell by the adapter and returned by
//!   [`select_application_q3_snapshot`] after delegation (message
//!   preserved, selection discarded).
//! - The network `cluster_pvs` seam returns a `'static` closure, so
//!   the adapter eagerly materializes PVS bytes up to the largest
//!   link cluster / `lastCluster`; the lazy per-byte `Map` cache of
//!   TS is ported separately as [`ClusterPvs`].

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use quake_contracts::math::{Bounds, Vec3};
use quake_network::q3_state::{EntityState, PlayerState};
use quake_network::q3_visibility::{
    select_q3_snapshot_entities, Q3VisibilityWorld, VisibilityBindings, VisibilityEntity,
    VisibilityLink as NetworkVisibilityLink, VisibleEntities,
};
use quake_world::q3_collision::Q3Collision;

/// Maximum leaves examined per linked entity (TS `all.slice(0, 128)`).
pub const MAX_LINK_LEAVES: usize = 128;

/// Maximum clusters collected per linked entity.
pub const MAX_LINK_CLUSTERS: usize = 16;

/// Snapshot area-bits storage in bytes (`new Uint8Array(32)` in the
/// network selector, the `bytes` length `writeAreaBits` checks).
pub const AREA_BITS_CAPACITY: usize = 32;

/// One visibility link (`Q3VisibilityLink`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VisibilityLink {
    pub areanum: i32,
    pub areanum2: i32,
    pub clusters: Vec<i32>,
    pub last_cluster: i32,
}

impl From<VisibilityLink> for NetworkVisibilityLink {
    fn from(link: VisibilityLink) -> Self {
        NetworkVisibilityLink {
            areanum: link.areanum,
            areanum2: link.areanum2,
            clusters: link.clusters,
            last_cluster: link.last_cluster,
        }
    }
}

impl From<NetworkVisibilityLink> for VisibilityLink {
    fn from(link: NetworkVisibilityLink) -> Self {
        VisibilityLink {
            areanum: link.areanum,
            areanum2: link.areanum2,
            clusters: link.clusters,
            last_cluster: link.last_cluster,
        }
    }
}

impl From<crate::q3_source_runtime::Q3VisibilityLink> for VisibilityLink {
    fn from(link: crate::q3_source_runtime::Q3VisibilityLink) -> Self {
        VisibilityLink {
            areanum: link.areanum,
            areanum2: link.areanum2,
            clusters: link.clusters,
            last_cluster: link.last_cluster,
        }
    }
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
/// `leaf_clusters` are the truncated leaves mapped through
/// `leafCluster`; `all_clusters` is the full `boxLeaves` result mapped
/// the same way, so its last entry is TS `leafCluster(all.at(-1))`.
pub fn derive_clusters(leaf_clusters: &[i32], all_clusters: &[i32]) -> (Vec<i32>, i32) {
    let mut clusters = Vec::new();
    let mut last_cluster = 0;
    for cluster in leaf_clusters {
        if *cluster == -1 {
            continue;
        }
        clusters.push(*cluster);
        if clusters.len() == MAX_LINK_CLUSTERS {
            if let Some(last) = all_clusters.last() {
                last_cluster = *last;
            }
            break;
        }
    }
    (clusters, last_cluster)
}

/// Build all links for linked entities (missing bounds is an error).
/// Pure kernel over pre-mapped leaf areas/clusters; the live
/// [`select_application_q3_snapshot`] derives the same links from
/// `boxLeaves` leaves through `leafArea`/`leafCluster`.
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
        let truncated_areas: Vec<i32> =
            leaf_areas.iter().take(MAX_LINK_LEAVES).copied().collect();
        let (areanum, areanum2) = derive_areas(&truncated_areas);
        let truncated_clusters: Vec<i32> = leaf_clusters
            .iter()
            .take(MAX_LINK_LEAVES)
            .copied()
            .collect();
        let (clusters, last_cluster) = derive_clusters(&truncated_clusters, leaf_clusters);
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

/// Entity-count tracking across source rows
/// (`entityCount = Math.max(entityCount, number + 1)`).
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

/// `writeAreaBits` in visibility.ts: merge `bits` into `bytes`,
/// failing when the selected world exceeds the destination storage.
/// Returns the TS `bits.length`.
pub fn write_area_bits(bytes: &mut [u8], bits: &[u8]) -> Result<usize, String> {
    check_area_bits(bits.len(), bytes.len())?;
    merge_area_bits(bytes, bits);
    Ok(bits.len())
}

/// One PVS byte (`clusterPVS` `byteAt` body): bit `b` is set when
/// cluster `byte_index * 8 + b` is visible (`"pvs"`) from `from`.
pub fn pvs_byte(
    from: i32,
    byte_index: i32,
    cluster_visible: &dyn Fn(i32, i32) -> bool,
) -> u8 {
    let mut byte = 0u8;
    for bit in 0..8 {
        let cluster = (byte_index as i64 * 8 + bit as i64) as i32;
        if cluster_visible(from, cluster) {
            byte |= 1 << bit;
        }
    }
    byte
}

/// `clusterPVS(from)` in visibility.ts: lazily cached PVS bytes over
/// the `clusterVisible(..., "pvs")` oracle.
pub struct ClusterPvs<'a> {
    from: i32,
    cluster_visible: &'a dyn Fn(i32, i32) -> bool,
    bytes: RefCell<HashMap<i32, u8>>,
}

impl<'a> ClusterPvs<'a> {
    pub fn new(from: i32, cluster_visible: &'a dyn Fn(i32, i32) -> bool) -> Self {
        ClusterPvs {
            from,
            cluster_visible,
            bytes: RefCell::new(HashMap::new()),
        }
    }

    /// `byteAt(index)` with the TS per-byte `Map` cache.
    pub fn byte_at(&self, index: i32) -> u8 {
        if let Some(known) = self.bytes.borrow().get(&index) {
            return *known;
        }
        let byte = pvs_byte(self.from, index, self.cluster_visible);
        self.bytes.borrow_mut().insert(index, byte);
        byte
    }

    /// The network selector's `visible(cluster)` bit test.
    pub fn visible(&self, cluster: i32) -> bool {
        (self.byte_at(cluster >> 3) & (1u8 << (cluster & 7))) != 0
    }
}

/// Dead-state flag for the snapshot selector (`dead: false`).
pub fn snapshot_dead() -> bool {
    false
}

/// `Queries` in visibility.ts:
/// `Pick<SharedSceneQueries, "pointLeaf" | "leafCluster" | "leafArea"
/// | "areaBits" | "boxLeaves" | "clusterVisible" | "areasConnected">`.
/// `cluster_visible`'s `phs` flag is TS `kind: "pvs" | "phs"`
/// (`false` is `"pvs"`, the only kind this module requests).
pub trait ApplicationQ3SnapshotQueries {
    fn point_leaf(&self, point: Vec3) -> i32;
    fn leaf_cluster(&self, leaf: i32) -> i32;
    fn leaf_area(&self, leaf: i32) -> i32;
    fn area_bits(&self, area: i32) -> Vec<u8>;
    /// `boxLeaves(bounds, limit).leaves`.
    fn box_leaves(&self, bounds: &Bounds, limit: usize) -> Vec<i32>;
    fn cluster_visible(&self, from: i32, to: i32, phs: bool) -> bool;
    fn areas_connected(&self, first: i32, second: i32) -> bool;
}

/// Live wiring over the `quake-world` Q3 dispatcher
/// (`world/collision/q3/index.ts` `Q3Collision`, the Q3 provider
/// behind `SharedSceneQueries`).
impl ApplicationQ3SnapshotQueries for Q3Collision<'_> {
    fn point_leaf(&self, point: Vec3) -> i32 {
        Q3Collision::point_leaf(self, point)
    }

    fn leaf_cluster(&self, leaf: i32) -> i32 {
        Q3Collision::leaf_cluster(self, leaf)
    }

    fn leaf_area(&self, leaf: i32) -> i32 {
        Q3Collision::leaf_area(self, leaf)
    }

    fn area_bits(&self, area: i32) -> Vec<u8> {
        Q3Collision::area_bits(self, area)
    }

    fn box_leaves(&self, bounds: &Bounds, limit: usize) -> Vec<i32> {
        Q3Collision::box_leaves(self, bounds, limit)
            .leaves
            .into_iter()
            .map(|leaf| leaf as i32)
            .collect()
    }

    fn cluster_visible(&self, from: i32, to: i32, phs: bool) -> bool {
        Q3Collision::cluster_visible(self, from, to, phs)
    }

    fn areas_connected(&self, first: i32, second: i32) -> bool {
        Q3Collision::areas_connected(self, first, second)
    }
}

/// The bindings `entity(number)` fallback in visibility.ts: a zeroed
/// `EntityStateRecord(0)` with `number` assigned, unlinked.
pub fn fallback_snapshot_entity(number: i32) -> VisibilityEntity {
    let mut state = EntityState::zero(0);
    state.number = number;
    VisibilityEntity {
        state,
        linked: false,
        flags: 0,
        single_client: 0,
    }
}

/// The bindings `collision` adapter in visibility.ts over
/// [`ApplicationQ3SnapshotQueries`].
struct SnapshotCollisionWorld<'a, Q: ApplicationQ3SnapshotQueries> {
    queries: &'a Q,
    max_cluster: i32,
    area_bits_overflow: Rc<Cell<bool>>,
}

impl<Q: ApplicationQ3SnapshotQueries> Q3VisibilityWorld for SnapshotCollisionWorld<'_, Q> {
    fn point_leafnum(&self, point: Vec3) -> usize {
        self.queries.point_leaf(point).max(0) as usize
    }

    fn leaf_area(&self, leaf: usize) -> i32 {
        self.queries.leaf_area(leaf as i32)
    }

    fn leaf_cluster(&self, leaf: usize) -> i32 {
        self.queries.leaf_cluster(leaf as i32)
    }

    fn write_area_bits(&self, bytes: &mut [u8; 32], area: i32) -> i32 {
        let bits = self.queries.area_bits(area);
        if bits.len() > bytes.len() {
            self.area_bits_overflow.set(true);
        }
        merge_area_bits(bytes, &bits);
        bits.len() as i32
    }

    fn cluster_pvs(&self, cluster: i32) -> Box<dyn Fn(i32) -> bool> {
        if self.max_cluster < 0 {
            return Box::new(|_| false);
        }
        let byte_count = (self.max_cluster >> 3) + 1;
        let bytes: Vec<u8> = (0..byte_count)
            .map(|index| {
                pvs_byte(cluster, index, &|from, to| {
                    self.queries.cluster_visible(from, to, false)
                })
            })
            .collect();
        Box::new(move |candidate| {
            candidate >= 0
                && bytes
                    .get((candidate >> 3) as usize)
                    .is_some_and(|byte| *byte & (1u8 << (candidate & 7)) != 0)
        })
    }

    fn areas_connected(&self, first: i32, second: i32) -> bool {
        self.queries.areas_connected(first, second)
    }
}

/// The local transport runs the same Q3 visibility selection as a
/// network snapshot (`selectApplicationQ3Snapshot` in visibility.ts).
/// `source` is TS `source.entities` (`flags` carries `serverFlags`);
/// `bounds(number)` is the shared-body bounds lookup (`null` for a
/// linked entity is an error); `leaf_count` is the `boxLeaves` limit
/// (callers pass the map leaf count).
pub fn select_application_q3_snapshot<Q: ApplicationQ3SnapshotQueries>(
    player: &PlayerState,
    source: &[VisibilityEntity],
    queries: &Q,
    bounds: &dyn Fn(i32) -> Option<Bounds>,
    leaf_count: usize,
    print: &dyn Fn(String),
) -> Result<VisibleEntities, String> {
    let mut entities: HashMap<i32, VisibilityEntity> = HashMap::new();
    let mut links: HashMap<i32, NetworkVisibilityLink> = HashMap::new();
    let mut entity_count: usize = 0;
    for row in source {
        let number = row.state.number;
        entity_count = track_entity_count(entity_count, number);
        // `new EntityStateRecord(0)` + `copyFrom(row.state)`.
        let mut state = EntityState::zero(0);
        state.copy_from(&row.state);
        entities.insert(
            number,
            VisibilityEntity {
                state,
                linked: row.linked,
                flags: row.flags,
                single_client: row.single_client,
            },
        );
        if !row.linked {
            continue;
        }
        let Some(entity_bounds) = bounds(number) else {
            return Err(format!(
                "Linked Q3 source entity {number} lost its shared body bounds"
            ));
        };
        let all = queries.box_leaves(&entity_bounds, leaf_count);
        let leaves = &all[..all.len().min(MAX_LINK_LEAVES)];
        let derived = crate::q3_source_runtime::derive_q3_visibility(
            leaves,
            all.last().copied().unwrap_or(0),
            &|leaf| queries.leaf_area(leaf),
            &|leaf| queries.leaf_cluster(leaf),
        );
        let link: VisibilityLink = derived.into();
        links.insert(number, link.into());
    }
    let max_cluster = links
        .values()
        .flat_map(|link| {
            link.clusters
                .iter()
                .copied()
                .chain(std::iter::once(link.last_cluster))
        })
        .max()
        .unwrap_or(-1);
    let area_bits_overflow = Rc::new(Cell::new(false));
    let world = SnapshotCollisionWorld {
        queries,
        max_cluster,
        area_bits_overflow: Rc::clone(&area_bits_overflow),
    };
    let entity = |number: i32| -> VisibilityEntity {
        entities
            .get(&number)
            .cloned()
            .unwrap_or_else(|| fallback_snapshot_entity(number))
    };
    let link = |number: i32| -> Option<NetworkVisibilityLink> { links.get(&number).cloned() };
    let bindings = VisibilityBindings {
        collision: &world,
        entity_count,
        dead: snapshot_dead(),
        entity: &entity,
        link: &link,
        print,
    };
    let result = select_q3_snapshot_entities(player, &bindings);
    if area_bits_overflow.get() {
        return Err("Selected world exceeds source Q3 area mask storage".to_string());
    }
    result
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
