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
