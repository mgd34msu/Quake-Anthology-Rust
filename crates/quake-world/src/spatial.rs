// SPDX-License-Identifier: GPL-2.0-or-later
//! Spatial broadphase. Port of `src/world/spatial/index.ts`
//! (`SpatialIndex` sector tree + AABB overlap).

use std::collections::HashMap;

use quake_contracts::identity::{same_actor, ActorId};
use quake_contracts::math::Bounds;

use crate::body::LinkedBody;
use crate::collision2::CollisionFamily;

pub fn bounds_overlap(a: &Bounds, b: &Bounds) -> bool {
    a.min.x <= b.max.x
        && a.max.x >= b.min.x
        && a.min.y <= b.max.y
        && a.max.y >= b.min.y
        && a.min.z <= b.max.z
        && a.max.z >= b.min.z
}

pub fn bounds_center(bounds: &Bounds) -> quake_contracts::math::Vec3 {
    quake_contracts::math::vec3(
        (bounds.min.x + bounds.max.x) * 0.5,
        (bounds.min.y + bounds.max.y) * 0.5,
        (bounds.min.z + bounds.max.z) * 0.5,
    )
}

/// `boundsIntersect` in `src/world/spatial/index.ts`.
pub fn bounds_intersect(first: &Bounds, second: &Bounds) -> bool {
    bounds_overlap(first, second)
}

/// NaN-safe bounds test used by hull traversal.
pub fn bounds_contain_point(bounds: &Bounds, point: quake_contracts::math::Vec3) -> bool {
    point.x >= bounds.min.x
        && point.x <= bounds.max.x
        && point.y >= bounds.min.y
        && point.y <= bounds.max.y
        && point.z >= bounds.min.z
        && point.z <= bounds.max.z
}

#[derive(Clone, Debug, PartialEq)]
pub enum ActorCollisionShape {
    Box,
    Capsule,
    Model(u32),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Q3Owner {
    pub entity_number: i32,
    pub owner_number: i32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ActorCollision {
    pub family: CollisionFamily,
    pub shape: ActorCollisionShape,
    pub contents: i32,
    pub owner: Option<ActorId>,
    pub q3_owner: Option<Q3Owner>,
    pub role: CollisionRole,
    pub monster: bool,
    pub dead_monster: bool,
    pub q1_corpse: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CollisionRole {
    Solid,
    Trigger,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SpatialActor {
    pub body: LinkedBody,
    pub collision: ActorCollision,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VisitAction {
    Continue,
    StopSector,
    Stop,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Axis {
    X,
    Y,
}

#[derive(Clone, Copy)]
struct Split {
    axis: Axis,
    distance: f32,
    front: usize,
    back: usize,
}

#[derive(Clone, Copy, Default)]
struct Sector {
    split: Option<Split>,
    head: Option<usize>,
    tail: Option<usize>,
}

#[derive(Clone)]
struct Member {
    actor: SpatialActor,
    sector: Option<usize>,
    next: Option<usize>,
    previous: Option<usize>,
}

fn axis_component(bounds: &Bounds, axis: Axis) -> (f32, f32) {
    match axis {
        Axis::X => (bounds.min.x, bounds.max.x),
        Axis::Y => (bounds.min.y, bounds.max.y),
    }
}

#[path = "spatial_goldens.rs"]
mod spatial_goldens;

/// One membership owner; queries observe the most recent explicit link snapshot.
pub struct SpatialIndex {
    sectors: Vec<Sector>,
    members: Vec<Member>,
    by_slot: HashMap<u32, usize>,
    session: Option<u64>,
}

impl SpatialIndex {
    pub fn new(bounds: Bounds) -> Self {
        let mut sectors = Vec::new();
        Self::make_sector(&mut sectors, &bounds, 0);
        Self {
            sectors,
            members: Vec::new(),
            by_slot: HashMap::new(),
            session: None,
        }
    }

    fn make_sector(sectors: &mut Vec<Sector>, bounds: &Bounds, depth: usize) -> usize {
        let index = sectors.len();
        sectors.push(Sector::default());
        if depth == 4 {
            return index;
        }
        let axis = if bounds.max.x - bounds.min.x > bounds.max.y - bounds.min.y {
            Axis::X
        } else {
            Axis::Y
        };
        let (min_axis, max_axis) = axis_component(bounds, axis);
        let distance = (max_axis + min_axis) * 0.5;
        let mut front_bounds = *bounds;
        let mut back_bounds = *bounds;
        match axis {
            Axis::X => {
                front_bounds.min.x = distance;
                back_bounds.max.x = distance;
            }
            Axis::Y => {
                front_bounds.min.y = distance;
                back_bounds.max.y = distance;
            }
        }
        let front = Self::make_sector(sectors, &front_bounds, depth + 1);
        let back = Self::make_sector(sectors, &back_bounds, depth + 1);
        sectors[index].split = Some(Split {
            axis,
            distance,
            front,
            back,
        });
        index
    }

    pub fn link(&mut self, body: LinkedBody, collision: ActorCollision) -> Result<(), String> {
        match self.session {
            None => self.session = Some(body.actor.token()),
            Some(token) if token != body.actor.token() => {
                return Err("Actor belongs to another scene session".to_string());
            }
            _ => {}
        }
        if let Some(&previous) = self.by_slot.get(&body.actor.slot()) {
            let previous_actor = self.members[previous].actor.body.actor.clone();
            self.unlink(&previous_actor);
        }
        let captured = body;
        let slot = captured.actor.slot();
        let member_index = self.members.len();
        let mut sector = 0;
        let bounds = captured.absolute_bounds;
        while let Some(split) = self.sectors[sector].split {
            let (min_axis, max_axis) = axis_component(&bounds, split.axis);
            if min_axis > split.distance {
                sector = split.front;
            } else if max_axis < split.distance {
                sector = split.back;
            } else {
                break;
            }
        }
        self.members.push(Member {
            actor: SpatialActor {
                body: captured,
                collision,
            },
            sector: Some(sector),
            next: None,
            previous: None,
        });
        if self.members[member_index].actor.collision.family == CollisionFamily::Q3 {
            let head = self.sectors[sector].head;
            self.members[member_index].next = head;
            match head {
                Some(old) => self.members[old].previous = Some(member_index),
                None => self.sectors[sector].tail = Some(member_index),
            }
            self.sectors[sector].head = Some(member_index);
        } else {
            let tail = self.sectors[sector].tail;
            self.members[member_index].previous = tail;
            match tail {
                Some(old) => self.members[old].next = Some(member_index),
                None => self.sectors[sector].head = Some(member_index),
            }
            self.sectors[sector].tail = Some(member_index);
        }
        self.by_slot.insert(slot, member_index);
        Ok(())
    }

    pub fn unlink(&mut self, actor: &ActorId) {
        let Some(&member_index) = self.by_slot.get(&actor.slot()) else {
            return;
        };
        if !same_actor(&self.members[member_index].actor.body.actor, actor) {
            return;
        }
        let Some(sector) = self.members[member_index].sector else {
            return;
        };
        let previous = self.members[member_index].previous;
        let next = self.members[member_index].next;
        match previous {
            None => self.sectors[sector].head = next,
            Some(p) => self.members[p].next = next,
        }
        match next {
            None => self.sectors[sector].tail = previous,
            Some(n) => self.members[n].previous = previous,
        }
        self.members[member_index].sector = None;
        self.by_slot.remove(&actor.slot());
    }

    pub fn get(&self, actor: &ActorId) -> Option<&SpatialActor> {
        let &member_index = self.by_slot.get(&actor.slot())?;
        let member = &self.members[member_index].actor;
        if same_actor(&member.body.actor, actor) {
            Some(member)
        } else {
            None
        }
    }

    pub fn visit(&self, bounds: &Bounds, visit: &mut impl FnMut(&SpatialActor) -> VisitAction) {
        self.walk(0, bounds, visit);
    }

    fn walk(
        &self,
        sector: usize,
        bounds: &Bounds,
        visit: &mut impl FnMut(&SpatialActor) -> VisitAction,
    ) -> bool {
        let mut member = self.sectors[sector].head;
        while let Some(index) = member {
            let next = self.members[index].next;
            let actor = &self.members[index].actor;
            if bounds_intersect(&actor.body.absolute_bounds, bounds) {
                match visit(actor) {
                    VisitAction::Stop => return false,
                    VisitAction::StopSector => return true,
                    VisitAction::Continue => {}
                }
            }
            member = next;
        }
        if let Some(split) = self.sectors[sector].split {
            let (min_axis, max_axis) = axis_component(bounds, split.axis);
            if max_axis > split.distance && !self.walk(split.front, bounds, visit) {
                return false;
            }
            if min_axis < split.distance && !self.walk(split.back, bounds, visit) {
                return false;
            }
        }
        true
    }

    pub fn query(&self, bounds: &Bounds, role: Option<CollisionRole>) -> Vec<SpatialActor> {
        let mut result = Vec::new();
        let mut visit = |actor: &SpatialActor| {
            if role.is_none() || actor.collision.role == role.unwrap() {
                result.push(actor.clone());
            }
            VisitAction::Continue
        };
        self.visit(bounds, &mut visit);
        result
    }

    pub fn clear(&mut self) {
        for member in &mut self.members {
            if let Some(sector) = member.sector {
                self.sectors[sector].head = None;
                self.sectors[sector].tail = None;
                member.sector = None;
            }
        }
        self.by_slot.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use quake_contracts::math::{vec3, Bounds};

    use crate::body::BodyState;
    use quake_contracts::identity::create_identity_owner;

    fn bounds(min: (f32, f32, f32), max: (f32, f32, f32)) -> Bounds {
        Bounds {
            min: vec3(min.0, min.1, min.2),
            max: vec3(max.0, max.1, max.2),
        }
    }

    fn linked(
        owner: &quake_contracts::identity::IdentityOwner,
        slot: u32,
        generation: u32,
        abs: Bounds,
    ) -> crate::body::LinkedBody {
        crate::body::LinkedBody {
            actor: owner.actor(slot, generation),
            state: BodyState {
                origin: vec3(0.0, 0.0, 0.0),
                angles: vec3(0.0, 0.0, 0.0),
                velocity: vec3(0.0, 0.0, 0.0),
                bounds: bounds((-1.0, -1.0, -1.0), (1.0, 1.0, 1.0)),
                ground: None,
            },
            absolute_bounds: abs,
            link_count: 1,
        }
    }

    fn collision(
        family: CollisionFamily,
        role: CollisionRole,
        shape: ActorCollisionShape,
    ) -> ActorCollision {
        ActorCollision {
            family,
            shape,
            contents: -1,
            owner: None,
            q3_owner: None,
            role,
            monster: false,
            dead_monster: false,
            q1_corpse: false,
        }
    }

    fn slots(actors: &[SpatialActor]) -> String {
        actors
            .iter()
            .map(|a| format!("{}:{}", a.body.actor.slot(), a.body.actor.generation()))
            .collect::<Vec<_>>()
            .join(",")
    }

    fn root() -> Bounds {
        bounds((-512.0, -512.0, -512.0), (512.0, 512.0, 512.0))
    }

    fn run_case(case: &spatial_goldens::SpatialCase) -> Vec<(String, String)> {
        let owner = create_identity_owner("spatial-oracle");
        let other = create_identity_owner("other");
        let mut obs: Vec<(String, String)> = Vec::new();
        match case.name {
            "bounds-intersect" => {
                obs.push((
                    "touch".to_string(),
                    bounds_intersect(
                        &bounds((0.0, 0.0, 0.0), (1.0, 1.0, 1.0)),
                        &bounds((1.0, 1.0, 1.0), (2.0, 2.0, 2.0)),
                    )
                    .to_string(),
                ));
                obs.push((
                    "disjoint".to_string(),
                    bounds_intersect(
                        &bounds((0.0, 0.0, 0.0), (1.0, 1.0, 1.0)),
                        &bounds((1.5, 0.0, 0.0), (2.0, 1.0, 1.0)),
                    )
                    .to_string(),
                ));
                obs.push((
                    "overlap".to_string(),
                    bounds_intersect(
                        &bounds((0.0, 0.0, 0.0), (1.0, 1.0, 1.0)),
                        &bounds((0.5, 0.5, 0.5), (2.0, 2.0, 2.0)),
                    )
                    .to_string(),
                ));
                obs.push((
                    "negative".to_string(),
                    bounds_intersect(
                        &bounds((-10.0, -10.0, -10.0), (-5.0, -5.0, -5.0)),
                        &bounds((-6.0, -1.0, -1.0), (0.0, 0.0, 0.0)),
                    )
                    .to_string(),
                ));
                obs.push((
                    "nan".to_string(),
                    bounds_intersect(
                        &bounds((0.0, 0.0, 0.0), (f32::NAN, 1.0, 1.0)),
                        &bounds((0.0, 0.0, 0.0), (1.0, 1.0, 1.0)),
                    )
                    .to_string(),
                ));
            }
            "link-query-order" => {
                let mut index = SpatialIndex::new(root());
                index
                    .link(
                        linked(&owner, 3, 0, bounds((10.0, 10.0, 10.0), (20.0, 20.0, 20.0))),
                        collision(
                            CollisionFamily::Q1,
                            CollisionRole::Solid,
                            ActorCollisionShape::Box,
                        ),
                    )
                    .unwrap();
                index
                    .link(
                        linked(&owner, 7, 0, bounds((12.0, 12.0, 12.0), (18.0, 18.0, 18.0))),
                        collision(
                            CollisionFamily::Q1,
                            CollisionRole::Trigger,
                            ActorCollisionShape::Capsule,
                        ),
                    )
                    .unwrap();
                index
                    .link(
                        linked(&owner, 1, 0, bounds((11.0, 11.0, 11.0), (19.0, 19.0, 19.0))),
                        collision(
                            CollisionFamily::Q3,
                            CollisionRole::Solid,
                            ActorCollisionShape::Box,
                        ),
                    )
                    .unwrap();
                index
                    .link(
                        linked(
                            &owner,
                            9,
                            0,
                            bounds((400.0, 400.0, 400.0), (410.0, 410.0, 410.0)),
                        ),
                        collision(
                            CollisionFamily::Q3,
                            CollisionRole::Solid,
                            ActorCollisionShape::Model(2),
                        ),
                    )
                    .unwrap();
                index
                    .link(
                        linked(
                            &owner,
                            5,
                            0,
                            bounds((100.0, 100.0, 100.0), (300.0, 300.0, 300.0)),
                        ),
                        collision(
                            CollisionFamily::Q1,
                            CollisionRole::Solid,
                            ActorCollisionShape::Box,
                        ),
                    )
                    .unwrap();
                index
                    .link(
                        linked(
                            &owner,
                            2,
                            0,
                            bounds((-400.0, -400.0, -400.0), (-390.0, -390.0, -390.0)),
                        ),
                        collision(
                            CollisionFamily::Q2,
                            CollisionRole::Trigger,
                            ActorCollisionShape::Box,
                        ),
                    )
                    .unwrap();
                obs.push(("both".to_string(), slots(&index.query(&root(), None))));
                obs.push((
                    "solid".to_string(),
                    slots(&index.query(&root(), Some(CollisionRole::Solid))),
                ));
                obs.push((
                    "trigger".to_string(),
                    slots(&index.query(&root(), Some(CollisionRole::Trigger))),
                ));
                obs.push((
                    "reduced".to_string(),
                    slots(&index.query(&bounds((0.0, 0.0, 0.0), (50.0, 50.0, 50.0)), None)),
                ));
                obs.push((
                    "none".to_string(),
                    slots(&index.query(
                        &bounds((2000.0, 2000.0, 2000.0), (2010.0, 2010.0, 2010.0)),
                        None,
                    )),
                ));
            }
            "link-relink" => {
                let mut index = SpatialIndex::new(root());
                index
                    .link(
                        linked(&owner, 4, 0, bounds((10.0, 10.0, 10.0), (20.0, 20.0, 20.0))),
                        collision(
                            CollisionFamily::Q1,
                            CollisionRole::Solid,
                            ActorCollisionShape::Box,
                        ),
                    )
                    .unwrap();
                index
                    .link(
                        linked(
                            &owner,
                            4,
                            1,
                            bounds((-400.0, -400.0, -400.0), (-390.0, -390.0, -390.0)),
                        ),
                        collision(
                            CollisionFamily::Q1,
                            CollisionRole::Solid,
                            ActorCollisionShape::Box,
                        ),
                    )
                    .unwrap();
                obs.push((
                    "nearOld".to_string(),
                    slots(&index.query(&bounds((0.0, 0.0, 0.0), (50.0, 50.0, 50.0)), None)),
                ));
                obs.push((
                    "nearNew".to_string(),
                    slots(&index.query(
                        &bounds((-420.0, -420.0, -420.0), (-380.0, -380.0, -380.0)),
                        None,
                    )),
                ));
                obs.push((
                    "getOld".to_string(),
                    if index.get(&owner.actor(4, 0)).is_some() {
                        "found".to_string()
                    } else {
                        "null".to_string()
                    },
                ));
                obs.push((
                    "getNew".to_string(),
                    if index.get(&owner.actor(4, 1)).is_some() {
                        "found".to_string()
                    } else {
                        "null".to_string()
                    },
                ));
            }
            "unlink" => {
                let mut index = SpatialIndex::new(root());
                index
                    .link(
                        linked(
                            &owner,
                            10,
                            0,
                            bounds((10.0, 10.0, 10.0), (20.0, 20.0, 20.0)),
                        ),
                        collision(
                            CollisionFamily::Q1,
                            CollisionRole::Solid,
                            ActorCollisionShape::Box,
                        ),
                    )
                    .unwrap();
                index
                    .link(
                        linked(
                            &owner,
                            20,
                            0,
                            bounds((12.0, 12.0, 12.0), (18.0, 18.0, 18.0)),
                        ),
                        collision(
                            CollisionFamily::Q1,
                            CollisionRole::Solid,
                            ActorCollisionShape::Box,
                        ),
                    )
                    .unwrap();
                index
                    .link(
                        linked(
                            &owner,
                            30,
                            0,
                            bounds((14.0, 14.0, 14.0), (16.0, 16.0, 16.0)),
                        ),
                        collision(
                            CollisionFamily::Q3,
                            CollisionRole::Solid,
                            ActorCollisionShape::Box,
                        ),
                    )
                    .unwrap();
                index.unlink(&owner.actor(20, 0));
                index.unlink(&owner.actor(30, 5));
                obs.push(("after".to_string(), slots(&index.query(&root(), None))));
                obs.push((
                    "getRemoved".to_string(),
                    if index.get(&owner.actor(20, 0)).is_some() {
                        "found".to_string()
                    } else {
                        "null".to_string()
                    },
                ));
                obs.push((
                    "getKept".to_string(),
                    if index.get(&owner.actor(30, 0)).is_some() {
                        "found".to_string()
                    } else {
                        "null".to_string()
                    },
                ));
            }
            "cross-session" => {
                let mut index = SpatialIndex::new(root());
                index
                    .link(
                        linked(&owner, 1, 0, bounds((0.0, 0.0, 0.0), (1.0, 1.0, 1.0))),
                        collision(
                            CollisionFamily::Q1,
                            CollisionRole::Solid,
                            ActorCollisionShape::Box,
                        ),
                    )
                    .unwrap();
                let error = index
                    .link(
                        linked(&other, 2, 0, bounds((0.0, 0.0, 0.0), (1.0, 1.0, 1.0))),
                        collision(
                            CollisionFamily::Q1,
                            CollisionRole::Solid,
                            ActorCollisionShape::Box,
                        ),
                    )
                    .unwrap_err();
                obs.push(("error".to_string(), error));
            }
            "visit-stop" => {
                let mut index = SpatialIndex::new(root());
                for slot in 1..=5u32 {
                    let x = 10.0 + slot as f32;
                    index
                        .link(
                            linked(
                                &owner,
                                slot,
                                0,
                                bounds((x, 10.0, 10.0), (x + 4.0, 20.0, 20.0)),
                            ),
                            collision(
                                CollisionFamily::Q1,
                                CollisionRole::Solid,
                                ActorCollisionShape::Box,
                            ),
                        )
                        .unwrap();
                }
                let mut seen: Vec<String> = Vec::new();
                let mut visit = |actor: &SpatialActor| {
                    seen.push(actor.body.actor.slot().to_string());
                    if seen.len() >= 2 {
                        VisitAction::Stop
                    } else {
                        VisitAction::Continue
                    }
                };
                index.visit(&root(), &mut visit);
                obs.push(("seen".to_string(), seen.join(",")));
            }
            "visit-stop-sector" => {
                let mut index = SpatialIndex::new(root());
                for slot in 1..=3u32 {
                    let x = 10.0 + slot as f32;
                    index
                        .link(
                            linked(
                                &owner,
                                slot,
                                0,
                                bounds((x, 10.0, 10.0), (x + 4.0, 20.0, 20.0)),
                            ),
                            collision(
                                CollisionFamily::Q1,
                                CollisionRole::Solid,
                                ActorCollisionShape::Box,
                            ),
                        )
                        .unwrap();
                }
                index
                    .link(
                        linked(
                            &owner,
                            9,
                            0,
                            bounds((-400.0, -400.0, -400.0), (-390.0, -390.0, -390.0)),
                        ),
                        collision(
                            CollisionFamily::Q1,
                            CollisionRole::Solid,
                            ActorCollisionShape::Box,
                        ),
                    )
                    .unwrap();
                let mut seen: Vec<String> = Vec::new();
                let mut visit = |actor: &SpatialActor| {
                    seen.push(actor.body.actor.slot().to_string());
                    VisitAction::StopSector
                };
                index.visit(&root(), &mut visit);
                obs.push(("seen".to_string(), seen.join(",")));
            }
            "clear-relink" => {
                let mut index = SpatialIndex::new(root());
                index
                    .link(
                        linked(&owner, 5, 0, bounds((10.0, 10.0, 10.0), (20.0, 20.0, 20.0))),
                        collision(
                            CollisionFamily::Q1,
                            CollisionRole::Solid,
                            ActorCollisionShape::Box,
                        ),
                    )
                    .unwrap();
                index.clear();
                obs.push(("afterClear".to_string(), slots(&index.query(&root(), None))));
                index
                    .link(
                        linked(
                            &owner,
                            5,
                            0,
                            bounds((-400.0, -400.0, -400.0), (-390.0, -390.0, -390.0)),
                        ),
                        collision(
                            CollisionFamily::Q1,
                            CollisionRole::Solid,
                            ActorCollisionShape::Box,
                        ),
                    )
                    .unwrap();
                obs.push((
                    "afterRelink".to_string(),
                    slots(&index.query(&root(), None)),
                ));
            }
            "get" => {
                let mut index = SpatialIndex::new(root());
                index
                    .link(
                        linked(&owner, 6, 2, bounds((10.0, 10.0, 10.0), (20.0, 20.0, 20.0))),
                        collision(
                            CollisionFamily::Q1,
                            CollisionRole::Solid,
                            ActorCollisionShape::Box,
                        ),
                    )
                    .unwrap();
                let got = index.get(&owner.actor(6, 2));
                obs.push((
                    "hit".to_string(),
                    match got {
                        Some(actor) => {
                            let role = match actor.collision.role {
                                CollisionRole::Solid => "solid",
                                CollisionRole::Trigger => "trigger",
                            };
                            format!(
                                "{}:{}:{}",
                                actor.body.actor.slot(),
                                actor.body.actor.generation(),
                                role
                            )
                        }
                        None => "null".to_string(),
                    },
                ));
                obs.push((
                    "wrongGeneration".to_string(),
                    if index.get(&owner.actor(6, 3)).is_some() {
                        "found".to_string()
                    } else {
                        "null".to_string()
                    },
                ));
                obs.push((
                    "missingSlot".to_string(),
                    if index.get(&owner.actor(99, 0)).is_some() {
                        "found".to_string()
                    } else {
                        "null".to_string()
                    },
                ));
            }
            _ => {}
        }
        obs.sort();
        obs
    }

    #[test]
    fn overlap() {
        let a = Bounds {
            min: vec3(0.0, 0.0, 0.0),
            max: vec3(10.0, 10.0, 10.0),
        };
        let b = Bounds {
            min: vec3(5.0, 5.0, 5.0),
            max: vec3(15.0, 15.0, 15.0),
        };
        let c = Bounds {
            min: vec3(11.0, 0.0, 0.0),
            max: vec3(20.0, 10.0, 10.0),
        };
        assert!(bounds_overlap(&a, &b));
        assert!(!bounds_overlap(&a, &c));
    }

    #[test]
    fn spatial_goldens() {
        for &case in spatial_goldens::SPATIAL_CASES {
            let mut expected: Vec<(String, String)> = case
                .obs
                .iter()
                .map(|obs| (obs.key.to_string(), obs.value.to_string()))
                .collect();
            expected.sort();
            assert_eq!(run_case(case), expected, "spatial case {}", case.name);
        }
    }
}
