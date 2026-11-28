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
