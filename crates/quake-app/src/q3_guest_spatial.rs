// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 guest spatial operations.
//! Port of `Q3GuestSpatial` from
//! `src/app/bootstrap/simulation/q3/guest-spatial.ts`: Q3 server
//! spatial traps from `sv_game.c` and `sv_world.c`.

use std::collections::HashMap;

use quake_contracts::identity::ActorId;
use quake_contracts::math::{vec3, Bounds, Vec3};
use quake_contracts::scene::BspPlane;
use quake_contracts::scene_trace::{
    PointContentsQuery, QueryTarget, TraceHit, TracePolicy, TraceQuery, TraceResult,
};
use quake_core::cvars::CvarRegistry;
use quake_core::numeric::native_atoi;
use quake_world::q3_model::{TempModel, TempShape};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Q3GuestSpatialScope {
    All,
    Phs,
    Pvs,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Q3GuestSpatialEntityModel {
    Inline { index: i32 },
    Capsule,
    Box,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Q3GuestSpatialEntity {
    pub model: Q3GuestSpatialEntityModel,
    pub mins: Vec3,
    pub maxs: Vec3,
    pub contents: i32,
    pub current_origin: Vec3,
    pub current_angles: Vec3,
    pub origin: Vec3,
    pub angles: Vec3,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Q3GuestVisibility {
    pub areanum: i32,
    pub areanum2: i32,
}

pub trait Q3GuestRecords {
    fn reference(&self, entity_num: i32) -> Option<ActorId>;

    fn require_slot(&self, actor: &ActorId) -> i32;

    fn entity(&self, slot: i32) -> Q3GuestSpatialEntity;

    fn set_brush_model(&mut self, slot: i32, index: i32, bounds: Bounds);

    fn link(&mut self, slot: i32);

    fn unlink(&mut self, slot: i32);

    fn visibility(&self, slot: i32) -> Option<Q3GuestVisibility>;
}

pub trait Q3GuestScene {
    fn trace(&self, query: &TraceQuery) -> TraceResult;

    fn point_contents(&self, query: &PointContentsQuery) -> i32;

    fn query_actors(&self, bounds: &Bounds) -> Vec<ActorId>;

    fn model_bounds(&self, index: i32) -> Bounds;

    fn native_q3_clip_counters(&self) -> Option<std::rc::Rc<quake_world::q3_world::CollisionCounters>>;

    fn areas_connected(&self, first: i32, second: i32) -> bool;

    fn point_leaf(&self, point: Vec3) -> i32;

    fn leaf_area(&self, leaf: i32) -> i32;

    fn leaf_cluster(&self, leaf: i32) -> i32;

    fn cluster_visible(&self, from: i32, to: i32, phs: bool) -> bool;

    fn adjust_area_portal_state(&self, first: i32, second: i32, open: bool) {}
}

#[derive(Clone, Debug, PartialEq)]
pub struct Q3GuestTraceInput {
    pub start: Vec3,
    pub end: Vec3,
    pub shape: quake_contracts::scene_trace::TraceShape,
    pub pass_entity_num: i32,
    pub mask: i32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Q3TraceRecord {
    pub fraction: f32,
    pub end: Vec3,
    pub all_solid: bool,
    pub start_solid: bool,
    pub contents: i32,
    pub surface_flags: i32,
    pub plane: BspPlane,
    pub entity_num: i32,
}

pub struct Q3GuestSpatial<R, S>
where
    R: Q3GuestRecords,
    S: Q3GuestScene,
{
    pub records: R,
    pub scene: S,
    pub cvars: CvarRegistry,
    portal_references: HashMap<(i32, i32), i64>,
}

impl<R, S> Q3GuestSpatial<R, S>
where
    R: Q3GuestRecords,
    S: Q3GuestScene,
{
    pub fn new(records: R, scene: S, cvars: CvarRegistry) -> Self {
        Self {
            records,
            scene,
            cvars,
            portal_references: HashMap::new(),
        }
    }

    fn policy(&self, mask: i32) -> TracePolicy {
        TracePolicy::Q3 {
            contents_mask: mask,
            curves: self.cvars.variable_value("cm_noCurves") == 0.0,
            player_curve_clip: self.cvars.get("cm_playerCurveClip").map(|read| read.integer_value).unwrap_or(1) != 0,
        }
    }

    fn query(&self, input: Q3GuestTraceInput) -> TraceQuery {
        TraceQuery {
            start: input.start,
            end: input.end,
            shape: input.shape,
            target: QueryTarget::World,
            policy: self.policy(input.mask),
            pass_actor: self.records.reference(input.pass_entity_num),
        }
    }

    pub fn trace(&self, input: Q3GuestTraceInput) -> Q3TraceRecord {
        let result = self.scene.trace(&self.query(input));
        let TraceResult::Q3 {
            fields,
            contents,
            surface_flags,
            source_plane,
        } = &result
        else {
            panic!("Shared scene returned a non-Q3 guest trace");
        };
        let entity_num = match &fields.hit {
            TraceHit::Actor { actor } => self.records.require_slot(actor),
            _ => {
                if fields.fraction == 1.0 {
                    1023
                } else {
                    1022
                }
            }
        };
        Q3TraceRecord {
            fraction: fields.fraction,
            end: fields.end,
            all_solid: fields.all_solid,
            start_solid: fields.start_solid,
            contents: *contents,
            surface_flags: *surface_flags,
            plane: source_plane.clone(),
            entity_num,
        }
    }

    pub fn point_contents(&self, point: Vec3, pass_entity_num: i32) -> i32 {
        let point_query = PointContentsQuery {
            point,
            target: QueryTarget::World,
            policy: self.policy(-1),
            pass_actor: None,
        };
        let mut contents = self.scene.point_contents(&point_query);
        let point_bounds = Bounds {
            min: point,
            max: point,
        };
        for actor in self.scene.query_actors(&point_bounds) {
            let slot = self.records.require_slot(&actor);
            if slot == pass_entity_num {
                continue;
            }
            let entity = self.records.entity(slot);
            match &entity.model {
                Q3GuestSpatialEntityModel::Inline { index } => {
                    let query = PointContentsQuery {
                        point,
                        target: QueryTarget::Model {
                            model: *index as u32,
                            origin: entity.origin,
                            angles: entity.angles,
                        },
                        policy: self.policy(-1),
                        pass_actor: None,
                    };
                    contents |= self.scene.point_contents(&query);
                }
                Q3GuestSpatialEntityModel::Capsule | Q3GuestSpatialEntityModel::Box => {
                    let bounds = Bounds {
                        min: entity.mins,
                        max: entity.maxs,
                    };
                    let temporary = match entity.model {
                        Q3GuestSpatialEntityModel::Capsule => match self.scene.native_q3_clip_counters() {
                            Some(counters) => TempModel::new_capsule_with_counters(bounds, counters),
                            None => TempModel::new_capsule(bounds),
                        },
                        _ => match self.scene.native_q3_clip_counters() {
                            Some(counters) => TempModel::new_box_with_counters(bounds, counters),
                            None => TempModel::new_box(bounds),
                        },
                    };
                    contents |= temporary.transformed_point_contents(point, entity.origin, entity.angles);
                }
            }
        }
        contents
    }

    pub fn area_entities(&self, bounds: Bounds, maximum: i32) -> Vec<i32> {
        if !(i32::MIN..=i32::MAX).contains(&maximum) {
            panic!("Q3 area entity capacity must be a signed 32-bit integer");
        }
        let candidates = self.scene.query_actors(&bounds);
        let take = if maximum < 0 {
            candidates.len()
        } else {
            usize::try_from(maximum).unwrap_or(usize::MAX).min(candidates.len())
        };
        candidates[..take]
            .iter()
            .map(|actor| self.records.require_slot(actor))
            .collect()
    }

    pub fn entity_contact(&mut self, bounds: Bounds, slot: i32, capsule: bool) -> bool {
        let entity = self.records.entity(slot);
        let zero = vec3(0.0, 0.0, 0.0);
        let shape = if capsule {
            quake_contracts::scene_trace::TraceShape::Capsule { bounds }
        } else {
            quake_contracts::scene_trace::TraceShape::Box { bounds }
        };
        if let Q3GuestSpatialEntityModel::Inline { index } = entity.model {
            let mut query = self.query(Q3GuestTraceInput {
                start: zero,
                end: zero,
                shape,
                pass_entity_num: 1023,
                mask: -1,
            });
            query.target = QueryTarget::Model {
                model: index as u32,
                origin: entity.current_origin,
                angles: entity.current_angles,
            };
            let result = self.scene.trace(&query);
            let fields = result.fields();
            return fields.start_solid || fields.all_solid;
        }
        let temporary = match entity.model {
            Q3GuestSpatialEntityModel::Capsule => match self.scene.native_q3_clip_counters() {
                Some(counters) => TempModel::new_capsule_with_counters(Bounds { min: entity.mins, max: entity.maxs }, counters),
                None => TempModel::new_capsule(Bounds { min: entity.mins, max: entity.maxs }),
            },
            Q3GuestSpatialEntityModel::Box => match self.scene.native_q3_clip_counters() {
                Some(counters) => TempModel::new_box_with_counters(Bounds { min: entity.mins, max: entity.maxs }, counters),
                None => TempModel::new_box(Bounds { min: entity.mins, max: entity.maxs }),
            },
            Q3GuestSpatialEntityModel::Inline { .. } => unreachable!(),
        };
        let query_shape = if capsule {
            TempShape::from_bounds(bounds.min.into(), bounds.max.into(), true)
        } else {
            TempShape::from_bounds(bounds.min.into(), bounds.max.into(), false)
        };
        let result = temporary.transformed_trace_source(
            zero,
            zero,
            query_shape,
            -1,
            entity.current_origin,
            entity.current_angles,
        );
        result.start_solid || result.all_solid
    }

    pub fn model_bounds(&self, index: i32) -> Bounds {
        self.scene.model_bounds(index)
    }

    pub fn set_brush_model(&mut self, slot: i32, name: &str) {
        if !name.starts_with('*') {
            panic!("SV_SetBrushModel: {name} is not a brush model");
        }
        let index = native_atoi(&name[1..]);
        let bounds = self.scene.model_bounds(index);
        self.records.set_brush_model(slot, index, bounds);
        self.link(slot);
    }

    pub fn adjust_area_portal_state(&mut self, slot: i32, open: bool) {
        let Some(link) = self.records.visibility(slot) else {
            let key = (0, 0);
            let previous = self.portal_references.get(&key).copied().unwrap_or(0);
            let count = previous + if open { 1 } else { -1 };
            if count < 0 {
                panic!("Guest area portal reference underflow");
            }
            self.portal_references.insert(key, count);
            return;
        };
        if link.areanum2 != -1 {
            let key = (link.areanum, link.areanum2);
            let previous = self.portal_references.get(&key).copied().unwrap_or(0);
            let count = previous + if open { 1 } else { -1 };
            if count < 0 {
                panic!("Guest area portal reference underflow");
            }
            self.portal_references.insert(key, count);
            self.scene.adjust_area_portal_state(link.areanum, link.areanum2, open);
        }
    }

    pub fn areas_connected(&self, first: i32, second: i32) -> bool {
        self.scene.areas_connected(first, second)
    }

    pub fn in_pvs(&self, first: Vec3, second: Vec3, ignore_portals: bool) -> bool {
        let first_leaf = self.scene.point_leaf(first);
        let second_leaf = self.scene.point_leaf(second);
        self.scene.cluster_visible(self.scene.leaf_cluster(first_leaf), self.scene.leaf_cluster(second_leaf), false)
            && (ignore_portals || self.scene.areas_connected(self.scene.leaf_area(first_leaf), self.scene.leaf_area(second_leaf)))
    }

    pub fn link(&mut self, slot: i32) {
        self.records.link(slot);
    }

    pub fn unlink(&mut self, slot: i32) {
        self.records.unlink(slot);
    }

    pub fn visibility(&self, slot: i32) -> Option<Q3GuestVisibility> {
        self.records.visibility(slot)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use quake_contracts::common::{CommandContext, CommandDialect, CommandOrigin};
    use quake_contracts::identity::create_identity_owner;
    use quake_contracts::math::Plane;
    use quake_contracts::scene_trace::{TraceFields, TraceHit};
    use std::collections::HashMap;

    struct Records {
        slots: HashMap<ActorId, i32>,
        entities: HashMap<i32, Q3GuestSpatialEntity>,
        links: Vec<i32>,
        unlinks: Vec<i32>,
    }

    impl Q3GuestRecords for Records {
        fn reference(&self, _entity_num: i32) -> Option<ActorId> {
            None
        }

        fn require_slot(&self, actor: &ActorId) -> i32 {
            *self.slots.get(actor).unwrap()
        }

        fn entity(&self, slot: i32) -> Q3GuestSpatialEntity {
            self.entities.get(&slot).cloned().unwrap()
        }

        fn set_brush_model(&mut self, slot: i32, index: i32, bounds: Bounds) {
            let entity = self.entities.get_mut(&slot).unwrap();
            entity.model = Q3GuestSpatialEntityModel::Inline { index };
            entity.mins = bounds.min;
            entity.maxs = bounds.max;
            entity.contents = -1;
        }

        fn link(&mut self, slot: i32) {
            self.links.push(slot);
        }

        fn unlink(&mut self, slot: i32) {
            self.unlinks.push(slot);
        }

        fn visibility(&self, _slot: i32) -> Option<Q3GuestVisibility> {
            None
        }
    }

    struct Scene {
        trace_fraction: f32,
    }

    impl Q3GuestScene for Scene {
        fn trace(&self, _query: &TraceQuery) -> TraceResult {
            TraceResult::Q3 {
                fields: TraceFields {
                    fraction: self.trace_fraction,
                    end: vec3(1.0, 2.0, 3.0),
                    start_solid: false,
                    all_solid: false,
                    contact: quake_contracts::scene_trace::TraceContact::Plane {
                        plane: Plane {
                            normal: vec3(0.0, 0.0, 1.0),
                            distance: 0.0,
                        },
                    },
                    hit: TraceHit::World { model: 0 },
                },
                contents: 0,
                surface_flags: 0,
                source_plane: BspPlane {
                    plane: Plane {
                        normal: vec3(0.0, 0.0, 1.0),
                        distance: 0.0,
                    },
                    plane_type: 0,
                    signbits: 0,
                },
            }
        }

        fn point_contents(&self, _query: &PointContentsQuery) -> i32 {
            0
        }

        fn query_actors(&self, _bounds: &Bounds) -> Vec<ActorId> {
            Vec::new()
        }

        fn model_bounds(&self, _index: i32) -> Bounds {
            Bounds {
                min: vec3(-8.0, -8.0, -24.0),
                max: vec3(8.0, 8.0, 24.0),
            }
        }

        fn native_q3_clip_counters(&self) -> Option<std::rc::Rc<quake_world::q3_world::CollisionCounters>> {
            None
        }

        fn areas_connected(&self, _first: i32, _second: i32) -> bool {
            true
        }

        fn point_leaf(&self, _point: Vec3) -> i32 {
            0
        }

        fn leaf_area(&self, _leaf: i32) -> i32 {
            0
        }

        fn leaf_cluster(&self, _leaf: i32) -> i32 {
            0
        }

        fn cluster_visible(&self, _from: i32, _to: i32, _phs: bool) -> bool {
            true
        }
    }

    fn registry() -> CvarRegistry {
        let owner = create_identity_owner("q3-guest-spatial");
        CvarRegistry::new(
            CommandDialect::Q3,
            CommandContext {
                session: owner.session().clone(),
                origin: CommandOrigin::ServerConsole,
                producer: None,
            },
        )
    }

    #[test]
    fn trace_reports_full_fraction_as_none_entity() {
        let spatial = Q3GuestSpatial::new(
            Records {
                slots: HashMap::new(),
                entities: HashMap::new(),
                links: Vec::new(),
                unlinks: Vec::new(),
            },
            Scene { trace_fraction: 1.0 },
            registry(),
        );
        let result = spatial.trace(Q3GuestTraceInput {
            start: vec3(0.0, 0.0, 0.0),
            end: vec3(1.0, 0.0, 0.0),
            shape: quake_contracts::scene_trace::TraceShape::Point,
            pass_entity_num: 1023,
            mask: 1,
        });
        assert_eq!(result.entity_num, 1023);
    }

    #[test]
    fn set_brush_model_links_entity() {
        let owner = create_identity_owner("q3-guest-spatial-brush");
        let actor = owner.actor(1, 1);
        let mut entities = HashMap::new();
        entities.insert(
            1,
            Q3GuestSpatialEntity {
                model: Q3GuestSpatialEntityModel::Box,
                mins: vec3(0.0, 0.0, 0.0),
                maxs: vec3(0.0, 0.0, 0.0),
                contents: 0,
                current_origin: vec3(0.0, 0.0, 0.0),
                current_angles: vec3(0.0, 0.0, 0.0),
                origin: vec3(0.0, 0.0, 0.0),
                angles: vec3(0.0, 0.0, 0.0),
            },
        );
        let mut slots = HashMap::new();
        slots.insert(actor, 1);
        let mut spatial = Q3GuestSpatial::new(
            Records {
                slots,
                entities,
                links: Vec::new(),
                unlinks: Vec::new(),
            },
            Scene { trace_fraction: 1.0 },
            registry(),
        );
        spatial.set_brush_model(1, "*4");
        let entity = spatial.records.entity(1);
        assert!(matches!(entity.model, Q3GuestSpatialEntityModel::Inline { index: 4 }));
        assert_eq!(entity.contents, -1);
        assert_eq!(spatial.records.links, vec![1]);
    }
}
