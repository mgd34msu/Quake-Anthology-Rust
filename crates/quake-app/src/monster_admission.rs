// SPDX-License-Identifier: GPL-2.0-or-later
//! Monster admission policy.
//! Port of `src/app/bootstrap/simulation/monster-admission.ts`:
//! source trace policy, medium bits, geometry probes, relocation
//! queries, and placement obstruction errors.

use quake_content::monster_catalog::MonsterDefinitionReference;
use quake_contracts::identity::ActorId;
use quake_contracts::math::{Bounds, Vec3};
use quake_contracts::scene_trace::{
    LeafContentsKind, Q1MoveKind, TraceQuery, TraceResult, TraceShape,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MonsterSourceKind {
    Q1,
    Q2,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AuthoredMonster {
    pub actor: ActorId,
    pub source_ordinal: i32,
    pub classname: String,
}

pub struct MonsterSourceStrategy<'a> {
    pub kind: MonsterSourceKind,
    q1_contents: Option<&'a dyn Fn(Vec3) -> String>,
    q2_point_contents: Option<&'a dyn Fn(Vec3) -> i32>,
    set_route: &'a dyn Fn(&ActorId, Option<&ActorId>, f64) -> Result<(), String>,
}

impl<'a> MonsterSourceStrategy<'a> {
    pub fn q1(
        contents: &'a dyn Fn(Vec3) -> String,
        set_route: &'a dyn Fn(&ActorId, Option<&ActorId>, f64) -> Result<(), String>,
    ) -> Self {
        Self {
            kind: MonsterSourceKind::Q1,
            q1_contents: Some(contents),
            q2_point_contents: None,
            set_route,
        }
    }

    pub fn q2(
        point_contents: &'a dyn Fn(Vec3) -> i32,
        set_route: &'a dyn Fn(&ActorId, Option<&ActorId>, f64) -> Result<(), String>,
    ) -> Self {
        Self {
            kind: MonsterSourceKind::Q2,
            q1_contents: None,
            q2_point_contents: Some(point_contents),
            set_route,
        }
    }

    pub fn trace_policy(&self) -> quake_contracts::scene_trace::TracePolicy {
        match self.kind {
            MonsterSourceKind::Q1 => quake_contracts::scene_trace::TracePolicy::Q1 {
                movement: Q1MoveKind::Normal,
                hull: None,
                derived: false,
            },
            MonsterSourceKind::Q2 => quake_contracts::scene_trace::TracePolicy::Q2 {
                contents_mask: 1,
                leaf_contents: LeafContentsKind::Merged,
            },
        }
    }

    pub fn medium(&self, origin: Vec3) -> i32 {
        match self.kind {
            MonsterSourceKind::Q1 => {
                let contents = self
                    .q1_contents
                    .map(|contents| contents(origin))
                    .unwrap_or_default();
                q1_medium_contents(&contents)
            }
            MonsterSourceKind::Q2 => self
                .q2_point_contents
                .map(|point_contents| point_contents(origin) & 56)
                .unwrap_or(0),
        }
    }

    pub fn set_route(
        &self,
        actor: &ActorId,
        goal: Option<&ActorId>,
        pause_until: f64,
    ) -> Result<(), String> {
        (*self.set_route)(actor, goal, pause_until)
    }
}

fn q1_medium_contents(contents: &str) -> i32 {
    match contents {
        "water" => 32,
        "slime" => 16,
        "lava" => 8,
        _ => 0,
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct MonsterAdmissionProbe {
    pub body: quake_world::body::BodyState,
    pub solid: bool,
}

pub struct MonsterAdmission<'a> {
    pub requested_path: String,
    pub geometry_trace: &'a dyn Fn(&TraceQuery) -> TraceResult,
    pub body_for_actor: &'a dyn Fn(&ActorId) -> Option<quake_world::body::BodyState>,
}

impl<'a> MonsterAdmission<'a> {
    pub fn probe(
        &self,
        entry: &AuthoredMonster,
        strategy: &MonsterSourceStrategy<'_>,
        bounds: Bounds,
    ) -> MonsterAdmissionProbe {
        let body = (self.body_for_actor)(&entry.actor)
            .expect("Started selected monster has no shared body");
        let trace = (*self.geometry_trace)(&TraceQuery {
            start: body.origin,
            end: body.origin,
            shape: TraceShape::Box { bounds },
            target: quake_contracts::scene_trace::QueryTarget::World,
            policy: strategy.trace_policy(),
            pass_actor: Some(entry.actor.clone()),
        });
        MonsterAdmissionProbe {
            solid: trace.fields().start_solid || trace.fields().all_solid,
            body,
        }
    }

    pub fn query(
        &self,
        entry: &AuthoredMonster,
        strategy: &MonsterSourceStrategy<'_>,
    ) -> TraceQuery {
        TraceQuery {
            start: vec3_zero(),
            end: vec3_zero(),
            shape: TraceShape::Point,
            target: quake_contracts::scene_trace::QueryTarget::World,
            policy: strategy.trace_policy(),
            pass_actor: Some(entry.actor.clone()),
        }
    }

    pub fn obstructed(
        &self,
        entry: &AuthoredMonster,
        definition: &MonsterDefinitionReference,
    ) -> String {
        format!(
            "Selected monster placement obstructed in {}: source {} {} -> {}/{}",
            self.requested_path,
            entry.source_ordinal,
            entry.classname,
            definition.provider,
            definition.classname
        )
    }
}

fn vec3_zero() -> Vec3 {
    quake_contracts::math::vec3(0.0, 0.0, 0.0)
}
