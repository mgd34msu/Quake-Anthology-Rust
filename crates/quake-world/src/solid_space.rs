// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 solid-space leaf-cell walk (`world/geometry/q1-solid/index.ts`).
//! Solid BSP leaf cells are derived collision geometry, not recovered
//! authored brushes. Native clipnodes remain a separate source authority.

use crate::cells::{box_cell, split_cell, ConvexCell};
use quake_contracts::math::{Bounds, Plane};
use quake_contracts::scene::{BspChild, Q1WorldGeometry};

#[path = "solidspace_goldens.rs"]
#[allow(dead_code)]
mod solidspace_goldens;

pub struct Q1SolidCell {
    pub cell: ConvexCell,
    pub leaf: u32,
    pub contents: i32,
}

pub struct Q1SolidSpace<'a> {
    pub geometry: &'a Q1WorldGeometry,
}

impl<'a> Q1SolidSpace<'a> {
    pub fn new(geometry: &'a Q1WorldGeometry) -> Self {
        Self { geometry }
    }

    /// A bounded swept shape only needs the portions of infinite leaves inside
    /// its padded envelope. Repeated leaf zero references remain separate cells.
    pub fn cells<F>(&self, envelope: &Bounds, model_index: usize, include: F) -> Vec<Q1SolidCell>
    where
        F: Fn(i32) -> bool,
    {
        let model = self
            .geometry
            .models
            .get(model_index)
            .unwrap_or_else(|| panic!("Unknown Quake model {model_index}"));
        let root = model
            .headnodes
            .first()
            .copied()
            .unwrap_or_else(|| panic!("Quake model has no drawing hull"));
        let first = if root < 0 {
            BspChild::Leaf {
                index: (-1 - root) as u32,
            }
        } else {
            BspChild::Node { index: root as u32 }
        };
        let mut cells = Vec::new();
        let mut stack: Vec<(BspChild, ConvexCell, usize)> = vec![(first, box_cell(envelope), 0)];
        while let Some((child, cell, depth)) = stack.pop() {
            if let BspChild::Leaf { index } = child {
                let leaf = self
                    .geometry
                    .leaves
                    .get(index as usize)
                    .unwrap_or_else(|| panic!("Unknown Quake solid-space leaf"));
                if include(leaf.contents) {
                    cells.push(Q1SolidCell {
                        cell,
                        leaf: index,
                        contents: leaf.contents,
                    });
                }
                continue;
            }
            if depth > self.geometry.nodes.len() {
                panic!("Cycle in Quake solid-space BSP");
            }
            let node = match child {
                BspChild::Node { index } => self.geometry.nodes.get(index as usize),
                BspChild::Leaf { .. } => None,
            };
            let plane = node
                .and_then(|node| self.geometry.planes.get(node.plane as usize))
                .map(|plane| Plane {
                    normal: plane.plane.normal,
                    distance: plane.plane.distance,
                });
            let (node, plane) = match (node, plane) {
                (Some(node), Some(plane)) => (node, plane),
                _ => panic!("Unknown Quake solid-space node/plane"),
            };
            let plane = crate::cells::FPlane::from(plane);
            let (front, back) = split_cell(&cell, plane);
            if let Some(back) = back {
                stack.push((node.children[1], back, depth + 1));
            }
            if let Some(front) = front {
                stack.push((node.children[0], front, depth + 1));
            }
        }
        cells
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use quake_contracts::math::Vec3;
    use quake_contracts::scene::{BspNode, BspPlane, Q1Leaf, Q1WorldModel};

    fn envelope() -> Bounds {
        Bounds {
            min: Vec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            max: Vec3 {
                x: 16.0,
                y: 16.0,
                z: 16.0,
            },
        }
    }

    fn two_leaf_geometry() -> Q1WorldGeometry {
        Q1WorldGeometry {
            planes: vec![BspPlane {
                plane: Plane {
                    normal: Vec3 {
                        x: 1.0,
                        y: 0.0,
                        z: 0.0,
                    },
                    distance: 8.0,
                },
                plane_type: 0,
                signbits: 0,
            }],
            nodes: vec![BspNode {
                plane: 0,
                children: [BspChild::Leaf { index: 0 }, BspChild::Leaf { index: 1 }],
            }],
            leaves: vec![
                Q1Leaf {
                    contents: -2,
                    visibility_offset: None,
                },
                Q1Leaf {
                    contents: -1,
                    visibility_offset: None,
                },
            ],
            models: vec![Q1WorldModel {
                bounds: Bounds {
                    min: Vec3 {
                        x: 0.0,
                        y: 0.0,
                        z: 0.0,
                    },
                    max: Vec3 {
                        x: 16.0,
                        y: 16.0,
                        z: 16.0,
                    },
                },
                headnodes: vec![0, 0, 0, 0],
                faces: (0, 0),
                visible_leaves: 1,
            }],
            vertices: Vec::new(),
            edges: Vec::new(),
            surface_edges: Vec::new(),
            faces: Vec::new(),
            textures: Vec::new(),
            texture_info: Vec::new(),
            visibility: Vec::new(),
            brush_list: None,
            clipnodes: Vec::new(),
        }
    }

    fn cell_summary(cell: &Q1SolidCell) -> String {
        let verts: usize = cell.cell.faces.iter().map(|f| f.vertices.len()).sum();
        format!(
            "leaf={},contents={},faces={},verts={}",
            cell.leaf,
            cell.contents,
            cell.cell.faces.len(),
            verts
        )
    }

    fn run_case(case: &solidspace_goldens::SolidspaceCase) -> Vec<(String, String)> {
        let mut out = Vec::new();
        match case.name {
            "walk" => {
                let geometry = two_leaf_geometry();
                let space = Q1SolidSpace::new(&geometry);
                let cells = space.cells(&envelope(), 0, |c| c == -2);
                out.push(("walk-solid-count".to_string(), cells.len().to_string()));
                out.push((
                    "walk-solid".to_string(),
                    cells
                        .iter()
                        .map(cell_summary)
                        .collect::<Vec<_>>()
                        .join(" || "),
                ));
                let cells = space.cells(&envelope(), 0, |c| c == -1);
                out.push(("walk-empty-count".to_string(), cells.len().to_string()));
                out.push((
                    "walk-empty".to_string(),
                    cells
                        .iter()
                        .map(cell_summary)
                        .collect::<Vec<_>>()
                        .join(" || "),
                ));
            }
            "errors" => {
                let geometry = two_leaf_geometry();
                let space = Q1SolidSpace::new(&geometry);
                out.push((
                    "error-model".to_string(),
                    catch(|| {
                        space.cells(&envelope(), 9, |_| true);
                    }),
                ));
                let mut no_hull = two_leaf_geometry();
                no_hull.models[0].headnodes = Vec::new();
                let space = Q1SolidSpace::new(&no_hull);
                out.push((
                    "error-hull".to_string(),
                    catch(|| {
                        space.cells(&envelope(), 0, |_| true);
                    }),
                ));
                let mut bad_leaf = two_leaf_geometry();
                bad_leaf.nodes[0].children =
                    [BspChild::Leaf { index: 7 }, BspChild::Leaf { index: 1 }];
                let space = Q1SolidSpace::new(&bad_leaf);
                out.push((
                    "error-leaf".to_string(),
                    catch(|| {
                        space.cells(&envelope(), 0, |_| true);
                    }),
                ));
                let mut cyclic = two_leaf_geometry();
                cyclic.nodes[0].children =
                    [BspChild::Node { index: 0 }, BspChild::Leaf { index: 1 }];
                let space = Q1SolidSpace::new(&cyclic);
                out.push((
                    "error-cycle".to_string(),
                    catch(|| {
                        space.cells(&envelope(), 0, |_| true);
                    }),
                ));
            }
            _ => panic!("unknown case {}", case.name),
        }
        out
    }

    fn catch(f: impl FnOnce()) -> String {
        match std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)) {
            Ok(()) => "no-throw".to_string(),
            Err(payload) => {
                if let Some(msg) = payload.downcast_ref::<&str>() {
                    msg.to_string()
                } else if let Some(msg) = payload.downcast_ref::<String>() {
                    msg.clone()
                } else {
                    "unknown".to_string()
                }
            }
        }
    }

    #[test]
    fn solid_space_match_oracle() {
        std::panic::set_hook(Box::new(|_| {}));
        for &case in solidspace_goldens::SOLIDSPACE_CASES {
            let got = run_case(case);
            let expected: Vec<(String, String)> = case
                .obs
                .iter()
                .map(|obs| (obs.key.to_string(), obs.value.to_string()))
                .collect();
            assert_eq!(got, expected, "solid-space case {}", case.name);
        }
    }
}
