// SPDX-License-Identifier: GPL-2.0-or-later
//! Dispatcher (`world/collision/q3/index.ts`): the `Q3Collision` scene
//! queries over `CollisionWorld`, plus the shared map cvars
//! (`q3/settings.ts`) stored from `CollisionWorld.bindSettings`
//! (`world.ts`) via [`Q3Collision::bind_collision_settings`].

use crate::collision2::CollisionFamily;
use crate::q3_world::{CollisionWorld, TraceQuery, TraceShape};
use quake_contracts::math::{Bounds, Plane, Vec3};
use quake_contracts::scene_trace::{
    PointContentsQuery, PointContentsResult, QueryTarget, TraceContact, TraceFields, TraceHit,
    TraceQuery as ContractTraceQuery, TraceResult,
};
use std::cell::RefCell;
use std::collections::HashMap;

/// Owned snapshot of `CollisionMapSettings`
/// (`world/collision/q3/settings.ts`): the `cm_noAreas` /
/// `cm_noCurves` / `cm_playerCurveClip` values bound with
/// `CollisionWorld.bindSettings` (`world.ts`). The host registers the
/// cvars (`CollisionMapSettings.registerMap()` in TS, snapshot-map
/// form in Rust) before binding, as `SharedSceneQueries`
/// (`world/collision/index.ts`) does through
/// `bindCollisionSettings`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CollisionMapSettings {
    pub no_areas: bool,
    pub no_curves: bool,
    pub player_curve_clip: bool,
}

impl Default for CollisionMapSettings {
    /// The registered cvar defaults (`cm_noAreas 0`,
    /// `cm_noCurves 0`, `cm_playerCurveClip 1`).
    fn default() -> Self {
        Self {
            no_areas: false,
            no_curves: false,
            player_curve_clip: true,
        }
    }
}

pub struct Q3Collision<'a> {
    world: CollisionWorld<'a>,
    /// `Q3Collision.pvs_phs_cache` equivalent for cluster pairs.
    phs_cache: RefCell<HashMap<i32, Vec<u8>>>,
    /// `CollisionWorld.#settings` equivalent for a bound world: the
    /// last snapshot passed to [`Q3Collision::bind_collision_settings`].
    settings: RefCell<Option<CollisionMapSettings>>,
}

impl<'a> Q3Collision<'a> {
    /// `createQ3Collision` in `q3/index.ts` (decoded map expected):
    /// `Q3Collision::from_world(CollisionWorld::new(&map))`.
    pub fn from_world(world: CollisionWorld<'a>) -> Self {
        Self {
            world,
            phs_cache: RefCell::new(HashMap::new()),
            settings: RefCell::new(None),
        }
    }

    pub fn new(map: &'a crate::q3_map::CollisionMapData) -> Self {
        Self {
            world: CollisionWorld::new(map),
            phs_cache: RefCell::new(HashMap::new()),
            settings: RefCell::new(None),
        }
    }

    pub fn world(&self) -> &CollisionWorld<'a> {
        &self.world
    }

    /// `CollisionWorld.bindSettings` (`world/collision/q3/world.ts`):
    /// stores the bound `CollisionMapSettings` for later traces,
    /// areas and bits. Per-query `curves` / `playerCurveClip` flags
    /// still apply on top of this global gate (see [`Q3Collision::trace`]).
    pub fn bind_collision_settings(&self, settings: CollisionMapSettings) {
        let mut stored = self.settings.borrow_mut();
        *stored = Some(settings);
    }

    /// The snapshot last passed to [`Q3Collision::bind_collision_settings`],
    /// or `None` while unbound (TS `CollisionWorld.#settings === null`).
    pub fn bound_collision_settings(&self) -> Option<CollisionMapSettings> {
        self.settings.borrow().clone()
    }

    /// Global gate applied over the per-query curve flags, matching the
    /// `CollisionWorld.#settings` checks in `world.ts` (`#trace`):
    /// curves are off when the per-query flag is off or `noCurves` is
    /// set; point-through-patch clip is off when the per-query flag is
    /// off or `playerCurveClip` is cleared.
    fn effective_curve_flags(&self, curves: bool, player_curve_clip: bool) -> (bool, bool) {
        let stored = self.settings.borrow();
        if let Some(settings) = stored.as_ref() {
            (
                curves && !settings.no_curves,
                player_curve_clip && settings.player_curve_clip,
            )
        } else {
            (curves, player_curve_clip)
        }
    }

    /// Bound `cm_noAreas` (`CollisionWorld.#settings?.noAreas` in
    /// `world.ts`), used as the override for area queries.
    fn bound_no_areas(&self) -> Option<bool> {
        self.settings
            .borrow()
            .as_ref()
            .map(|settings| settings.no_areas)
    }

    pub fn point_leaf(&self, point: Vec3) -> i32 {
        self.world.point_leafnum(point)
    }

    pub fn leaf_area(&self, index: i32) -> i32 {
        self.world.leaf_area(index as usize)
    }

    pub fn leaf_cluster(&self, index: i32) -> i32 {
        self.world.leaf_cluster(index as usize)
    }

    pub fn model_bounds(&self, index: usize) -> Bounds {
        self.world.model_bounds(index)
    }

    pub fn box_leaves(&self, bounds: &Bounds, limit: usize) -> LeafQueryResult {
        let result = self.world.box_leafnums(bounds, limit);
        LeafQueryResult {
            leaves: result.leaves,
            topnode: result.topnode,
            overflowed: result.overflowed,
        }
    }

    pub fn areas_connected(&self, first: i32, second: i32) -> bool {
        if let Some(true) = self.bound_no_areas() {
            return true;
        }
        // `CollisionWorld.areasConnected` passes the bound `noAreas`
        // override through to topology; the topology flag on this
        // world is always false (no setter is exposed), so delegating
        // a bound `false` (or unbound) matches that override.
        self.world.areas_connected(first, second)
    }

    pub fn area_bits(&self, area: i32) -> Vec<u8> {
        let count = self.world.area_count() as usize;
        let mut buffer = vec![0u8; (count + 7) >> 3];
        if let Some(true) = self.bound_no_areas() {
            buffer.fill(0xFF);
            return buffer;
        }
        self.world.area_bits(area, &mut buffer);
        buffer
    }

    pub fn cluster_visible(&self, from: i32, to: i32, phs: bool) -> bool {
        if !phs {
            return self.world.cluster_visible(from, to);
        }
        if to < 0 || to >= self.world.cluster_count() {
            return false;
        }
        let count = self.world.cluster_count() as usize;
        if let Some(row) = self.phs_cache.borrow().get(&from) {
            return row[to as usize >> 3] & (1 << (to & 7)) != 0;
        }
        let row_len = (count + 7) >> 3;
        let mut row = vec![0u8; row_len];
        let from_row = self.world.cluster_byte_row(from);
        row[..row_len.min(from_row.len())]
            .copy_from_slice(&from_row[..row_len.min(from_row.len())]);
        for cluster in 0..count {
            if !self.world.cluster_visible(from, cluster as i32) {
                continue;
            }
            let adjacent = self.world.cluster_byte_row(cluster as i32);
            for i in 0..row_len.min(adjacent.len()) {
                row[i] |= adjacent[i];
            }
        }
        let visible = row[to as usize >> 3] & (1 << (to & 7)) != 0;
        self.phs_cache.borrow_mut().insert(from, row);
        visible
    }

    pub fn adjust_area_portal_state(&self, first: i32, second: i32, open: bool) {
        self.world.adjust_area_portal_state(first, second, open);
    }

    pub fn point_contents(&self, query: &PointContentsQuery) -> PointContentsResult {
        match &query.target {
            QueryTarget::World => PointContentsResult::Q3 {
                contents: self.world.point_contents_model(query.point, 0),
            },
            QueryTarget::Model {
                model,
                origin,
                angles,
            } => PointContentsResult::Q3 {
                contents: self.world.transformed_point_contents(
                    query.point,
                    *model as i32,
                    *origin,
                    *angles,
                ),
            },
        }
    }

    pub fn trace(&self, query: &ContractTraceQuery) -> TraceResult {
        let (target, model) = match &query.target {
            QueryTarget::World => (query_target_none(), 0i32),
            QueryTarget::Model {
                model,
                origin,
                angles,
            } => (Some((*origin, *angles)), *model as i32),
        };
        let (mask, curves, player_curve_clip) = policy_mask_and_flags(&query.policy);
        let (curves, player_curve_clip) = self.effective_curve_flags(curves, player_curve_clip);
        let shape = match query.shape {
            quake_contracts::scene_trace::TraceShape::Point => TraceShape::Point,
            quake_contracts::scene_trace::TraceShape::Box { bounds } => TraceShape::Box {
                mins: bounds.min,
                maxs: bounds.max,
            },
            quake_contracts::scene_trace::TraceShape::Capsule { bounds } => TraceShape::Capsule {
                mins: bounds.min,
                maxs: bounds.max,
            },
        };
        let local = TraceQuery {
            start: query.start,
            end: query.end,
            shape,
            mask,
            model_index: Some(model),
            curves: Some(curves),
            player_curve_clip: Some(player_curve_clip),
        };
        let result = match target {
            None => self.world.trace_source(&local),
            Some((origin, angles)) => self.world.transformed_trace_source(&local, origin, angles),
        };
        let view = crate::q3_world::source_trace_view(&result);
        let contact = match view.contact {
            crate::q3_world::TraceContact::Plane(plane) => TraceContact::Plane { plane },
            crate::q3_world::TraceContact::None => TraceContact::None,
        };
        let fields = TraceFields {
            fraction: result.fraction as f32,
            end: result.end,
            start_solid: result.start_solid,
            all_solid: result.all_solid,
            contact,
            hit: if result.fraction < 1.0 || result.start_solid {
                TraceHit::World {
                    model: model as u32,
                }
            } else {
                TraceHit::None
            },
        };
        TraceResult::Q3 {
            fields,
            contents: result.contents,
            surface_flags: result.surface_flags,
            source_plane: quake_contracts::scene::BspPlane {
                plane: Plane {
                    normal: result.plane.normal,
                    distance: result.plane.distance,
                },
                plane_type: result.plane.plane_type,
                signbits: result.plane.signbits,
            },
        }
    }

    /// `traceMedia` in `world/collision/q3/index.ts`.
    pub fn trace_media(
        &self,
        query: &ContractTraceQuery,
        fraction: f32,
    ) -> crate::media::TraceMedia {
        let model = match &query.target {
            QueryTarget::World => 0i32,
            QueryTarget::Model { model, .. } => *model as i32,
        };
        let (mask, _, _) = policy_mask_and_flags(&query.policy);
        let shape = match query.shape {
            quake_contracts::scene_trace::TraceShape::Point => TraceShape::Point,
            quake_contracts::scene_trace::TraceShape::Box { bounds } => TraceShape::Box {
                mins: bounds.min,
                maxs: bounds.max,
            },
            quake_contracts::scene_trace::TraceShape::Capsule { bounds } => TraceShape::Capsule {
                mins: bounds.min,
                maxs: bounds.max,
            },
        };
        let local = TraceQuery {
            start: query.start,
            end: query.end,
            shape,
            mask,
            model_index: Some(model),
            curves: None,
            player_curve_clip: None,
        };
        self.world.trace_media(&local, fraction)
    }
}

fn query_target_none() -> Option<(Vec3, Vec3)> {
    None
}

fn policy_mask_and_flags(policy: &quake_contracts::scene_trace::TracePolicy) -> (i32, bool, bool) {
    match policy {
        quake_contracts::scene_trace::TracePolicy::Q3 {
            contents_mask,
            curves,
            player_curve_clip,
        } => (*contents_mask, *curves, *player_curve_clip),
        quake_contracts::scene_trace::TracePolicy::Q2 { contents_mask, .. } => {
            let converted = crate::collision2::geometry_mask(
                crate::collision2::TracePolicy::Q2 {
                    contents_mask: *contents_mask,
                },
                CollisionFamily::Q3,
            );
            (converted, true, true)
        }
        quake_contracts::scene_trace::TracePolicy::Q1 { .. } => {
            let converted = crate::collision2::geometry_mask(
                crate::collision2::TracePolicy::Q1,
                CollisionFamily::Q3,
            );
            (converted, true, true)
        }
    }
}

pub struct LeafQueryResult {
    pub leaves: Vec<usize>,
    pub topnode: Option<usize>,
    pub overflowed: bool,
}
