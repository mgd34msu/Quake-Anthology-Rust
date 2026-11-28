// SPDX-License-Identifier: GPL-2.0-or-later
//! BSP visibility primitives (port of `src/render/scene/visibility.ts`
//! pure core, from Q1/Q2 gl_rsurf.c and Q3 tr_world.c).
//!
//! `visible_world` traversal, PVS caching, and ancestor-mark caches need
//! the full `DecodedWorld` contract and land with it. BSP children are
//! unsigned in Rust, so the TS `< 0` child-index safety checks have no
//! Rust counterpart (out-of-range slots are the only unsafe case).

use quake_contracts::math::{Bounds, Plane, Vec3};
use quake_core::math::dot3;

/// `BspChild` in `contracts/scene.ts` (staged).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum BspChild {
    Node(usize),
    Leaf(usize),
}

/// `BspNode` in `contracts/scene.ts` (staged subset).
#[derive(Clone, Debug, PartialEq)]
pub struct BspNode {
    pub plane: usize,
    pub children: [BspChild; 2],
    pub bounds: Bounds,
}

/// `BspLeaf` in `contracts/scene.ts` (staged subset).
#[derive(Clone, Debug, PartialEq)]
pub struct BspLeaf {
    pub cluster: i64,
    pub area: i64,
    pub contents: i64,
    pub bounds: Bounds,
    /// Face (Q1/Q2) or surface (Q3) index range in the leaf member pool.
    pub faces: IndexRange,
    /// Q1 PVS row offset (`Q1Leaf.visibilityOffset`, null when absent).
    pub vis_offset: Option<i64>,
}

/// `IndexRange` in `contracts/scene.ts` (staged).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct IndexRange {
    pub first: i64,
    pub count: i64,
}

fn at<T>(values: &[T], index: usize) -> Result<&T, String> {
    values
        .get(index)
        .ok_or_else(|| format!("World visibility index {index} outside {}", values.len()))
}

/// `worldPointLeaf` in `render/scene/visibility.ts`. Error kind: RangeError.
pub fn world_point_leaf(
    planes: &[Plane],
    nodes: &[BspNode],
    leaves_len: usize,
    point: Vec3,
) -> Result<i64, String> {
    if nodes.is_empty() {
        return Ok(if leaves_len == 0 { -1 } else { 0 });
    }
    let mut child = BspChild::Node(0);
    while let BspChild::Node(index) = child {
        let node = at(nodes, index)?;
        let plane = at(planes, node.plane)?;
        child = if dot3(point, plane.normal) > plane.distance {
            node.children[0]
        } else {
            node.children[1]
        };
    }
    match child {
        BspChild::Node(_) => unreachable!("loop exits on leaf"),
        BspChild::Leaf(index) => Ok(index as i64),
    }
}

/// `map.visibility` cluster entry in `contracts/scene.ts` (q2-bsp leg).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Q2Cluster {
    pub pvs_offset: i64,
}

/// Q2 PVS visibility blob.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2Visibility {
    pub clusters: Vec<Q2Cluster>,
    pub compressed: Vec<u8>,
}

/// `q2Pvs` decompression in `render/scene/visibility.ts` (cache-free; the
/// caller-visible result is identical). Error kinds: RangeError.
pub fn q2_pvs(visibility: &Q2Visibility, cluster: i64) -> Result<Option<Vec<u8>>, String> {
    if cluster < 0 {
        return Ok(None);
    }
    let entry = at(&visibility.clusters, cluster as usize)?;
    let mut result = vec![0u8; visibility.clusters.len().div_ceil(8)];
    let mut read = entry.pvs_offset;
    if read < 0 {
        return Ok(None);
    }
    let mut write = 0usize;
    while write < result.len() {
        let value = *visibility
            .compressed
            .get(read as usize)
            .ok_or_else(|| "Truncated Q2 PVS".to_string())?;
        read += 1;
        if value != 0 {
            result[write] = value;
            write += 1;
        } else {
            let count = *visibility
                .compressed
                .get(read as usize)
                .ok_or_else(|| "Invalid Q2 PVS run".to_string())?;
            read += 1;
            if count == 0 || write + count as usize > result.len() {
                return Err("Invalid Q2 PVS run".to_string());
            }
            write += count as usize;
        }
    }
    Ok(Some(result))
}

/// `remainingFrustumPlanes` in `render/scene/visibility.ts`.
pub fn remaining_frustum_planes(bounds: Bounds, planes: &[Plane], bits: i64) -> Option<i64> {
    let mut bits = bits;
    for (index, plane) in planes.iter().enumerate() {
        let bit = 1i64 << index;
        if bits & bit == 0 {
            continue;
        }
        let front = Vec3 {
            x: if plane.normal.x < 0.0 {
                bounds.min.x
            } else {
                bounds.max.x
            },
            y: if plane.normal.y < 0.0 {
                bounds.min.y
            } else {
                bounds.max.y
            },
            z: if plane.normal.z < 0.0 {
                bounds.min.z
            } else {
                bounds.max.z
            },
        };
        let front_bias =
            (f64::from(dot3(front, plane.normal)) - f64::from(plane.distance)) as f32 as f64;
        if front_bias < 0.0 {
            return None;
        }
        let back = Vec3 {
            x: if plane.normal.x < 0.0 {
                bounds.max.x
            } else {
                bounds.min.x
            },
            y: if plane.normal.y < 0.0 {
                bounds.max.y
            } else {
                bounds.min.y
            },
            z: if plane.normal.z < 0.0 {
                bounds.max.z
            } else {
                bounds.min.z
            },
        };
        let back_bias =
            (f64::from(dot3(back, plane.normal)) - f64::from(plane.distance)) as f32 as f64;
        if back_bias >= 0.0 {
            bits &= !bit;
        }
    }
    Some(bits)
}

/// `AncestorIndex` in `render/scene/visibility.ts` (mark-cache identity fields
/// omitted: `visibleWorld` owns the caches once the world contract lands).
#[derive(Clone, Debug, PartialEq)]
pub struct AncestorIndex {
    pub node_parents: Vec<i64>,
    pub leaf_parents: Vec<i64>,
    /// Shared or invalid children make single-parent marks unsafe.
    pub unsafe_: bool,
}

/// `ancestorIndex` construction in `render/scene/visibility.ts`.
/// `q1_shared_solid` is `map.kind === "q1-bsp"`: Q1 solid children all share
/// leaf zero, which is never visible and never marks an ancestor.
pub fn build_ancestor_index(
    nodes: &[BspNode],
    leaves_len: usize,
    q1_shared_solid: bool,
) -> AncestorIndex {
    let mut node_parents = vec![-1i64; nodes.len()];
    let mut leaf_parents = vec![-1i64; leaves_len];
    let mut seen_nodes = vec![0u8; nodes.len()];
    let mut seen_leaves = vec![0u8; leaves_len];
    let mut unsafe_ = nodes.is_empty();
    if !unsafe_ {
        seen_nodes[0] = 1;
        let mut stack = vec![0usize];
        while !stack.is_empty() && !unsafe_ {
            let current = stack.pop().unwrap_or(0);
            let Some(node) = nodes.get(current) else {
                unsafe_ = true;
                break;
            };
            for child in node.children {
                match child {
                    BspChild::Node(index) => {
                        if index >= nodes.len() || seen_nodes[index] == 1 {
                            unsafe_ = true;
                            break;
                        }
                        seen_nodes[index] = 1;
                        node_parents[index] = current as i64;
                        stack.push(index);
                    }
                    BspChild::Leaf(index) => {
                        let shared_solid = q1_shared_solid && index == 0;
                        if index >= leaves_len || (seen_leaves[index] == 1 && !shared_solid) {
                            unsafe_ = true;
                            break;
                        }
                        seen_leaves[index] = 1;
                        leaf_parents[index] = current as i64;
                    }
                }
            }
        }
    }
    AncestorIndex {
        node_parents,
        leaf_parents,
        unsafe_,
    }
}

use crate::materials::dlight::split_dlight_mask;
use crate::materials::q3_lighting::DynamicLight;
use crate::view::{bounds_in_frustum, camera_frustum, SceneCamera};
use quake_contracts::math::Plane as ContractsPlane;
use quake_foundation::StampSet;
use std::collections::HashMap;

/// World kind for `VisibilityWorld`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorldKind {
    Q1,
    Q2,
    Q3,
}

/// Visibility data for a `VisibilityWorld`.
#[derive(Clone, Debug, PartialEq)]
pub enum WorldVisibilityData {
    /// Q1 visibility blob (`Q1WorldGeometry.visibility`).
    Q1 { bytes: Vec<u8>, visible_leaves: i64 },
    /// Q2 visibility (`Q2WorldGeometry.visibility`).
    Q2(Option<Q2Visibility>),
    /// Q3 visibility bits.
    Q3 {
        cluster_count: i64,
        bytes_per_cluster: i64,
        bits: Vec<u8>,
    },
}

/// Staged `DecodedWorld` slice consumed by `visible_world`: planes, node
/// tree, leaves, and the leaf-member (face/surface) pool.
#[derive(Clone, Debug, PartialEq)]
pub struct VisibilityWorld {
    pub kind: WorldKind,
    pub planes: Vec<ContractsPlane>,
    pub nodes: Vec<BspNode>,
    pub leaves: Vec<BspLeaf>,
    /// `leafFaces` (Q1/Q2) or `leafSurfaces` (Q3) flat pool.
    pub leaf_members: Vec<i64>,
    /// `map.faces.length` (Q1/Q2) or `map.surfaces.length` (Q3) for stamps.
    pub surface_count: usize,
    pub visibility: WorldVisibilityData,
    /// Precomputed BSP node/leaf ancestor table so `visible_world` never
    /// rebuilds parent arrays across thousands of nodes every frame.
    pub ancestor_index: Option<AncestorIndex>,
}

/// Options for `visible_world` (`WorldVisibilityOptions`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct VisibilityOptions {
    pub pvs_origin: Option<Vec3>,
    pub no_vis: bool,
    pub no_cull: bool,
    pub visible_areas: Option<Vec<i64>>,
    pub secondary_cluster: Option<Option<i64>>,
    pub q3_lights: Vec<DynamicLight>,
}

/// DecodedWorld -> VisibilityWorld bridge (`DecodedWorld` in
/// `contracts/scene.ts`): real conversion over the codec-full BSP types
/// (quake-formats decoded shapes mirrored in contracts). The staged
/// `VisibilityWorld` remains the traversal input; this adapter is the
/// live layer that feeds it from the actual map.
pub fn visibility_world_from_decoded(
    world: &quake_contracts::scene::DecodedWorld,
) -> VisibilityWorld {
    use quake_contracts::scene::DecodedWorld;
    match world {
        DecodedWorld::Q1(geometry) => {
            let planes = geometry
                .planes
                .iter()
                .map(|plane| plane.plane)
                .collect::<Vec<_>>();
            let nodes: Vec<BspNode> = geometry
                .nodes
                .iter()
                .map(|node| {
                    let convert = |child: &quake_contracts::scene::BspChild| -> BspChild {
                        match child {
                            quake_contracts::scene::BspChild::Node { index } => {
                                BspChild::Node(*index as usize)
                            }
                            quake_contracts::scene::BspChild::Leaf { index } => {
                                BspChild::Leaf(*index as usize)
                            }
                        }
                    };
                    BspNode {
                        plane: node.plane as usize,
                        children: [convert(&node.children[0]), convert(&node.children[1])],
                        bounds: node.bounds,
                    }
                })
                .collect();
            let leaves: Vec<BspLeaf> = geometry
                .leaves
                .iter()
                .map(|leaf| BspLeaf {
                    cluster: 0,
                    area: 0,
                    contents: i64::from(leaf.contents),
                    bounds: leaf.bounds,
                    faces: IndexRange {
                        first: i64::from(leaf.faces.first),
                        count: i64::from(leaf.faces.count),
                    },
                    vis_offset: leaf.visibility_offset.map(i64::from),
                })
                .collect();
            let leaf_members: Vec<i64> = geometry
                .leaf_faces
                .iter()
                .map(|value| i64::from(*value))
                .collect();
            let visible_leaves = geometry
                .models
                .first()
                .map(|model| i64::from(model.visible_leaves))
                .unwrap_or(leaves.len() as i64);
            let ancestor_index = Some(build_ancestor_index(&nodes, leaves.len(), true));
            VisibilityWorld {
                kind: WorldKind::Q1,
                planes,
                nodes,
                leaves,
                leaf_members,
                surface_count: geometry.faces.len(),
                visibility: WorldVisibilityData::Q1 {
                    bytes: geometry.visibility.clone(),
                    visible_leaves,
                },
                ancestor_index,
            }
        }
        DecodedWorld::Q2(geometry) => {
            let planes = geometry
                .planes
                .iter()
                .map(|plane| plane.plane)
                .collect::<Vec<_>>();
            let nodes: Vec<BspNode> = geometry
                .nodes
                .iter()
                .map(|node| {
                    let convert = |child: &quake_contracts::scene::BspChild| -> BspChild {
                        match child {
                            quake_contracts::scene::BspChild::Node { index } => {
                                BspChild::Node(*index as usize)
                            }
                            quake_contracts::scene::BspChild::Leaf { index } => {
                                BspChild::Leaf(*index as usize)
                            }
                        }
                    };
                    BspNode {
                        plane: node.plane as usize,
                        children: [convert(&node.children[0]), convert(&node.children[1])],
                        bounds: node.bounds,
                    }
                })
                .collect();
            let leaves: Vec<BspLeaf> = geometry
                .leaves
                .iter()
                .map(|leaf| BspLeaf {
                    cluster: i64::from(leaf.cluster),
                    area: i64::from(leaf.area),
                    contents: i64::from(leaf.contents),
                    bounds: leaf.bounds,
                    faces: IndexRange {
                        first: i64::from(leaf.faces.first),
                        count: i64::from(leaf.faces.count),
                    },
                    vis_offset: None,
                })
                .collect();
            let leaf_members = geometry
                .leaf_faces
                .iter()
                .map(|value| i64::from(*value))
                .collect();
            let visibility = geometry.visibility.as_ref().map(|visibility| Q2Visibility {
                clusters: visibility
                    .clusters
                    .iter()
                    .map(|(pvs_offset, _phs_offset)| Q2Cluster {
                        pvs_offset: i64::from(*pvs_offset),
                    })
                    .collect(),
                compressed: visibility.compressed.clone(),
            });
            let ancestor_index = Some(build_ancestor_index(&nodes, leaves.len(), false));
            VisibilityWorld {
                kind: WorldKind::Q2,
                planes,
                nodes,
                leaves,
                leaf_members,
                surface_count: geometry.faces.len(),
                visibility: WorldVisibilityData::Q2(visibility),
                ancestor_index,
            }
        }
        DecodedWorld::Q3(geometry) => {
            let planes = geometry
                .planes
                .iter()
                .map(|plane| plane.plane)
                .collect::<Vec<_>>();
            let nodes: Vec<BspNode> = geometry
                .nodes
                .iter()
                .map(|node| {
                    let convert = |child: &quake_contracts::scene::BspChild| -> BspChild {
                        match child {
                            quake_contracts::scene::BspChild::Node { index } => {
                                BspChild::Node(*index as usize)
                            }
                            quake_contracts::scene::BspChild::Leaf { index } => {
                                BspChild::Leaf(*index as usize)
                            }
                        }
                    };
                    BspNode {
                        plane: node.plane as usize,
                        children: [convert(&node.children[0]), convert(&node.children[1])],
                        bounds: node.bounds,
                    }
                })
                .collect();
            let leaves: Vec<BspLeaf> = geometry
                .leaves
                .iter()
                .map(|leaf| BspLeaf {
                    cluster: i64::from(leaf.cluster),
                    area: i64::from(leaf.area),
                    contents: -1,
                    bounds: leaf.bounds,
                    faces: IndexRange {
                        first: i64::from(leaf.surfaces.first),
                        count: i64::from(leaf.surfaces.count),
                    },
                    vis_offset: None,
                })
                .collect();
            let leaf_members = geometry
                .leaf_surfaces
                .iter()
                .map(|value| i64::from(*value))
                .collect();
            let visibility =
                geometry
                    .visibility
                    .as_ref()
                    .map(|visibility| WorldVisibilityData::Q3 {
                        cluster_count: i64::from(visibility.cluster_count),
                        bytes_per_cluster: i64::from(visibility.bytes_per_cluster),
                        bits: visibility.bits.clone(),
                    });
            let ancestor_index = Some(build_ancestor_index(&nodes, leaves.len(), false));
            VisibilityWorld {
                kind: WorldKind::Q3,
                planes,
                nodes,
                leaves,
                leaf_members,
                surface_count: geometry.surfaces.len(),
                visibility: visibility.unwrap_or(WorldVisibilityData::Q3 {
                    cluster_count: 0,
                    bytes_per_cluster: 0,
                    bits: Vec::new(),
                }),
                ancestor_index,
            }
        }
    }
}

/// `visibleWorld` over the full `DecodedWorld` contract (`contracts/scene.ts`):
/// adapts the codec world to the staged slice then traverses.
pub fn visible_world_decoded(
    world: &quake_contracts::scene::DecodedWorld,
    camera: &SceneCamera,
    options: &VisibilityOptions,
) -> Result<VisibleWorld, String> {
    let staged = visibility_world_from_decoded(world);
    visible_world(&staged, camera, options)
}

/// `VisibleWorld` in `render/scene/visibility.ts` (staged).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct VisibleWorld {
    pub leaf: i64,
    pub leaves: Vec<usize>,
    pub surfaces: Vec<usize>,
    pub surface_dlight_masks: HashMap<usize, i32>,
}

impl VisibleWorld {
    /// Build a dense lookup bitset indexed by BSP leaf index for O(1) entity
    /// and inline-model PVS + frustum visibility tests.
    pub fn leaf_mask(&self, leaf_count: usize) -> Vec<bool> {
        let mut mask = vec![false; leaf_count];
        for &leaf in &self.leaves {
            if let Some(slot) = mask.get_mut(leaf) {
                *slot = true;
            }
        }
        mask
    }
}

impl VisibilityWorld {
    /// Total number of BSP leaves in this world.
    pub fn leaf_count(&self) -> usize {
        self.leaves.len()
    }

    /// True if `point` lies inside a water, slime, or lava BSP leaf.
    pub fn point_in_liquid(&self, point: Vec3) -> bool {
        if self.nodes.is_empty() {
            return false;
        }
        let Ok(leaf_idx) = world_point_leaf(&self.planes, &self.nodes, self.leaves.len(), point)
        else {
            return false;
        };
        let Some(leaf) = self.leaves.get(leaf_idx as usize) else {
            return false;
        };
        match self.kind {
            // Q1: CONTENTS_WATER = -3, CONTENTS_SLIME = -4, CONTENTS_LAVA = -5
            WorldKind::Q1 => matches!(leaf.contents, -5..=-3),
            // Q2: CONTENTS_LAVA = 8, CONTENTS_SLIME = 16, CONTENTS_WATER = 32
            WorldKind::Q2 => (leaf.contents & (8 | 16 | 32)) != 0,
            WorldKind::Q3 => false,
        }
    }

    /// True if `point` (or a small vertical probe at `point.z + 24`, for
    /// floor-resting pickups/monsters) falls inside a leaf marked visible in
    /// `visible_leaves`. Returns `true` when the world has no BSP tree or the
    /// eye is outside the world so entities are never falsely hidden.
    pub fn point_visible_in(&self, visible_leaves: &[bool], point: Vec3) -> bool {
        if self.nodes.is_empty() || visible_leaves.is_empty() {
            return true;
        }
        for dz in [0.0f32, 24.0f32] {
            let probe = Vec3 {
                x: point.x,
                y: point.y,
                z: point.z + dz,
            };
            if let Ok(leaf) = world_point_leaf(&self.planes, &self.nodes, self.leaves.len(), probe)
            {
                if leaf >= 0 && visible_leaves.get(leaf as usize).copied().unwrap_or(false) {
                    return true;
                }
            }
        }
        false
    }

    /// True if any corner or center of the axis-aligned box `[min, max]` lies
    /// in a visible leaf (conservative PVS+frustum test for doors/lifts/movers).
    pub fn bounds_visible_in(&self, visible_leaves: &[bool], min: Vec3, max: Vec3) -> bool {
        if self.nodes.is_empty() || visible_leaves.is_empty() {
            return true;
        }
        let cx = (min.x + max.x) * 0.5;
        let cy = (min.y + max.y) * 0.5;
        let cz = (min.z + max.z) * 0.5;
        let probes = [
            Vec3 {
                x: cx,
                y: cy,
                z: cz,
            },
            Vec3 {
                x: min.x,
                y: min.y,
                z: min.z,
            },
            Vec3 {
                x: max.x,
                y: min.y,
                z: min.z,
            },
            Vec3 {
                x: min.x,
                y: max.y,
                z: min.z,
            },
            Vec3 {
                x: max.x,
                y: max.y,
                z: min.z,
            },
            Vec3 {
                x: min.x,
                y: min.y,
                z: max.z,
            },
            Vec3 {
                x: max.x,
                y: min.y,
                z: max.z,
            },
            Vec3 {
                x: min.x,
                y: max.y,
                z: max.z,
            },
            Vec3 {
                x: max.x,
                y: max.y,
                z: max.z,
            },
        ];
        for probe in probes {
            if let Ok(leaf) = world_point_leaf(&self.planes, &self.nodes, self.leaves.len(), probe)
            {
                if leaf >= 0 && visible_leaves.get(leaf as usize).copied().unwrap_or(false) {
                    return true;
                }
            }
        }
        false
    }
}

/// `q1LeafPvs` in `src/formats/q1-map/queries.ts`: decompress one leaf row.
/// A corrupt row degrades to "everything visible", as tolerant source ports do.
fn q1_pvs(bytes: &[u8], offset: Option<i64>, visible_leaves: i64) -> Vec<u8> {
    let size = (visible_leaves.max(0) as usize).div_ceil(8);
    let Some(offset) = offset else {
        return vec![255; size];
    };
    if bytes.is_empty() {
        return vec![255; size];
    }
    let mut cursor = offset as usize;
    let mut position = 0usize;
    let mut result = vec![0u8; size];
    {
        while position < result.len() {
            let Some(&value) = bytes.get(cursor) else {
                return vec![255; size];
            };
            cursor += 1;
            if value != 0 {
                result[position] = value;
                position += 1;
                continue;
            }
            let Some(&count) = bytes.get(cursor) else {
                return vec![255; size];
            };
            cursor += 1;
            if count == 0 || count as usize > result.len() - position {
                return vec![255; size];
            }
            position += count as usize;
        }
    }
    result
}

/// `visibleWorld` in `render/scene/visibility.ts` (without the per-map mark
/// and merged-PVS caches: they only trade recomputation for memoization).
pub fn visible_world(
    world: &VisibilityWorld,
    camera: &SceneCamera,
    options: &VisibilityOptions,
) -> Result<VisibleWorld, String> {
    let origin = options.pvs_origin.unwrap_or(camera.origin);
    let eye = world_point_leaf(&world.planes, &world.nodes, world.leaves.len(), origin)?;
    if eye < 0 {
        return Ok(VisibleWorld {
            leaf: eye,
            leaves: Vec::new(),
            surfaces: Vec::new(),
            surface_dlight_masks: HashMap::new(),
        });
    }
    let is_q1 = matches!(world.kind, WorldKind::Q1);
    let is_q3 = matches!(world.kind, WorldKind::Q3);
    let mut pvs: Option<Vec<u8>> = None;
    let mut from_cluster: i64 = -1;
    if !options.no_vis {
        match world.kind {
            WorldKind::Q1 => {
                let WorldVisibilityData::Q1 {
                    bytes,
                    visible_leaves,
                } = &world.visibility
                else {
                    return Err("Q1 visibility data missing".to_string());
                };
                let offset = if eye == 0 {
                    None
                } else {
                    at(&world.leaves, eye as usize)?.vis_offset
                };
                pvs = Some(q1_pvs(bytes, offset, *visible_leaves));
            }
            WorldKind::Q2 => {
                let WorldVisibilityData::Q2(visibility) = &world.visibility else {
                    return Err("Q2 visibility data missing".to_string());
                };
                from_cluster = at(&world.leaves, eye as usize)?.cluster;
                if let Some(vis) = visibility {
                    pvs = q2_pvs(vis, from_cluster)?;
                }
                let second = options.secondary_cluster.unwrap_or_else(|| {
                    let leaf = world.leaves[eye as usize].clone();
                    let probe_origin = Vec3 {
                        x: origin.x,
                        y: origin.y,
                        z: origin.z + if leaf.contents == 0 { -16.0 } else { 16.0 },
                    };
                    let probe = world_point_leaf(
                        &world.planes,
                        &world.nodes,
                        world.leaves.len(),
                        probe_origin,
                    )
                    .unwrap_or(-1);
                    if probe < 0 {
                        None
                    } else {
                        let other = &world.leaves[probe as usize];
                        if other.contents & 1 == 0 && other.cluster != from_cluster {
                            Some(other.cluster)
                        } else {
                            None
                        }
                    }
                });
                if let (Some(second_cluster), Some(primary)) = (second, pvs.as_ref()) {
                    if second_cluster >= 0 {
                        let parent = if let Some(vis) = visibility {
                            let other = q2_pvs(vis, second_cluster)?;
                            other.map(|row| {
                                row.iter()
                                    .zip(primary.iter())
                                    .map(|(a, b)| a | b)
                                    .collect::<Vec<u8>>()
                            })
                        } else {
                            None
                        };
                        pvs = parent;
                    }
                }
            }
            WorldKind::Q3 => {
                from_cluster = at(&world.leaves, eye as usize)?.cluster;
                if let WorldVisibilityData::Q3 {
                    cluster_count,
                    bytes_per_cluster,
                    bits,
                } = &world.visibility
                {
                    if from_cluster >= 0 && from_cluster < *cluster_count {
                        let start = (from_cluster * bytes_per_cluster) as usize;
                        let end = ((from_cluster + 1) * bytes_per_cluster) as usize;
                        pvs = Some(bits[start.min(bits.len())..end.min(bits.len())].to_vec());
                    }
                }
            }
        }
    }
    let all_planes = camera_frustum(camera);
    let planes: &[ContractsPlane] = if options.no_cull {
        &[]
    } else if is_q3 {
        &all_planes[..all_planes.len().min(4)]
    } else {
        &all_planes
    };
    let mut seen = StampSet::new(world.surface_count.max(1));
    seen.begin();
    let visible_areas = options.visible_areas.clone();
    let pvs_bytes: Option<&[u8]> = pvs.as_deref();
    let leaf_visible = |index: usize| -> bool {
        if is_q1 {
            if index == 0 {
                return false;
            }
            return match pvs_bytes {
                None => true,
                Some(row) => {
                    row.get((index - 1) >> 3).copied().unwrap_or(0) & (1 << ((index - 1) & 7)) != 0
                }
            };
        }
        let Some(leaf) = world.leaves.get(index) else {
            return false;
        };
        if let Some(areas) = &visible_areas {
            if !areas.contains(&leaf.area) {
                return false;
            }
        }
        if is_q3 && from_cluster < 0 {
            return leaf.cluster != -1;
        }
        match pvs_bytes {
            None => true,
            Some(row) => {
                leaf.cluster >= 0
                    && row.get((leaf.cluster >> 3) as usize).copied().unwrap_or(0)
                        & (1 << ((leaf.cluster & 7) as u8))
                        != 0
            }
        }
    };
    let mut marks: Option<Vec<u8>> = None;
    if !world.nodes.is_empty() {
        let owned_index;
        let index = match &world.ancestor_index {
            Some(cached) => cached,
            None => {
                owned_index = build_ancestor_index(&world.nodes, world.leaves.len(), is_q1);
                &owned_index
            }
        };
        if !index.unsafe_ {
            let visible: Vec<bool> = (0..world.leaves.len()).map(leaf_visible).collect();
            marks = Some(mark_visible_ancestors(index, &visible));
        }
    }
    if options.q3_lights.len() > 32 {
        return Err("Q3 world lighting supports the source 32-light mask".to_string());
    }
    let count = options.q3_lights.len() as i64;
    let initial_mask = if count == 32 {
        -1i32
    } else {
        (1i32 << count) - 1
    };
    let encode = |child: BspChild| -> i64 {
        match child {
            BspChild::Node(index) => index as i64,
            BspChild::Leaf(index) => -1 - index as i64,
        }
    };
    let mut stack_child: Vec<i64> = vec![if world.nodes.is_empty() { -1 } else { 0 }];
    let mut stack_mask: Vec<i32> = vec![initial_mask];
    let mut stack_planes: Vec<i64> = vec![(1i64 << planes.len()) - 1];
    let mut leaves: Vec<usize> = Vec::new();
    let mut surfaces: Vec<usize> = Vec::new();
    let mut masks: HashMap<usize, i32> = HashMap::new();
    while let (Some(encoded), Some(mask), Some(item_planes)) =
        (stack_child.pop(), stack_mask.pop(), stack_planes.pop())
    {
        if encoded >= 0 {
            if let Some(marks) = &marks {
                if (encoded as usize) < marks.len() && marks[encoded as usize] == 0 {
                    continue;
                }
            }
            let node = at(&world.nodes, encoded as usize)?;
            let remaining = if is_q3 {
                remaining_frustum_planes(node.bounds, planes, item_planes)
            } else if bounds_in_frustum(&node.bounds, planes) {
                Some(item_planes)
            } else {
                None
            };
            let Some(remaining) = remaining else {
                continue;
            };
            let plane = at(&world.planes, node.plane)?;
            if is_q3 {
                // `splitDlightMask` in `materials/dlight.ts` over the contracts
                // plane (f32 normal/distance): dot3 is the fround chain.
                let front = f64::from(dot3(
                    Vec3 {
                        x: plane.normal.x,
                        y: plane.normal.y,
                        z: plane.normal.z,
                    },
                    plane.normal,
                ));
                let _ = front;
                let (front_mask, back_mask) = split_dlight_mask(
                    &options.q3_lights,
                    f64::from(mask),
                    &crate::materials::fog::FogPlane {
                        normal: crate::vmath::Vec3f64 {
                            x: f64::from(plane.normal.x),
                            y: f64::from(plane.normal.y),
                            z: f64::from(plane.normal.z),
                        },
                        distance: f64::from(plane.distance),
                    },
                );
                stack_child.push(encode(node.children[1]));
                stack_child.push(encode(node.children[0]));
                stack_mask.push(back_mask);
                stack_mask.push(front_mask);
                stack_planes.push(remaining);
                stack_planes.push(remaining);
            } else {
                let front =
                    f64::from(dot3(camera.origin, plane.normal)) >= f64::from(plane.distance);
                let first = if front { 0 } else { 1 };
                stack_child.push(encode(node.children[1 - first]));
                stack_child.push(encode(node.children[first]));
                stack_mask.push(mask);
                stack_mask.push(mask);
                stack_planes.push(remaining);
                stack_planes.push(remaining);
            }
            continue;
        }
        let leaf_index = -1 - encoded;
        if !leaf_visible(leaf_index as usize) {
            continue;
        }
        let leaf = at(&world.leaves, leaf_index as usize)?;
        let in_frustum = if is_q3 {
            remaining_frustum_planes(leaf.bounds, planes, item_planes).is_some()
        } else {
            bounds_in_frustum(&leaf.bounds, planes)
        };
        if !in_frustum {
            continue;
        }
        leaves.push(leaf_index as usize);
        let range = leaf.faces;
        for i in 0..range.count {
            let member = at(&world.leaf_members, (range.first + i) as usize)?;
            if seen.mark(*member as usize) {
                surfaces.push(*member as usize);
                masks.insert(*member as usize, mask);
            }
        }
    }
    Ok(VisibleWorld {
        leaf: eye,
        leaves,
        surfaces,
        surface_dlight_masks: masks,
    })
}

/// Mark propagation in `render/scene/visibility.ts`: every leaf marked
/// visible lifts its ancestor chain.
pub fn mark_visible_ancestors(index: &AncestorIndex, leaf_visible: &[bool]) -> Vec<u8> {
    let mut marks = vec![0u8; index.node_parents.len()];
    for (leaf_index, visible) in leaf_visible.iter().enumerate() {
        if !visible {
            continue;
        }
        let mut parent = index.leaf_parents.get(leaf_index).copied().unwrap_or(-1);
        while parent >= 0 && marks[parent as usize] == 0 {
            marks[parent as usize] = 1;
            parent = index.node_parents[parent as usize];
        }
    }
    marks
}
