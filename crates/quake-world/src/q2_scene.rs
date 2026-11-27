// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 scene query dispatcher (`world/collision/index.ts` over `Q2Collision`).
//! Geometry-only: the shared dispatcher traces actors only against Q1
//! geometry, so Q2 queries never run the actor loop.

use crate::q2_provider::Q2Collision;
use crate::scene_queries::BoxLeaves;
use quake_contracts::math::{Bounds, Vec3};
use quake_contracts::scene::Q2WorldGeometry;
use quake_contracts::scene_trace::{
    PointContentsQuery, PointContentsResult, TraceQuery, TraceResult,
};
use quake_core::numeric::NumericOperations;

pub struct Q2SceneQueries<'a> {
    pub collision: Q2Collision<'a>,
    numeric: NumericOperations,
}

impl<'a> Q2SceneQueries<'a> {
    pub fn new(geometry: &'a Q2WorldGeometry, numeric: NumericOperations) -> Self {
        Self {
            collision: Q2Collision::new(geometry),
            numeric,
        }
    }

    pub fn trace(&mut self, query: &TraceQuery) -> TraceResult {
        self.collision.trace(query, &self.numeric)
    }

    pub fn point_contents(&self, query: &PointContentsQuery) -> PointContentsResult {
        self.collision.point_contents(query, &self.numeric)
    }

    pub fn point_leaf(&self, point: Vec3) -> u32 {
        self.collision.point_leaf(point, 0) as u32
    }

    pub fn leaf_cluster(&self, leaf: u32) -> i32 {
        self.collision.leaf_cluster(leaf as usize)
    }

    pub fn leaf_area(&self, leaf: u32) -> i32 {
        self.collision.leaf_area(leaf as usize)
    }

    pub fn model_bounds(&self, model: usize) -> Bounds {
        self.collision.model_bounds(model)
    }

    /// `boxLeaves` + `topnode` (the world headnode is the default headnode).
    pub fn box_leaves(&self, bounds: &Bounds, limit: usize) -> BoxLeaves {
        let (leaves, topnode, overflow) = self.collision.box_leaves(bounds, limit, 0);
        BoxLeaves {
            leaves: leaves.into_iter().map(|leaf| leaf as u32).collect(),
            topnode,
            overflow,
        }
    }

    pub fn areas_connected(&self, first: u32, second: u32) -> bool {
        self.collision
            .areas_connected(first as usize, second as usize)
    }

    pub fn area_bits(&self, area: u32) -> Vec<u8> {
        self.collision.area_bits(area as i32)
    }

    /// `kind: "pvs" | "phs"` in `src/world/collision/index.ts`.
    pub fn cluster_visible(&self, from: i32, to: i32, phs: bool) -> bool {
        self.collision.cluster_visible(from, to, phs)
    }

    pub fn set_area_portal_state(&mut self, portal: i32, open: bool) {
        self.collision.set_area_portal_state(portal, open);
    }

    pub fn portal_state(&self) -> Vec<i32> {
        self.collision.portal_state()
    }

    pub fn restore_portal_state(&mut self, open: &[i32]) {
        self.collision.restore_portal_state(open);
    }
}
