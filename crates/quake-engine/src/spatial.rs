// SPDX-License-Identifier: GPL-2.0-or-later
//! Unified spatial & collision world.
//!
//! Indexes planar convex brushes, pre-expanded BSP clipnode hulls (`hulls[0..2]`
//! with `hull.clip_mins - mins` Minkowski offset), subdivided quadratic Bezier
//! `PatchCollide` surfaces (`quake_world::q3_patch::generate_patch_collide`),
//! transformed/rotated inline submodels with arbitrary pivot, dynamic AABB
//! entities, area portals, `aim_assist` (`PF_aim`), and 4-corner full-extent
//! `check_bottom` inside ONE single world structure.

use std::collections::VecDeque;

use quake_core::math::{add3, angle_vectors, dot3, length3, normalize3_or_zero, scale3, sub3};
use quake_world::collision::{hull_point_contents, trace_point, Q1Hull};
use quake_world::q3_patch::{
    generate_patch_collide, position_in_patch, trace_patch_max, PatchCollide, PatchShape,
};

use crate::contracts::{
    vec3, Bounds, ContentMask, EntityId, Plane, SpatialQuery, SurfaceFlags, TraceOutcome,
    TraceProfile, TraceShape, Vec3,
};

const DIST_EPSILON: f32 = 0.03125;

/// Single halfspace plane of a convex planar brush.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BrushSide {
    pub plane: Plane,
    pub surface_flags: SurfaceFlags,
}

/// Convex planar brush volume (`dot(p, n) <= distance` for every side).
#[derive(Clone, Debug, PartialEq)]
pub struct PlanarBrush {
    pub sides: Vec<BrushSide>,
    pub bounds: Bounds,
    pub contents: ContentMask,
    pub area: Option<usize>,
}

impl PlanarBrush {
    /// Constructs an axis-aligned convex brush spanning `mins..maxs`.
    pub fn from_aabb(
        mins: Vec3,
        maxs: Vec3,
        contents: ContentMask,
        surface_flags: SurfaceFlags,
    ) -> Self {
        let sides = vec![
            BrushSide {
                plane: Plane {
                    normal: vec3(1.0, 0.0, 0.0),
                    distance: maxs.x,
                },
                surface_flags,
            },
            BrushSide {
                plane: Plane {
                    normal: vec3(-1.0, 0.0, 0.0),
                    distance: -mins.x,
                },
                surface_flags,
            },
            BrushSide {
                plane: Plane {
                    normal: vec3(0.0, 1.0, 0.0),
                    distance: maxs.y,
                },
                surface_flags,
            },
            BrushSide {
                plane: Plane {
                    normal: vec3(0.0, -1.0, 0.0),
                    distance: -mins.y,
                },
                surface_flags,
            },
            BrushSide {
                plane: Plane {
                    normal: vec3(0.0, 0.0, 1.0),
                    distance: maxs.z,
                },
                surface_flags,
            },
            BrushSide {
                plane: Plane {
                    normal: vec3(0.0, 0.0, -1.0),
                    distance: -mins.z,
                },
                surface_flags,
            },
        ];
        Self {
            sides,
            bounds: Bounds {
                min: mins,
                max: maxs,
            },
            contents,
            area: None,
        }
    }

    /// Constructs a convex brush from explicit outward planes and bounding box.
    pub fn from_sides(sides: Vec<BrushSide>, bounds: Bounds, contents: ContentMask) -> Self {
        Self {
            sides,
            bounds,
            contents,
            area: None,
        }
    }

    pub fn with_area(mut self, area: Option<usize>) -> Self {
        self.area = area;
        self
    }

    pub fn contains_point(&self, point: Vec3) -> bool {
        if point.x < self.bounds.min.x
            || point.x > self.bounds.max.x
            || point.y < self.bounds.min.y
            || point.y > self.bounds.max.y
            || point.z < self.bounds.min.z
            || point.z > self.bounds.max.z
        {
            return false;
        }
        self.sides
            .iter()
            .all(|s| dot3(point, s.plane.normal) <= s.plane.distance)
    }
}

/// Subdivided quadratic Bezier patch collision surface (`cm_patch.c`).
pub struct PatchSurface {
    pub collide: PatchCollide,
    pub contents: ContentMask,
    pub surface_flags: SurfaceFlags,
    pub area: Option<usize>,
}

impl PatchSurface {
    /// Subdivides a `width x height` quadratic Bezier control mesh via
    /// `quake_world::q3_patch::generate_patch_collide`.
    pub fn from_bezier(
        width: usize,
        height: usize,
        control_points: &[Vec3],
        contents: ContentMask,
        surface_flags: SurfaceFlags,
    ) -> Self {
        Self {
            collide: generate_patch_collide(width, height, control_points),
            contents,
            surface_flags,
            area: None,
        }
    }

    pub fn with_area(mut self, area: Option<usize>) -> Self {
        self.area = area;
        self
    }
}

/// Pre-expanded BSP clipnode hull trio (`hulls[0..2]`).
#[derive(Clone, Debug)]
pub struct PreExpandedHullSet {
    pub hulls: [Option<Q1Hull>; 3],
    pub surface_flags: SurfaceFlags,
    pub area: Option<usize>,
}

impl PreExpandedHullSet {
    pub fn new(hulls: [Option<Q1Hull>; 3], surface_flags: SurfaceFlags) -> Self {
        Self {
            hulls,
            surface_flags,
            area: None,
        }
    }

    /// Selects hull index per `WinQuake/world.c:147-153`:
    /// `size.x < 3 -> 0`, `size.x <= 32 -> 1`, else `2`.
    pub fn select_hull(&self, shape: &TraceShape) -> Option<&Q1Hull> {
        let index = match *shape {
            TraceShape::PreExpandedHull {
                hull_index: Some(idx),
                ..
            } => idx.min(2),
            TraceShape::Point => 0,
            TraceShape::Aabb { mins, maxs }
            | TraceShape::Capsule { mins, maxs }
            | TraceShape::PreExpandedHull {
                hull_index: None,
                mins,
                maxs,
            } => {
                let size_x = maxs.x - mins.x;
                if size_x < 3.0 {
                    0
                } else if size_x <= 32.0 {
                    1
                } else {
                    2
                }
            }
        };
        self.hulls[index]
            .as_ref()
            .or_else(|| self.hulls[0].as_ref())
    }
}

/// Transformed/rotated inline BSP submodel (doors, plats, trains, rotating brushes).
pub struct InlineSubmodel {
    pub id: usize,
    pub entity: EntityId,
    pub origin: Vec3,
    pub angles: Vec3,
    /// Local pivot around which `angles` rotates (zero for standard `CM_TransformedBoxTrace`,
    /// non-zero for Hipnotic `info_rotate` / `func_rotate_*`).
    pub pivot: Vec3,
    pub brushes: Vec<PlanarBrush>,
    pub patches: Vec<PatchSurface>,
    pub hulls: Option<PreExpandedHullSet>,
    pub local_bounds: Bounds,
    pub solid: bool,
    pub owner: Option<EntityId>,
    pub area: Option<usize>,
}

impl InlineSubmodel {
    pub fn new(id: usize, entity: EntityId, origin: Vec3, angles: Vec3, pivot: Vec3) -> Self {
        Self {
            id,
            entity,
            origin,
            angles,
            pivot,
            brushes: Vec::new(),
            patches: Vec::new(),
            hulls: None,
            local_bounds: Bounds {
                min: vec3(0.0, 0.0, 0.0),
                max: vec3(0.0, 0.0, 0.0),
            },
            solid: true,
            owner: None,
            area: None,
        }
    }

    pub fn add_brush(&mut self, brush: PlanarBrush) {
        self.expand_local_bounds(brush.bounds);
        self.brushes.push(brush);
    }

    pub fn add_patch(&mut self, patch: PatchSurface) {
        self.expand_local_bounds(patch.collide.bounds);
        self.patches.push(patch);
    }

    pub fn set_hulls(&mut self, hulls: PreExpandedHullSet, local_bounds: Bounds) {
        self.expand_local_bounds(local_bounds);
        self.hulls = Some(hulls);
    }

    fn expand_local_bounds(&mut self, b: Bounds) {
        if self.brushes.is_empty() && self.patches.is_empty() && self.hulls.is_none() {
            self.local_bounds = b;
            return;
        }
        self.local_bounds.min = vec3(
            self.local_bounds.min.x.min(b.min.x),
            self.local_bounds.min.y.min(b.min.y),
            self.local_bounds.min.z.min(b.min.z),
        );
        self.local_bounds.max = vec3(
            self.local_bounds.max.x.max(b.max.x),
            self.local_bounds.max.y.max(b.max.y),
            self.local_bounds.max.z.max(b.max.z),
        );
    }

    /// World-space bounding box enclosing all 8 transformed corners of `local_bounds`.
    pub fn world_bounds(&self) -> Bounds {
        let lb = self.local_bounds;
        let corners = [
            vec3(lb.min.x, lb.min.y, lb.min.z),
            vec3(lb.max.x, lb.min.y, lb.min.z),
            vec3(lb.min.x, lb.max.y, lb.min.z),
            vec3(lb.max.x, lb.max.y, lb.min.z),
            vec3(lb.min.x, lb.min.y, lb.max.z),
            vec3(lb.max.x, lb.min.y, lb.max.z),
            vec3(lb.min.x, lb.max.y, lb.max.z),
            vec3(lb.max.x, lb.max.y, lb.max.z),
        ];
        let mut wmin = vec3(f32::INFINITY, f32::INFINITY, f32::INFINITY);
        let mut wmax = vec3(f32::NEG_INFINITY, f32::NEG_INFINITY, f32::NEG_INFINITY);
        for c in corners {
            let wc = local_to_world_point(c, self.origin, self.angles, self.pivot);
            wmin.x = wmin.x.min(wc.x);
            wmin.y = wmin.y.min(wc.y);
            wmin.z = wmin.z.min(wc.z);
            wmax.x = wmax.x.max(wc.x);
            wmax.y = wmax.y.max(wc.y);
            wmax.z = wmax.z.max(wc.z);
        }
        Bounds {
            min: wmin,
            max: wmax,
        }
    }
}

/// Dynamic entity represented by an axis-aligned bounding box.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DynamicEntity {
    pub id: EntityId,
    pub origin: Vec3,
    pub mins: Vec3,
    pub maxs: Vec3,
    pub contents: ContentMask,
    pub surface_flags: SurfaceFlags,
    pub owner: Option<EntityId>,
    pub is_bsp: bool,
    pub solid: bool,
    pub aim_eligible: bool,
    pub area: Option<usize>,
}

impl DynamicEntity {
    pub fn world_bounds(&self) -> Bounds {
        Bounds {
            min: add3(self.origin, self.mins),
            max: add3(self.origin, self.maxs),
        }
    }
}

/// Portal connecting two BSP visibility/collision areas (`cmodel.c`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AreaPortal {
    pub area_a: usize,
    pub area_b: usize,
    pub open: bool,
}

/// Area-portal flood connectivity graph matching `CM_SetAreaPortalState` / `CM_AreasConnected`.
#[derive(Clone, Debug, Default)]
pub struct AreaPortalGraph {
    num_areas: usize,
    portals: Vec<AreaPortal>,
    flood_nums: Vec<u32>,
}

impl AreaPortalGraph {
    pub fn new(num_areas: usize) -> Self {
        let mut graph = Self {
            num_areas,
            portals: Vec::new(),
            flood_nums: vec![0; num_areas],
        };
        graph.flood_connections();
        graph
    }

    pub fn add_portal(&mut self, area_a: usize, area_b: usize, open: bool) -> usize {
        let needed = area_a.max(area_b) + 1;
        if needed > self.num_areas {
            self.num_areas = needed;
            self.flood_nums.resize(needed, 0);
        }
        let id = self.portals.len();
        self.portals.push(AreaPortal {
            area_a,
            area_b,
            open,
        });
        self.flood_connections();
        id
    }

    pub fn set_portal_state(&mut self, portal_id: usize, open: bool) {
        if let Some(portal) = self.portals.get_mut(portal_id) {
            if portal.open != open {
                portal.open = open;
                self.flood_connections();
            }
        }
    }

    pub fn portal_open(&self, portal_id: usize) -> Option<bool> {
        self.portals.get(portal_id).map(|p| p.open)
    }

    pub fn areas_connected(&self, area_a: usize, area_b: usize) -> bool {
        if self.num_areas == 0 {
            return true;
        }
        if area_a == area_b {
            return true;
        }
        match (self.flood_nums.get(area_a), self.flood_nums.get(area_b)) {
            (Some(&fa), Some(&fb)) => fa != 0 && fa == fb,
            _ => false,
        }
    }

    /// Writes a bitset of all areas reachable from `area` (matching `CM_WriteAreaBits`).
    pub fn write_area_bits(&self, area: usize) -> Vec<u8> {
        let bytes = self.num_areas.div_ceil(8).max(1);
        let mut bits = vec![0u8; bytes];
        for candidate in 0..self.num_areas {
            if self.areas_connected(area, candidate) {
                bits[candidate >> 3] |= 1u8 << (candidate & 7);
            }
        }
        bits
    }

    fn flood_connections(&mut self) {
        self.flood_nums.fill(0);
        let mut flood_id = 0u32;
        let mut queue = VecDeque::new();
        for start in 0..self.num_areas {
            if self.flood_nums[start] != 0 {
                continue;
            }
            flood_id += 1;
            self.flood_nums[start] = flood_id;
            queue.push_back(start);
            while let Some(area) = queue.pop_front() {
                for portal in &self.portals {
                    if !portal.open {
                        continue;
                    }
                    let next = if portal.area_a == area {
                        Some(portal.area_b)
                    } else if portal.area_b == area {
                        Some(portal.area_a)
                    } else {
                        None
                    };
                    if let Some(n) = next {
                        if n < self.num_areas && self.flood_nums[n] == 0 {
                            self.flood_nums[n] = flood_id;
                            queue.push_back(n);
                        }
                    }
                }
            }
        }
    }
}

/// ONE unified collision & spatial world supporting planar brushes,
/// pre-expanded clipnode hulls, quadratic Bezier `PatchCollide` surfaces,
/// transformed/rotated inline submodels, dynamic AABB entities, and area portals
/// simultaneously in the same coordinate space.
#[derive(Default)]
pub struct UnifiedWorld {
    world_brushes: Vec<PlanarBrush>,
    world_patches: Vec<PatchSurface>,
    world_hulls: Vec<PreExpandedHullSet>,
    submodels: Vec<InlineSubmodel>,
    entities: Vec<DynamicEntity>,
    portals: AreaPortalGraph,
}

impl UnifiedWorld {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add_brush(&mut self, brush: PlanarBrush) -> usize {
        let idx = self.world_brushes.len();
        self.world_brushes.push(brush);
        idx
    }

    pub fn add_patch(&mut self, patch: PatchSurface) -> usize {
        let idx = self.world_patches.len();
        self.world_patches.push(patch);
        idx
    }

    pub fn add_hull_set(&mut self, hull_set: PreExpandedHullSet) -> usize {
        let idx = self.world_hulls.len();
        self.world_hulls.push(hull_set);
        idx
    }

    pub fn add_submodel(&mut self, mut submodel: InlineSubmodel) -> usize {
        let idx = self.submodels.len();
        submodel.id = idx;
        self.submodels.push(submodel);
        idx
    }

    pub fn submodel(&self, id: usize) -> Option<&InlineSubmodel> {
        self.submodels.get(id)
    }

    pub fn submodel_mut(&mut self, id: usize) -> Option<&mut InlineSubmodel> {
        self.submodels.get_mut(id)
    }

    pub fn set_submodel_transform(&mut self, id: usize, origin: Vec3, angles: Vec3) {
        if let Some(sm) = self.submodels.get_mut(id) {
            sm.origin = origin;
            sm.angles = angles;
        }
    }

    pub fn set_submodel_solid(&mut self, id: usize, solid: bool) {
        if let Some(sm) = self.submodels.get_mut(id) {
            sm.solid = solid;
        }
    }

    pub fn upsert_entity(&mut self, entity: DynamicEntity) {
        if let Some(existing) = self.entities.iter_mut().find(|e| e.id == entity.id) {
            *existing = entity;
        } else {
            self.entities.push(entity);
        }
    }

    pub fn remove_entity(&mut self, id: EntityId) {
        self.entities.retain(|e| e.id != id);
    }

    pub fn entity(&self, id: EntityId) -> Option<&DynamicEntity> {
        self.entities.iter().find(|e| e.id == id)
    }

    pub fn entity_mut(&mut self, id: EntityId) -> Option<&mut DynamicEntity> {
        self.entities.iter_mut().find(|e| e.id == id)
    }

    pub fn set_area_count(&mut self, num_areas: usize) {
        self.portals = AreaPortalGraph::new(num_areas);
    }

    pub fn add_area_portal(&mut self, area_a: usize, area_b: usize, open: bool) -> usize {
        self.portals.add_portal(area_a, area_b, open)
    }

    pub fn set_area_portal_state(&mut self, portal_id: usize, open: bool) {
        self.portals.set_portal_state(portal_id, open);
    }

    pub fn areas_connected(&self, area_a: usize, area_b: usize) -> bool {
        self.portals.areas_connected(area_a, area_b)
    }

    pub fn write_area_bits(&self, area: usize) -> Vec<u8> {
        self.portals.write_area_bits(area)
    }

    fn area_visible(&self, source_area: Option<usize>, target_area: Option<usize>) -> bool {
        match (source_area, target_area) {
            (Some(src), Some(dst)) => self.portals.areas_connected(src, dst),
            _ => true,
        }
    }

    /// Resolves symmetric owner pass-through matching `WinQuake/world.c:854-860`:
    /// skip `candidate` if `candidate == pass`, `candidate.owner == pass`,
    /// or `pass.owner == candidate`.
    fn should_skip_entity(
        &self,
        candidate_id: EntityId,
        candidate_owner: Option<EntityId>,
        profile: &TraceProfile,
        resolved_pass_owner: Option<EntityId>,
    ) -> bool {
        if let Some(pass) = profile.pass_entity {
            if candidate_id == pass {
                return true;
            }
            if candidate_owner == Some(pass) {
                return true;
            }
        }
        if let Some(owner) = resolved_pass_owner {
            if candidate_id == owner {
                return true;
            }
        }
        false
    }

    fn resolve_pass_owner(&self, profile: &TraceProfile) -> Option<EntityId> {
        if profile.pass_owner.is_some() {
            return profile.pass_owner;
        }
        let pass = profile.pass_entity?;
        if let Some(ent) = self.entity(pass) {
            if ent.owner.is_some() {
                return ent.owner;
            }
        }
        self.submodels
            .iter()
            .find(|sm| sm.entity == pass)
            .and_then(|sm| sm.owner)
    }

    /// Unified trace across world brushes, world Bezier patches, pre-expanded hulls,
    /// transformed/rotated inline submodels, and dynamic AABB entities.
    pub fn trace(&self, start: Vec3, end: Vec3, profile: &TraceProfile) -> TraceOutcome {
        let mut best = TraceOutcome::clear(end);
        let swept = swept_envelope(start, end, &profile.shape);
        let resolved_pass_owner = self.resolve_pass_owner(profile);

        // 1. Worldspawn planar brushes
        for brush in &self.world_brushes {
            if !brush.contents.intersects(profile.mask) {
                continue;
            }
            if !self.area_visible(profile.source_area, brush.area) {
                continue;
            }
            if !bounds_overlap(&swept, &brush.bounds) {
                continue;
            }
            if let Some(hit) = trace_brush(brush, start, end, &profile.shape, None) {
                merge_trace(&mut best, hit, start, end, Some(EntityId::WORLD), true);
            }
        }

        // 2. Worldspawn subdivided quadratic Bezier patches
        for patch in &self.world_patches {
            if !patch.contents.intersects(profile.mask) {
                continue;
            }
            if !self.area_visible(profile.source_area, patch.area) {
                continue;
            }
            if !bounds_overlap(&swept, &patch.collide.bounds) {
                continue;
            }
            if let Some(hit) =
                trace_patch_surface(patch, start, end, &profile.shape, None, best.fraction)
            {
                merge_trace(&mut best, hit, start, end, Some(EntityId::WORLD), true);
            }
        }

        // 3. Worldspawn pre-expanded BSP clipnode hulls
        if profile.mask.intersects(ContentMask::SOLID) {
            for hull_set in &self.world_hulls {
                if !self.area_visible(profile.source_area, hull_set.area) {
                    continue;
                }
                if let Some(hit) = trace_hull_set(hull_set, start, end, &profile.shape) {
                    merge_trace(&mut best, hit, start, end, Some(EntityId::WORLD), true);
                }
            }
        }

        // 4. Transformed / rotated inline submodels
        for sm in &self.submodels {
            if !sm.solid {
                continue;
            }
            if !self.area_visible(profile.source_area, sm.area) {
                continue;
            }
            if self.should_skip_entity(sm.entity, sm.owner, profile, resolved_pass_owner) {
                continue;
            }
            let wb = sm.world_bounds();
            if !bounds_overlap(&swept, &wb) {
                continue;
            }
            if let Some(hit) = trace_inline_submodel(sm, start, end, profile, best.fraction) {
                merge_trace(&mut best, hit, start, end, Some(sm.entity), true);
            }
        }

        // 5. Dynamic AABB entities
        if !profile.ignore_non_bsp {
            for ent in &self.entities {
                if !ent.solid {
                    continue;
                }
                if !ent.contents.intersects(profile.mask) {
                    continue;
                }
                if !self.area_visible(profile.source_area, ent.area) {
                    continue;
                }
                if self.should_skip_entity(ent.id, ent.owner, profile, resolved_pass_owner) {
                    continue;
                }
                let pad = if !ent.is_bsp {
                    profile.missile_expansion.unwrap_or(0.0)
                } else {
                    0.0
                };
                let mins = vec3(
                    ent.origin.x + ent.mins.x - pad,
                    ent.origin.y + ent.mins.y - pad,
                    ent.origin.z + ent.mins.z - pad,
                );
                let maxs = vec3(
                    ent.origin.x + ent.maxs.x + pad,
                    ent.origin.y + ent.maxs.y + pad,
                    ent.origin.z + ent.maxs.z + pad,
                );
                let eb = Bounds {
                    min: mins,
                    max: maxs,
                };
                if !bounds_overlap(&swept, &eb) {
                    continue;
                }
                let brush = PlanarBrush::from_aabb(mins, maxs, ent.contents, ent.surface_flags);
                if let Some(hit) = trace_brush(&brush, start, end, &profile.shape, None) {
                    merge_trace(&mut best, hit, start, end, Some(ent.id), ent.is_bsp);
                }
            }
        }

        best
    }

    /// Unified point-contents query across world brushes, hulls, submodels, and entities.
    pub fn point_contents(&self, point: Vec3, pass_entity: Option<EntityId>) -> ContentMask {
        let mut mask = ContentMask::EMPTY;
        for brush in &self.world_brushes {
            if brush.contains_point(point) {
                mask |= brush.contents;
            }
        }
        for hull_set in &self.world_hulls {
            if let Some(hull) = hull_set.hulls[0].as_ref() {
                let c = hull_point_contents(hull, point);
                mask |= ContentMask::from_bsp29(c);
            }
        }
        for sm in &self.submodels {
            if !sm.solid || pass_entity == Some(sm.entity) {
                continue;
            }
            let local_pt = world_to_local_point(point, sm.origin, sm.angles, sm.pivot);
            for brush in &sm.brushes {
                if brush.contains_point(local_pt) {
                    mask |= brush.contents;
                }
            }
            if let Some(hull_set) = &sm.hulls {
                if let Some(hull) = hull_set.hulls[0].as_ref() {
                    let c = hull_point_contents(hull, local_pt);
                    mask |= ContentMask::from_bsp29(c);
                }
            }
        }
        for ent in &self.entities {
            if !ent.solid || pass_entity == Some(ent.id) {
                continue;
            }
            let b = ent.world_bounds();
            if point.x >= b.min.x
                && point.x <= b.max.x
                && point.y >= b.min.y
                && point.y <= b.max.y
                && point.z >= b.min.z
                && point.z <= b.max.z
            {
                mask |= ent.contents;
            }
        }
        mask
    }

    /// `PF_aim` vertical auto-aim (`WinQuake/pr_cmds.c:1291-1363`):
    /// traces 2048u straight from `origin + (0, 0, 20)`. If that hits an eligible
    /// target, returns `forward`; otherwise selects the best aligned visible
    /// eligible target with `dot >= sv_aim` and adjusts Z while preserving XY aim.
    pub fn aim_assist(&self, shooter: EntityId, origin: Vec3, forward: Vec3, sv_aim: f32) -> Vec3 {
        let forward = normalize3_or_zero(forward);
        let start = vec3(origin.x, origin.y, origin.z + 20.0);
        let straight_end = add3(start, scale3(forward, 2048.0));
        let trace_profile =
            TraceProfile::point(ContentMask::MASK_SHOT).with_pass(Some(shooter), None);

        let straight = self.trace(start, straight_end, &trace_profile);
        if let Some(hit_id) = straight.entity {
            if self
                .entity(hit_id)
                .is_some_and(|e| e.aim_eligible && e.id != shooter && e.owner != Some(shooter))
            {
                return forward;
            }
        }

        let mut best_dot = sv_aim;
        let mut selected: Option<Vec3> = None;

        for ent in &self.entities {
            if !ent.solid || !ent.aim_eligible || ent.id == shooter || ent.owner == Some(shooter) {
                continue;
            }
            let target_center = vec3(
                ent.origin.x + 0.5 * (ent.mins.x + ent.maxs.x),
                ent.origin.y + 0.5 * (ent.mins.y + ent.maxs.y),
                ent.origin.z + 0.5 * (ent.mins.z + ent.maxs.z),
            );
            let dir = normalize3_or_zero(sub3(target_center, start));
            let alignment = dot3(dir, forward);
            if alignment < best_dot {
                continue;
            }
            let tr = self.trace(start, target_center, &trace_profile);
            if tr.entity == Some(ent.id) {
                best_dot = alignment;
                selected = Some(ent.origin);
            }
        }

        let Some(selected_origin) = selected else {
            return forward;
        };
        let delta = sub3(selected_origin, origin);
        let proj = dot3(delta, forward);
        normalize3_or_zero(vec3(forward.x * proj, forward.y * proj, delta.z))
    }

    /// Exact 4-corner full-extent `SV_CheckBottom` / `M_CheckBottom`
    /// (`WinQuake/sv_move.c:37-112`, `quake-2/game/m_move.c:41-118`):
    ///
    /// 1. Fast path: if all 4 full-extent corners at `absmin.z - 1` are inside
    ///    `SOLID`, return `true`.
    /// 2. Full check: trace center and all 4 full-extent `[mins.x/maxs.x, mins.y/maxs.y]`
    ///    corners down by `2 * step_size`; all 5 traces must hit (`fraction < 1.0`)
    ///    and `max_z - min_z <= step_size`.
    pub fn check_bottom(
        &self,
        origin: Vec3,
        mins: Vec3,
        maxs: Vec3,
        step_size: f32,
        mask: ContentMask,
        pass_entity: Option<EntityId>,
    ) -> bool {
        let absmin = add3(origin, mins);
        let absmax = add3(origin, maxs);

        let corners_xy = [
            (absmin.x, absmin.y),
            (absmax.x, absmin.y),
            (absmin.x, absmax.y),
            (absmax.x, absmax.y),
        ];

        // Fast path: all four corners directly over solid world/entities.
        let mut all_solid_under = true;
        for &(cx, cy) in &corners_xy {
            let pt = vec3(cx, cy, absmin.z - 1.0);
            if !self
                .point_contents(pt, pass_entity)
                .intersects(ContentMask::SOLID)
            {
                all_solid_under = false;
                break;
            }
        }
        if all_solid_under {
            return true;
        }

        // Real check: center + all 4 full-extent corners within 2 * step_size,
        // and total vertical spread max_z - min_z <= step_size.
        let profile = TraceProfile::point(mask).with_pass(pass_entity, None);
        let drop_z = absmin.z - 2.0 * step_size;

        let mid_start = vec3(
            0.5 * (absmin.x + absmax.x),
            0.5 * (absmin.y + absmax.y),
            absmin.z,
        );
        let mid_end = vec3(mid_start.x, mid_start.y, drop_z);
        let mid_trace = self.trace(mid_start, mid_end, &profile);
        if mid_trace.fraction >= 1.0 {
            return false;
        }
        let mut min_z = mid_trace.endpos.z;
        let mut max_z = mid_trace.endpos.z;

        for &(cx, cy) in &corners_xy {
            let start = vec3(cx, cy, absmin.z);
            let end = vec3(cx, cy, drop_z);
            let tr = self.trace(start, end, &profile);
            if tr.fraction >= 1.0 {
                return false;
            }
            if tr.endpos.z < min_z {
                min_z = tr.endpos.z;
            }
            if tr.endpos.z > max_z {
                max_z = tr.endpos.z;
            }
            if max_z - min_z > step_size {
                return false;
            }
        }

        true
    }
}

impl SpatialQuery for UnifiedWorld {
    fn trace(&self, start: Vec3, end: Vec3, profile: &TraceProfile) -> TraceOutcome {
        UnifiedWorld::trace(self, start, end, profile)
    }

    fn point_contents(&self, point: Vec3, pass_entity: Option<EntityId>) -> ContentMask {
        UnifiedWorld::point_contents(self, point, pass_entity)
    }
}

// ---------------------------------------------------------------------------
// Internal geometry & transform kernels
// ---------------------------------------------------------------------------

struct LocalHit {
    fraction: f32,
    plane_normal: Vec3,
    plane_dist: f32,
    start_solid: bool,
    all_solid: bool,
    in_open: bool,
    in_water: bool,
    contents: ContentMask,
    surface_flags: SurfaceFlags,
}

fn merge_trace(
    best: &mut TraceOutcome,
    hit: LocalHit,
    start: Vec3,
    end: Vec3,
    entity: Option<EntityId>,
    is_bsp: bool,
) {
    if hit.start_solid {
        best.start_solid = true;
    }
    if hit.all_solid {
        best.all_solid = true;
        best.fraction = 0.0;
        best.endpos = start;
        best.contents = hit.contents;
        best.surface_flags = hit.surface_flags;
        best.entity = entity;
        best.is_bsp = is_bsp;
        return;
    }
    if hit.fraction < best.fraction || (hit.start_solid && best.fraction >= 1.0) {
        best.fraction = hit.fraction.clamp(0.0, 1.0);
        best.endpos = vec3(
            start.x + best.fraction * (end.x - start.x),
            start.y + best.fraction * (end.y - start.y),
            start.z + best.fraction * (end.z - start.z),
        );
        best.plane_normal = hit.plane_normal;
        best.plane_dist = hit.plane_dist;
        best.in_open = hit.in_open;
        best.in_water = hit.in_water;
        best.contents = hit.contents;
        best.surface_flags = hit.surface_flags;
        best.entity = entity;
        best.is_bsp = is_bsp;
    }
}

fn swept_envelope(start: Vec3, end: Vec3, shape: &TraceShape) -> Bounds {
    let (mins, maxs) = shape.bounds();
    // Generous 1-unit margin for epsilon & submodel/hull offset tolerance.
    let pad = 1.0;
    Bounds {
        min: vec3(
            start.x.min(end.x) + mins.x - pad,
            start.y.min(end.y) + mins.y - pad,
            start.z.min(end.z) + mins.z - pad,
        ),
        max: vec3(
            start.x.max(end.x) + maxs.x + pad,
            start.y.max(end.y) + maxs.y + pad,
            start.z.max(end.z) + maxs.z + pad,
        ),
    }
}

fn bounds_overlap(a: &Bounds, b: &Bounds) -> bool {
    a.min.x <= b.max.x
        && a.max.x >= b.min.x
        && a.min.y <= b.max.y
        && a.max.y >= b.min.y
        && a.min.z <= b.max.z
        && a.max.z >= b.min.z
}

fn is_rotated(angles: Vec3) -> bool {
    angles.x != 0.0 || angles.y != 0.0 || angles.z != 0.0
}

/// Transforms a world-space point into submodel-local coordinates around `origin + pivot`.
pub fn world_to_local_point(point: Vec3, origin: Vec3, angles: Vec3, pivot: Vec3) -> Vec3 {
    let world_pivot = add3(origin, pivot);
    let rel = sub3(point, world_pivot);
    if !is_rotated(angles) {
        return add3(pivot, rel);
    }
    let axes = angle_vectors(angles);
    let local_rel = vec3(
        dot3(rel, axes.forward),
        -dot3(rel, axes.right),
        dot3(rel, axes.up),
    );
    add3(pivot, local_rel)
}

/// Transforms a submodel-local point into world-space coordinates around `origin + pivot`.
pub fn local_to_world_point(local: Vec3, origin: Vec3, angles: Vec3, pivot: Vec3) -> Vec3 {
    let rel = sub3(local, pivot);
    let world_pivot = add3(origin, pivot);
    if !is_rotated(angles) {
        return add3(world_pivot, rel);
    }
    let axes = angle_vectors(angles);
    let rot = vec3(
        rel.x * axes.forward.x - rel.y * axes.right.x + rel.z * axes.up.x,
        rel.x * axes.forward.y - rel.y * axes.right.y + rel.z * axes.up.y,
        rel.x * axes.forward.z - rel.y * axes.right.z + rel.z * axes.up.z,
    );
    add3(world_pivot, rot)
}

/// Rotates a direction vector from world space into submodel-local space.
fn world_to_local_dir(dir: Vec3, angles: Vec3) -> Vec3 {
    if !is_rotated(angles) {
        return dir;
    }
    let axes = angle_vectors(angles);
    vec3(
        dot3(dir, axes.forward),
        -dot3(dir, axes.right),
        dot3(dir, axes.up),
    )
}

/// Rotates a surface normal from submodel-local space back into world space
/// using the exact orthogonal transpose of the rotation matrix (`cm_trace.c:1132`).
fn local_to_world_normal(normal: Vec3, angles: Vec3) -> Vec3 {
    if !is_rotated(angles) {
        return normal;
    }
    let axes = angle_vectors(angles);
    let world = vec3(
        normal.x * axes.forward.x - normal.y * axes.right.x + normal.z * axes.up.x,
        normal.x * axes.forward.y - normal.y * axes.right.y + normal.z * axes.up.y,
        normal.x * axes.forward.z - normal.y * axes.right.z + normal.z * axes.up.z,
    );
    let len = length3(world);
    if len > 0.0 {
        scale3(world, 1.0 / len)
    } else {
        world
    }
}

fn trace_brush(
    brush: &PlanarBrush,
    start: Vec3,
    end: Vec3,
    shape: &TraceShape,
    capsule_offset_override: Option<Vec3>,
) -> Option<LocalHit> {
    if brush.sides.is_empty() {
        return None;
    }

    let (s, e, capsule_params) = match *shape {
        TraceShape::Capsule { mins, maxs } => {
            let center = scale3(add3(mins, maxs), 0.5);
            let half = sub3(maxs, center);
            let radius = half.x.min(half.z);
            let offset = capsule_offset_override.unwrap_or(vec3(0.0, 0.0, half.z - radius));
            (
                add3(start, center),
                add3(end, center),
                Some((radius, offset)),
            )
        }
        _ => (start, end, None),
    };

    let mut enter_frac = -1.0f32;
    let mut leave_frac = 1.0f32;
    let mut start_out = false;
    let mut get_out = false;
    let mut hit_side: Option<BrushSide> = None;

    for &side in &brush.sides {
        let n = side.plane.normal;
        let dist = match *shape {
            TraceShape::Point => side.plane.distance,
            TraceShape::Capsule { .. } => {
                let (radius, offset) = capsule_params.unwrap_or((0.0, vec3(0.0, 0.0, 0.0)));
                side.plane.distance + radius + dot3(n, offset).abs()
            }
            TraceShape::Aabb { mins, maxs } | TraceShape::PreExpandedHull { mins, maxs, .. } => {
                let ofs = vec3(
                    if n.x < 0.0 { maxs.x } else { mins.x },
                    if n.y < 0.0 { maxs.y } else { mins.y },
                    if n.z < 0.0 { maxs.z } else { mins.z },
                );
                side.plane.distance - dot3(n, ofs)
            }
        };

        let d1 = dot3(s, n) - dist;
        let d2 = dot3(e, n) - dist;

        if d2 >= 0.0 {
            get_out = true;
        }
        if d1 >= 0.0 {
            start_out = true;
        }

        // Completely outside or flush on the exterior of this separating plane -> never enters interior.
        if d1 >= 0.0 && (d2 >= DIST_EPSILON || d2 >= d1) {
            return None;
        }
        // Strictly behind this plane at both endpoints -> does not clip further.
        if d1 < 0.0 && d2 < 0.0 {
            continue;
        }

        if d1 > d2 {
            // Entering brush halfspace.
            let f = ((d1 - DIST_EPSILON) / (d1 - d2)).max(0.0);
            if f > enter_frac {
                enter_frac = f;
                hit_side = Some(side);
            }
        } else {
            // Leaving brush halfspace.
            let f = ((d1 + DIST_EPSILON) / (d1 - d2)).min(1.0);
            if f < leave_frac {
                leave_frac = f;
            }
        }
    }

    if !start_out {
        return Some(LocalHit {
            fraction: 0.0,
            plane_normal: vec3(0.0, 0.0, 0.0),
            plane_dist: 0.0,
            start_solid: true,
            all_solid: !get_out,
            in_open: get_out,
            in_water: brush.contents.intersects(ContentMask::MASK_WATER),
            contents: brush.contents,
            surface_flags: brush
                .sides
                .first()
                .map(|s| s.surface_flags)
                .unwrap_or(SurfaceFlags::NONE),
        });
    }

    if enter_frac < leave_frac && enter_frac > -1.0 {
        let side = hit_side?;
        return Some(LocalHit {
            fraction: enter_frac.clamp(0.0, 1.0),
            plane_normal: side.plane.normal,
            plane_dist: side.plane.distance,
            start_solid: false,
            all_solid: false,
            in_open: true,
            in_water: brush.contents.intersects(ContentMask::MASK_WATER),
            contents: brush.contents,
            surface_flags: side.surface_flags,
        });
    }

    None
}

fn trace_patch_surface(
    patch: &PatchSurface,
    start: Vec3,
    end: Vec3,
    shape: &TraceShape,
    capsule_offset_override: Option<Vec3>,
    max_fraction: f32,
) -> Option<LocalHit> {
    let (center, patch_shape) = match *shape {
        TraceShape::Point => (
            vec3(0.0, 0.0, 0.0),
            PatchShape::Point {
                mins: vec3(0.0, 0.0, 0.0),
                extents: vec3(0.0, 0.0, 0.0),
            },
        ),
        TraceShape::Aabb { mins, maxs } | TraceShape::PreExpandedHull { mins, maxs, .. } => {
            let center = scale3(add3(mins, maxs), 0.5);
            let mins_r = sub3(mins, center);
            let extents = sub3(maxs, center);
            (
                center,
                PatchShape::Box {
                    mins: mins_r,
                    extents,
                },
            )
        }
        TraceShape::Capsule { mins, maxs } => {
            let center = scale3(add3(mins, maxs), 0.5);
            let extents = sub3(maxs, center);
            let radius = (extents.x.min(extents.z)) as f64;
            let offset =
                capsule_offset_override.unwrap_or(vec3(0.0, 0.0, extents.z - radius as f32));
            (
                center,
                PatchShape::Capsule {
                    extents,
                    radius,
                    offset,
                },
            )
        }
    };

    let s = add3(start, center);
    let e = add3(end, center);

    if position_in_patch(&patch.collide, s, &patch_shape) {
        let end_solid = position_in_patch(&patch.collide, e, &patch_shape);
        return Some(LocalHit {
            fraction: 0.0,
            plane_normal: vec3(0.0, 0.0, 0.0),
            plane_dist: 0.0,
            start_solid: true,
            all_solid: end_solid,
            in_open: !end_solid,
            in_water: patch.contents.intersects(ContentMask::MASK_WATER),
            contents: patch.contents,
            surface_flags: patch.surface_flags,
        });
    }

    let hit = trace_patch_max(&patch.collide, s, e, &patch_shape, max_fraction as f64)?;
    let frac = (hit.fraction as f32).clamp(0.0, 1.0);
    if frac >= max_fraction {
        return None;
    }
    Some(LocalHit {
        fraction: frac,
        plane_normal: hit.normal,
        plane_dist: hit.distance as f32,
        start_solid: false,
        all_solid: false,
        in_open: true,
        in_water: patch.contents.intersects(ContentMask::MASK_WATER),
        contents: patch.contents,
        surface_flags: patch.surface_flags,
    })
}

fn trace_hull_set(
    hull_set: &PreExpandedHullSet,
    start: Vec3,
    end: Vec3,
    shape: &TraceShape,
) -> Option<LocalHit> {
    let hull = hull_set.select_hull(shape)?;
    let (mins, _) = shape.bounds();
    // Exact WinQuake/world.c:156-157 Minkowski offset: `offset = hull.clip_mins - mins`.
    let offset = sub3(hull.clip_bounds.min, mins);
    let start_l = sub3(start, offset);
    let end_l = sub3(end, offset);
    let tr = trace_point(hull, start_l, end_l);

    if tr.fraction >= 1.0 && !tr.startsolid && !tr.allsolid {
        return None;
    }
    let (plane_normal, plane_dist) = tr
        .plane
        .map(|p| (p.normal, p.distance))
        .unwrap_or((vec3(0.0, 0.0, 0.0), 0.0));
    Some(LocalHit {
        fraction: tr.fraction.clamp(0.0, 1.0),
        plane_normal,
        plane_dist,
        start_solid: tr.startsolid,
        all_solid: tr.allsolid,
        in_open: tr.in_open,
        in_water: tr.in_water,
        contents: ContentMask::from_bsp29(tr.contents),
        surface_flags: hull_set.surface_flags,
    })
}

fn trace_inline_submodel(
    sm: &InlineSubmodel,
    start: Vec3,
    end: Vec3,
    profile: &TraceProfile,
    best_fraction: f32,
) -> Option<LocalHit> {
    // Symmetric box centering for rotated submodels (`cm_trace.c:1076-1085`):
    let (local_start, local_end, local_shape, capsule_offset_override) = if is_rotated(sm.angles) {
        match profile.shape {
            TraceShape::Point => (
                world_to_local_point(start, sm.origin, sm.angles, sm.pivot),
                world_to_local_point(end, sm.origin, sm.angles, sm.pivot),
                TraceShape::Point,
                None,
            ),
            TraceShape::Aabb { mins, maxs } => {
                let offset = scale3(add3(mins, maxs), 0.5);
                let sym_mins = sub3(mins, offset);
                let sym_maxs = sub3(maxs, offset);
                (
                    world_to_local_point(add3(start, offset), sm.origin, sm.angles, sm.pivot),
                    world_to_local_point(add3(end, offset), sm.origin, sm.angles, sm.pivot),
                    TraceShape::Aabb {
                        mins: sym_mins,
                        maxs: sym_maxs,
                    },
                    None,
                )
            }
            TraceShape::PreExpandedHull {
                hull_index,
                mins,
                maxs,
            } => {
                let offset = scale3(add3(mins, maxs), 0.5);
                let sym_mins = sub3(mins, offset);
                let sym_maxs = sub3(maxs, offset);
                (
                    world_to_local_point(add3(start, offset), sm.origin, sm.angles, sm.pivot),
                    world_to_local_point(add3(end, offset), sm.origin, sm.angles, sm.pivot),
                    TraceShape::PreExpandedHull {
                        hull_index,
                        mins: sym_mins,
                        maxs: sym_maxs,
                    },
                    None,
                )
            }
            TraceShape::Capsule { mins, maxs } => {
                let offset = scale3(add3(mins, maxs), 0.5);
                let sym_mins = sub3(mins, offset);
                let sym_maxs = sub3(maxs, offset);
                let radius = sym_maxs.x.min(sym_maxs.z);
                let t = sym_maxs.z - radius;
                let rot_sphere_ofs = world_to_local_dir(vec3(0.0, 0.0, t), sm.angles);
                (
                    world_to_local_point(add3(start, offset), sm.origin, sm.angles, sm.pivot),
                    world_to_local_point(add3(end, offset), sm.origin, sm.angles, sm.pivot),
                    TraceShape::Capsule {
                        mins: sym_mins,
                        maxs: sym_maxs,
                    },
                    Some(rot_sphere_ofs),
                )
            }
        }
    } else {
        (
            sub3(start, sm.origin),
            sub3(end, sm.origin),
            profile.shape,
            None,
        )
    };

    let mut best_local: Option<LocalHit> = None;
    let mut best_frac = best_fraction;

    for brush in &sm.brushes {
        if !brush.contents.intersects(profile.mask) {
            continue;
        }
        if let Some(hit) = trace_brush(
            brush,
            local_start,
            local_end,
            &local_shape,
            capsule_offset_override,
        ) {
            if hit.all_solid
                || hit.fraction < best_frac
                || (hit.start_solid && best_local.is_none())
            {
                best_frac = hit.fraction;
                best_local = Some(hit);
            }
        }
    }

    for patch in &sm.patches {
        if !patch.contents.intersects(profile.mask) {
            continue;
        }
        if let Some(hit) = trace_patch_surface(
            patch,
            local_start,
            local_end,
            &local_shape,
            capsule_offset_override,
            best_frac,
        ) {
            if hit.all_solid
                || hit.fraction < best_frac
                || (hit.start_solid && best_local.is_none())
            {
                best_frac = hit.fraction;
                best_local = Some(hit);
            }
        }
    }

    if profile.mask.intersects(ContentMask::SOLID) {
        if let Some(hull_set) = &sm.hulls {
            if let Some(hit) = trace_hull_set(hull_set, local_start, local_end, &local_shape) {
                if hit.all_solid
                    || hit.fraction < best_frac
                    || (hit.start_solid && best_local.is_none())
                {
                    best_local = Some(hit);
                }
            }
        }
    }

    let mut hit = best_local?;
    if is_rotated(sm.angles) && hit.fraction < 1.0 && !hit.all_solid {
        hit.plane_normal = local_to_world_normal(hit.plane_normal, sm.angles);
    }
    Some(hit)
}
