// SPDX-License-Identifier: GPL-2.0-or-later
//! BSP topology and area connectivity (`world/collision/q3/topology.ts`).
//! Portal checkpoint serialization (`capturePortalCheckpoint`) is not
//! ported (needs `SaveReader`).

use crate::q3_map::CollisionMapData;
use quake_contracts::math::{vec3, Bounds, Vec3};
use quake_contracts::scene::BspPlane;
use std::cell::Cell;

fn at<T>(values: &[T], index: usize) -> &T {
    values
        .get(index)
        .unwrap_or_else(|| panic!("collision topology index {index} out of range"))
}

#[path = "q3topo_goldens.rs"]
#[allow(dead_code)]
mod q3topo_goldens;

/// `CollisionCounters` in `q3/counters.ts`.
#[derive(Default)]
pub struct CollisionCounters {
    pub c_pointcontents: Cell<i32>,
}

fn f32r(x: f64) -> f64 {
    (x as f32) as f64
}

/// `dot3` in `src/core/math.ts` (f32-rounded).
fn dot3(a: Vec3, b: Vec3) -> f64 {
    f32r(
        f32r(f32r(a.x as f64 * b.x as f64) + f32r(a.y as f64 * b.y as f64))
            + f32r(a.z as f64 * b.z as f64),
    )
}

pub struct BoxLeafList {
    pub leaves: Vec<usize>,
    pub topnode: Option<usize>,
    pub last_leaf: usize,
    pub overflowed: bool,
}

fn box_side(bounds: &Bounds, plane: &BspPlane) -> i32 {
    let normal = plane.plane.normal;
    if plane.plane_type == 0 {
        return if (plane.plane.distance as f64) <= bounds.min.x as f64 {
            1
        } else if (plane.plane.distance as f64) >= bounds.max.x as f64 {
            2
        } else {
            3
        };
    }
    if plane.plane_type == 1 {
        return if (plane.plane.distance as f64) <= bounds.min.y as f64 {
            1
        } else if (plane.plane.distance as f64) >= bounds.max.y as f64 {
            2
        } else {
            3
        };
    }
    if plane.plane_type == 2 {
        return if (plane.plane.distance as f64) <= bounds.min.z as f64 {
            1
        } else if (plane.plane.distance as f64) >= bounds.max.z as f64 {
            2
        } else {
            3
        };
    }
    let signs = plane.signbits;
    let far = if signs < 8 {
        dot3(
            normal,
            vec3(
                if signs & 1 != 0 {
                    bounds.min.x
                } else {
                    bounds.max.x
                },
                if signs & 2 != 0 {
                    bounds.min.y
                } else {
                    bounds.max.y
                },
                if signs & 4 != 0 {
                    bounds.min.z
                } else {
                    bounds.max.z
                },
            ),
        )
    } else {
        0.0
    };
    let near = if signs < 8 {
        dot3(
            normal,
            vec3(
                if signs & 1 != 0 {
                    bounds.max.x
                } else {
                    bounds.min.x
                },
                if signs & 2 != 0 {
                    bounds.max.y
                } else {
                    bounds.min.y
                },
                if signs & 4 != 0 {
                    bounds.max.z
                } else {
                    bounds.min.z
                },
            ),
        )
    } else {
        0.0
    };
    let distance = plane.plane.distance as f64;
    if far >= distance {
        if near < distance {
            3
        } else {
            1
        }
    } else if near < distance {
        2
    } else {
        0
    }
}

pub struct CollisionTopology<'a> {
    map: &'a CollisionMapData,
    counters: CollisionCounters,
    flood_valid: Cell<i32>,
    no_areas: bool,
}

impl<'a> CollisionTopology<'a> {
    pub fn new(map: &'a CollisionMapData) -> Self {
        let topology = Self {
            map,
            counters: CollisionCounters::default(),
            flood_valid: Cell::new(0),
            no_areas: false,
        };
        topology.flood_areas();
        topology
    }

    pub fn point_leafnum(&self, point: Vec3) -> i32 {
        if !point.x.is_finite() || !point.y.is_finite() || !point.z.is_finite() {
            panic!("point leaf query requires finite coordinates");
        }
        if self.map.nodes.is_empty() {
            return 0;
        }
        let mut index = 0i32;
        while index >= 0 {
            let (node_plane, children) = {
                let node = at(&self.map.nodes, index as usize);
                (node.0, node.1)
            };
            let plane = at(&self.map.planes, node_plane as usize);
            let distance = f32r(
                (if plane.plane_type == 0 {
                    point.x as f64
                } else if plane.plane_type == 1 {
                    point.y as f64
                } else if plane.plane_type == 2 {
                    point.z as f64
                } else {
                    dot3(point, plane.plane.normal)
                }) - plane.plane.distance as f64,
            );
            index = children[if distance < 0.0 { 1 } else { 0 }];
        }
        self.counters
            .c_pointcontents
            .set(self.counters.c_pointcontents.get().wrapping_add(1));
        -1 - index
    }

    pub fn box_leafnums(&self, bounds: &Bounds, max_leaves: usize) -> BoxLeafList {
        if !bounds.min.x.is_finite()
            || !bounds.min.y.is_finite()
            || !bounds.min.z.is_finite()
            || !bounds.max.x.is_finite()
            || !bounds.max.y.is_finite()
            || !bounds.max.z.is_finite()
            || bounds.min.x > bounds.max.x
            || bounds.min.y > bounds.max.y
            || bounds.min.z > bounds.max.z
        {
            panic!("box leaf query requires finite ordered bounds");
        }
        self.map
            .check_count
            .set(self.map.check_count.get().wrapping_add(1));
        let mut leaves = Vec::new();
        let mut last_leaf = 0usize;
        let mut overflowed = false;
        let topnode = self.visit_leaves(bounds, |leafnum| {
            if self.map.leaves[leafnum].cluster != -1 {
                last_leaf = leafnum;
            }
            if leaves.len() == max_leaves {
                overflowed = true;
            } else {
                leaves.push(leafnum);
            }
        });
        BoxLeafList {
            leaves,
            topnode,
            last_leaf,
            overflowed,
        }
    }

    /// `boxBrushes` in `topology.ts`: brush indexes.
    pub fn box_brushes(&self, bounds: &Bounds, max_brushes: usize) -> Vec<usize> {
        self.map
            .check_count
            .set(self.map.check_count.get().wrapping_add(1));
        let check = self.map.check_count.get();
        let mut brushes = Vec::new();
        let mut stop = false;
        self.visit_leaves(bounds, |leafnum| {
            if stop {
                return;
            }
            let leaf = &self.map.leaves[leafnum];
            for i in 0..leaf.brush_count {
                let index = self.map.leaf_brushes.at(leaf.first_brush + i) as usize;
                let brush = at(&self.map.brushes, index);
                if brush.check_count.get() == check {
                    continue;
                }
                brush.check_count.set(check);
                let brush_bounds = brush.bounds;
                if brush_bounds.min.x >= bounds.max.x
                    || brush_bounds.max.x <= bounds.min.x
                    || brush_bounds.min.y >= bounds.max.y
                    || brush_bounds.max.y <= bounds.min.y
                    || brush_bounds.min.z >= bounds.max.z
                    || brush_bounds.max.z <= bounds.min.z
                {
                    continue;
                }
                // CM_StoreBrushes stops only this leaf; the BSP walker continues
                // its siblings.
                if brushes.len() >= max_brushes {
                    stop = true;
                    return;
                }
                brushes.push(index);
            }
        });
        brushes
    }

    /// `visitLeaves` in `topology.ts`.
    pub fn visit_leaves(
        &self,
        bounds: &Bounds,
        mut store_leaf: impl FnMut(usize),
    ) -> Option<usize> {
        let mut topnode: Option<usize> = None;
        let mut pending: Vec<i32> = vec![if self.map.nodes.is_empty() { -1 } else { 0 }];
        while let Some(index) = pending.pop() {
            if index < 0 {
                store_leaf((-1 - index) as usize);
                continue;
            }
            let (node_plane, children) = {
                let node = at(&self.map.nodes, index as usize);
                (node.0, node.1)
            };
            let side = box_side(bounds, at(&self.map.planes, node_plane as usize));
            if side != 1 && side != 2 && topnode.is_none() {
                topnode = Some(index as usize);
            }
            if side != 1 {
                pending.push(children[1]);
            }
            if side != 2 {
                pending.push(children[0]);
            }
        }
        topnode
    }

    pub fn leaf_area(&self, index: usize) -> i32 {
        if (index as i32) < 0 || index >= self.map.leaves.len() {
            panic!("CM_LeafArea: bad number");
        }
        self.map.leaves[index].area
    }

    pub fn leaf_cluster(&self, index: usize) -> i32 {
        if (index as i32) < 0 || index >= self.map.leaves.len() {
            panic!("CM_LeafCluster: bad number");
        }
        self.map.leaves[index].cluster
    }

    /// `clusterPVS` byteAt.
    pub fn cluster_byte(&self, cluster: i32, offset: usize) -> u8 {
        let base = match self.map.visibility_row_bytes {
            None => 0,
            Some(row_bytes) => {
                if cluster < 0 || cluster >= self.map.cluster_count {
                    0
                } else {
                    (cluster as usize) * (row_bytes as usize)
                }
            }
        };
        *self.map.visibility.get(base + offset).unwrap_or_else(|| {
            panic!(
                "PVS byte {} outside stored visibility allocation of {} bytes",
                base + offset,
                self.map.visibility.len()
            )
        })
    }

    pub fn cluster_visible(&self, from: i32, to: i32) -> bool {
        if to < 0 || to >= self.map.cluster_count {
            return false;
        }
        let byte = self.cluster_byte(from, (to as usize) >> 3);
        byte & (1 << (to & 7)) != 0
    }

    pub fn set_no_areas(&mut self, enabled: bool) {
        self.no_areas = enabled;
    }

    /// `capturePortalCheckpoint` in `q3/topology.ts`.
    pub fn capture_portal_checkpoint(&self) -> serde_json::Value {
        serde_json::json!({
            "version": 1,
            "floodValid": self.flood_valid.get(),
            "noAreas": self.no_areas,
            "areas": self
                .map
                .areas
                .iter()
                .map(|area| serde_json::json!({
                    "flood": area.flood.get(),
                    "floodValid": area.flood_valid.get(),
                }))
                .collect::<Vec<_>>(),
            "portals": self.map.portals.iter().map(|portal| serde_json::Value::from(portal.get())).collect::<Vec<_>>(),
        })
    }

    /// `restorePortalCheckpoint` in `q3/topology.ts`.
    pub fn restore_portal_checkpoint(&mut self, value: &serde_json::Value) {
        use quake_persistence::save_value::SaveReader;
        let reader = SaveReader::with_path(value, "q3.collision.portals");
        reader
            .field("version")
            .and_then(|version| {
                let expected: i64 = 1;
                version.literal_i64(expected)
            })
            .unwrap_or_else(|err| panic!("{err:?}"));
        let word =
            |field: SaveReader| -> Result<i32, quake_persistence::save_value::SaveFormatError> {
                let value = field.integer(-0x8000_0000)?;
                if value > 0x7fff_ffff {
                    return field.fail("expected a signed 32-bit source word");
                }
                Ok(value as i32)
            };
        let flood_valid = word(
            reader
                .field("floodValid")
                .unwrap_or_else(|err| panic!("{err:?}")),
        )
        .unwrap_or_else(|err| panic!("{err:?}"));
        let no_areas = reader
            .field("noAreas")
            .and_then(|field| field.boolean())
            .unwrap_or_else(|err| panic!("{err:?}"));
        let areas = reader
            .field("areas")
            .and_then(|field| {
                field.list(|area| {
                    Ok((
                        word(area.field("flood").unwrap_or_else(|err| panic!("{err:?}")))?,
                        word(
                            area.field("floodValid")
                                .unwrap_or_else(|err| panic!("{err:?}")),
                        )?,
                    ))
                })
            })
            .unwrap_or_else(|err| panic!("{err:?}"));
        let portals = reader
            .field("portals")
            .and_then(|field| field.list(word))
            .unwrap_or_else(|err| panic!("{err:?}"));
        let area_count = self.map.areas.len();
        if areas.len() != area_count || portals.len() != area_count * area_count {
            panic!("portal checkpoint belongs to another area table");
        }
        for first in 0..area_count {
            for second in first + 1..area_count {
                if portals[first * area_count + second] != portals[second * area_count + first] {
                    panic!("asymmetric source portal references");
                }
            }
        }
        for (index, (flood, flood_valid)) in areas.iter().enumerate() {
            let target = &self.map.areas[index];
            target.flood.set(*flood);
            target.flood_valid.set(*flood_valid);
        }
        for (index, count) in portals.iter().enumerate() {
            self.map.portals[index].set(*count);
        }
        self.flood_valid.set(flood_valid);
        self.no_areas = no_areas;
    }

    pub fn adjust_area_portal_state(&self, area1: i32, area2: i32, open: bool) {
        if area1 < 0 || area2 < 0 {
            return;
        }
        let area_count = self.map.areas.len() as i32;
        if area1 >= area_count || area2 >= area_count {
            panic!("CM_ChangeAreaPortalState: bad area number");
        }
        let count = area_count as usize;
        let (i1, i2) = (
            (area1 as usize) * count + area2 as usize,
            (area2 as usize) * count + area1 as usize,
        );
        let amount = if open { 1 } else { -1 };
        self.map.portals[i1].set(self.map.portals[i1].get().wrapping_add(amount));
        self.map.portals[i2].set(self.map.portals[i2].get().wrapping_add(amount));
        if !open && self.map.portals[i2].get() < 0 {
            panic!("CM_AdjustAreaPortalState: negative reference count");
        }
        self.flood_areas();
    }

    fn flood_areas(&self) {
        let valid = self.flood_valid.get().wrapping_add(1);
        self.flood_valid.set(valid);
        let area_count = self.map.areas.len();
        let mut flood = 0i32;
        for area in 0..area_count {
            if self.map.areas[area].flood_valid.get() == valid {
                continue;
            }
            flood += 1;
            let mut pending = vec![area];
            while let Some(current) = pending.pop() {
                let cell = &self.map.areas[current];
                if cell.flood_valid.get() == valid {
                    if cell.flood.get() != flood {
                        panic!("FloodArea_r: reflooded");
                    }
                    continue;
                }
                cell.flood.set(flood);
                cell.flood_valid.set(valid);
                for adjacent in (0..area_count).rev() {
                    if self.map.portals[current * area_count + adjacent].get() > 0 {
                        pending.push(adjacent);
                    }
                }
            }
        }
    }

    pub fn areas_connected(&self, area1: i32, area2: i32) -> bool {
        if self.no_areas {
            return true;
        }
        if area1 < 0 || area2 < 0 {
            return false;
        }
        let area_count = self.map.areas.len() as i32;
        if area1 >= area_count || area2 >= area_count {
            panic!("area >= cm.numAreas");
        }
        self.map.areas[area1 as usize].flood.get() == self.map.areas[area2 as usize].flood.get()
    }

    pub fn area_bits(&self, area: i32, buffer: &mut [u8]) {
        let bytes = (self.map.areas.len() + 7) >> 3;
        if buffer.len() < bytes {
            panic!("area bits need {bytes} bytes");
        }
        if self.no_areas || area == -1 {
            buffer[..bytes].fill(255);
            return;
        }
        if (area as usize) >= self.map.areas.len() {
            panic!("invalid area {area}");
        }
        let flood = self.map.areas[area as usize].flood.get();
        for other in 0..self.map.areas.len() {
            if self.map.areas[other].flood.get() != flood {
                continue;
            }
            buffer[other >> 3] |= 1 << (other & 7);
        }
    }

    /// Shared `CollisionCounters` c_pointcontents (same value `CollisionWorld`
    /// reads through its counters object in the TypeScript).
    pub fn c_pointcontents(&self) -> i32 {
        self.counters.c_pointcontents.get()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use quake_contracts::math::{vec3, Plane};
    use quake_contracts::scene::{
        BspChild, BspNode, BspPlane, Q3BspBrush, Q3BspBrushSide, Q3BspLeaf, Q3BspModel,
        Q3BspShader, Q3BspVisibility, Q3WorldGeometry,
    };

    /// Oracle geometry from `/tmp/q3topo_golden.ts`.
    fn geometry() -> Q3WorldGeometry {
        let plane = |normal: Vec3, distance: i32, plane_type: i32| BspPlane {
            plane: Plane {
                normal,
                distance: distance as f32,
            },
            plane_type,
            signbits: 0,
        };
        let envelope = Bounds {
            min: vec3(-8.0, -8.0, -8.0),
            max: vec3(8.0, 8.0, 8.0),
        };
        Q3WorldGeometry {
            entities: String::new(),
            shaders: vec![Q3BspShader {
                name: "bspbrick".to_string(),
                surface_flags: 0,
                content_flags: 1,
            }],
            planes: vec![
                plane(vec3(1.0, 0.0, 0.0), 2, 0),
                plane(vec3(-1.0, 0.0, 0.0), 2, 3),
                plane(vec3(0.0, 1.0, 0.0), 2, 1),
                plane(vec3(0.0, -1.0, 0.0), 2, 4),
                plane(vec3(0.0, 0.0, 1.0), 2, 2),
                plane(vec3(0.0, 0.0, -1.0), 2, 5),
            ],
            nodes: vec![BspNode {
                plane: 0,
                children: [BspChild::Leaf { index: 0 }, BspChild::Leaf { index: 1 }],
            }],
            leaves: vec![
                Q3BspLeaf {
                    cluster: 0,
                    area: 1,
                    bounds: envelope,
                    surfaces: (0, 0),
                    brushes: (0, 1),
                },
                Q3BspLeaf {
                    cluster: 1,
                    area: 2,
                    bounds: envelope,
                    surfaces: (0, 0),
                    brushes: (0, 0),
                },
            ],
            leaf_surfaces: vec![],
            leaf_brushes: vec![0],
            models: vec![Q3BspModel {
                bounds: envelope,
                surfaces: (0, 0),
                brushes: (0, 0),
            }],
            brushes: vec![Q3BspBrush {
                sides: (0, 6),
                shader: 0,
            }],
            brush_sides: vec![
                Q3BspBrushSide {
                    plane: 0,
                    shader: 0,
                },
                Q3BspBrushSide {
                    plane: 1,
                    shader: 0,
                },
                Q3BspBrushSide {
                    plane: 2,
                    shader: 0,
                },
                Q3BspBrushSide {
                    plane: 3,
                    shader: 0,
                },
                Q3BspBrushSide {
                    plane: 4,
                    shader: 0,
                },
                Q3BspBrushSide {
                    plane: 5,
                    shader: 0,
                },
            ],
            vertices: vec![],
            indices: vec![],
            surfaces: vec![],
            visibility: Some(Q3BspVisibility {
                cluster_count: 2,
                bytes_per_cluster: 1,
                bits: vec![0b1010],
            }),
        }
    }

    #[test]
    fn q3_topology_match_oracle() {
        let geometry = geometry();
        let map = crate::q3_map::decoded_collision_map(&geometry);
        let topology = CollisionTopology::new(&map);
        let mut got = Vec::new();
        got.push((
            "point-leaf-pos".to_string(),
            topology.point_leafnum(vec3(8.0, 0.0, 0.0)).to_string(),
        ));
        got.push((
            "point-leaf-neg".to_string(),
            topology.point_leafnum(vec3(-8.0, 0.0, 0.0)).to_string(),
        ));
        let leaves = topology.box_leafnums(
            &Bounds {
                min: vec3(-4.0, -4.0, -4.0),
                max: vec3(4.0, 4.0, 4.0),
            },
            1024,
        );
        got.push((
            "box-leaves".to_string(),
            format!(
                "{}|top={}|last={}|ov={}",
                leaves
                    .leaves
                    .iter()
                    .map(|leaf| leaf.to_string())
                    .collect::<Vec<_>>()
                    .join(","),
                leaves
                    .topnode
                    .map_or("null".to_string(), |top| top.to_string()),
                leaves.last_leaf,
                leaves.overflowed
            ),
        ));
        let brushes = topology.box_brushes(
            &Bounds {
                min: vec3(-4.0, -4.0, -4.0),
                max: vec3(4.0, 4.0, 4.0),
            },
            1024,
        );
        got.push((
            "box-brushes".to_string(),
            format!(
                "{}:{}",
                brushes.len(),
                brushes
                    .iter()
                    .map(|index| map.brushes[*index].contents.to_string())
                    .collect::<Vec<_>>()
                    .join(",")
            ),
        ));
        let outside = topology.box_brushes(
            &Bounds {
                min: vec3(4.0, 4.0, 4.0),
                max: vec3(8.0, 8.0, 8.0),
            },
            1024,
        );
        got.push(("box-brushes-out".to_string(), outside.len().to_string()));
        got.push(("leaf-area".to_string(), topology.leaf_area(1).to_string()));
        got.push((
            "leaf-cluster".to_string(),
            topology.leaf_cluster(1).to_string(),
        ));
        got.push((
            "cluster-visible-0-1".to_string(),
            topology.cluster_visible(0, 1).to_string(),
        ));
        got.push((
            "cluster-visible-0-0".to_string(),
            topology.cluster_visible(0, 0).to_string(),
        ));
        got.push((
            "areas-connected".to_string(),
            topology.areas_connected(1, 2).to_string(),
        ));
        let mut bits = vec![0u8; (map.areas.len() + 7) >> 3];
        topology.area_bits(1, &mut bits);
        got.push((
            "area-bits".to_string(),
            bits.iter()
                .map(|b| b.to_string())
                .collect::<Vec<_>>()
                .join(","),
        ));
        let expected: Vec<(String, String)> = q3topo_goldens::Q3TOPO_CASES[0]
            .obs
            .iter()
            .map(|obs| (obs.key.to_string(), obs.value.to_string()))
            .collect();
        assert_eq!(got, expected, "q3topo case");
    }
}
