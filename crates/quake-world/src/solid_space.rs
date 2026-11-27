// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 solid-space leaf-cell walk (`world/geometry/q1-solid/index.ts`).
//! Solid BSP leaf cells are derived collision geometry, not recovered
//! authored brushes. Native clipnodes remain a separate source authority.

use crate::cells::{box_cell, split_cell, ConvexCell};
use quake_contracts::math::{Bounds, Plane};
use quake_contracts::scene::{BspChild, Q1WorldGeometry};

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
