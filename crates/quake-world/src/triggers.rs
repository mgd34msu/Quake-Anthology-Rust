// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 trigger touch delivery.
//! Port of `src/world/actors/triggers.ts`.

use quake_contracts::identity::{same_actor, OwnedActor};
use quake_contracts::world::TouchContact;

use crate::body::BodyTable;
use crate::registry::SessionActorRegistry;
use crate::spatial::{bounds_intersect, SpatialIndex, VisitAction};

#[path = "triggers_goldens.rs"]
mod triggers_goldens;

pub struct Q1TriggerServices<'a> {
    pub actors: &'a SessionActorRegistry,
    pub bodies: &'a BodyTable,
    pub spatial: &'a SpatialIndex,
    pub is_trigger: &'a dyn Fn(&OwnedActor) -> bool,
}

/// Q1 visits live spatial links; nested touches may remove or relink
/// either actor (live checks run before and after every candidate).
pub fn touch_q1_triggers(
    services: &Q1TriggerServices,
    actor: &OwnedActor,
    touch: &mut impl FnMut(TouchContact),
) {
    let Some(linked) = services.bodies.linked(actor.id()) else {
        return;
    };
    if !services.actors.is_live(actor.id()) {
        return;
    }
    let mut visit = |candidate: &crate::spatial::SpatialActor| {
        if !services.actors.is_live(actor.id()) {
            return VisitAction::Stop;
        }
        let id = &candidate.body.actor;
        if candidate.collision.role == crate::spatial::CollisionRole::Trigger
            && !same_actor(id, actor.id())
        {
            let trigger = services.actors.resolve_owned(id);
            let current = services.bodies.linked(id);
            let moving = services.bodies.linked(actor.id());
            if let (Some(trigger), Some(current), Some(moving)) = (trigger, current, moving) {
                if (services.is_trigger)(&trigger)
                    && bounds_intersect(&current.absolute_bounds, &moving.absolute_bounds)
                {
                    touch(TouchContact {
                        self_actor: trigger,
                        other: actor.id().clone(),
                        plane: None,
                        surface: None,
                    });
                }
            }
        }
        if services.actors.is_live(actor.id()) {
            VisitAction::Continue
        } else {
            VisitAction::Stop
        }
    };
    services.spatial.visit(&linked.absolute_bounds, &mut visit);
}

#[cfg(test)]
mod tests {
    use std::collections::{HashMap, HashSet};

    use quake_contracts::identity::OwnedActor;
    use quake_contracts::math::{vec3, Bounds};

    use super::*;
    use crate::body::BodyState;
    use crate::collision2::CollisionFamily;
    use crate::spatial::{ActorCollision, ActorCollisionShape, CollisionRole};

    fn bounds(min: (f32, f32, f32), max: (f32, f32, f32)) -> Bounds {
        Bounds {
            min: vec3(min.0, min.1, min.2),
            max: vec3(max.0, max.1, max.2),
        }
    }

    fn root() -> Bounds {
        bounds((-512.0, -512.0, -512.0), (512.0, 512.0, 512.0))
    }

    struct Setup {
        actors: SessionActorRegistry,
        bodies: BodyTable,
        spatial: SpatialIndex,
        collisions: HashMap<u32, CollisionRole>,
    }

    impl Setup {
        fn new(collisions: &[(u32, CollisionRole)]) -> Self {
            Self {
                actors: SessionActorRegistry::new(65536),
                bodies: BodyTable::new(),
                spatial: SpatialIndex::new(root()),
                collisions: collisions.iter().copied().collect(),
            }
        }

        fn link_actor(&mut self, bounds: Bounds) -> OwnedActor {
            let actor = self.actors.allocate("test:mod", "test:thing");
            self.bodies.write(
                &actor,
                BodyState {
                    origin: vec3(0.0, 0.0, 0.0),
                    angles: vec3(0.0, 0.0, 0.0),
                    velocity: vec3(0.0, 0.0, 0.0),
                    bounds,
                    ground: None,
                },
            );
            self.bodies.link(&actor, None);
            let linked = self.bodies.linked(actor.id()).expect("linked");
            let role = *self.collisions.get(&actor.id().slot()).expect("collision");
            self.spatial
                .link(
                    linked,
                    ActorCollision {
                        family: CollisionFamily::Q1,
                        shape: ActorCollisionShape::Box,
                        contents: -1,
                        owner: None,
                        q3_owner: None,
                        role,
                        monster: false,
                        dead_monster: false,
                        q1_corpse: false,
                    },
                )
                .expect("link");
            actor
        }

        fn release(&mut self, actor: &OwnedActor) {
            self.actors.release(actor);
            self.bodies.remove(actor.id());
            self.spatial.unlink(actor.id());
        }
    }

    fn run_case(case: &triggers_goldens::TriggerCase) -> Vec<(String, String)> {
        let mut obs: Vec<(String, String)> = Vec::new();
        let (mut setup, mover, triggers): (Setup, OwnedActor, HashSet<u32>) = match case.name {
            "no-linked" => {
                let mut setup = Setup::new(&[(0, CollisionRole::Solid)]);
                let mover = setup.actors.allocate("test:mod", "test:thing");
                setup.bodies.write(
                    &mover,
                    BodyState {
                        origin: vec3(0.0, 0.0, 0.0),
                        angles: vec3(0.0, 0.0, 0.0),
                        velocity: vec3(0.0, 0.0, 0.0),
                        bounds: bounds((0.0, 0.0, 0.0), (10.0, 10.0, 10.0)),
                        ground: None,
                    },
                );
                (setup, mover, HashSet::new())
            }
            "dead-at-entry" => {
                let mut setup = Setup::new(&[(0, CollisionRole::Solid)]);
                let mover = setup.link_actor(bounds((0.0, 0.0, 0.0), (10.0, 10.0, 10.0)));
                setup.release(&mover);
                (setup, mover, HashSet::new())
            }
            "one-trigger" => {
                let mut setup =
                    Setup::new(&[(0, CollisionRole::Solid), (1, CollisionRole::Trigger)]);
                let mover = setup.link_actor(bounds((0.0, 0.0, 0.0), (10.0, 10.0, 10.0)));
                setup.link_actor(bounds((5.0, 5.0, 5.0), (15.0, 15.0, 15.0)));
                (setup, mover, HashSet::from([1]))
            }
            "skip-same" => {
                let mut setup = Setup::new(&[(0, CollisionRole::Trigger)]);
                let mover = setup.link_actor(bounds((0.0, 0.0, 0.0), (10.0, 10.0, 10.0)));
                (setup, mover, HashSet::from([0]))
            }
            "skip-nontrigger" => {
                let mut setup =
                    Setup::new(&[(0, CollisionRole::Solid), (1, CollisionRole::Trigger)]);
                let mover = setup.link_actor(bounds((0.0, 0.0, 0.0), (10.0, 10.0, 10.0)));
                setup.link_actor(bounds((5.0, 5.0, 5.0), (15.0, 15.0, 15.0)));
                (setup, mover, HashSet::new())
            }
            "multi-trigger" => {
                let mut setup = Setup::new(&[
                    (0, CollisionRole::Solid),
                    (1, CollisionRole::Trigger),
                    (2, CollisionRole::Trigger),
                ]);
                let mover = setup.link_actor(bounds((0.0, 0.0, 0.0), (10.0, 10.0, 10.0)));
                setup.link_actor(bounds((5.0, 5.0, 5.0), (15.0, 15.0, 15.0)));
                setup.link_actor(bounds((6.0, 6.0, 6.0), (16.0, 16.0, 16.0)));
                (setup, mover, HashSet::from([1, 2]))
            }
            "no-overlap" => {
                let mut setup =
                    Setup::new(&[(0, CollisionRole::Solid), (1, CollisionRole::Trigger)]);
                let mover = setup.link_actor(bounds((0.0, 0.0, 0.0), (10.0, 10.0, 10.0)));
                setup.link_actor(bounds((400.0, 400.0, 400.0), (410.0, 410.0, 410.0)));
                (setup, mover, HashSet::from([1]))
            }
            "skip-dead-candidate" => {
                let mut setup =
                    Setup::new(&[(0, CollisionRole::Solid), (1, CollisionRole::Trigger)]);
                let mover = setup.link_actor(bounds((0.0, 0.0, 0.0), (10.0, 10.0, 10.0)));
                let dead = setup.link_actor(bounds((5.0, 5.0, 5.0), (15.0, 15.0, 15.0)));
                setup.release(&dead);
                (setup, mover, HashSet::from([1]))
            }
            _ => return obs,
        };
        let mut touches: Vec<TouchContact> = Vec::new();
        let services = Q1TriggerServices {
            actors: &setup.actors,
            bodies: &setup.bodies,
            spatial: &setup.spatial,
            is_trigger: &|actor: &OwnedActor| triggers.contains(&actor.id().slot()),
        };
        let mut touch = |contact: TouchContact| touches.push(contact);
        touch_q1_triggers(&services, &mover, &mut touch);
        let rendered = touches
            .iter()
            .map(|contact| {
                format!(
                    "self={}:{} other={}:{} plane={} surface={}",
                    contact.self_actor.id().slot(),
                    contact.self_actor.id().generation(),
                    contact.other.slot(),
                    contact.other.generation(),
                    if contact.plane.is_none() { "null" } else { "?" },
                    if contact.surface.is_none() {
                        "null"
                    } else {
                        "?"
                    },
                )
            })
            .collect::<Vec<_>>()
            .join(";");
        obs.push(("touches".to_string(), rendered));
        obs.sort();
        obs
    }

    #[test]
    fn trigger_goldens() {
        for &case in triggers_goldens::TRIGGER_CASES {
            let mut expected: Vec<(String, String)> = case
                .obs
                .iter()
                .map(|obs| (obs.key.to_string(), obs.value.to_string()))
                .collect();
            expected.sort();
            assert_eq!(run_case(case), expected, "trigger case {}", case.name);
        }
    }
}
