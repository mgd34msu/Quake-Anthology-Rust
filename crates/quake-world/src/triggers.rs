// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 trigger touch delivery.
//! Port of `src/world/actors/triggers.ts`.

use quake_contracts::identity::{same_actor, OwnedActor};
use quake_contracts::world::TouchContact;

use crate::body::BodyTable;
use crate::registry::SessionActorRegistry;
use crate::spatial::{bounds_intersect, SpatialIndex, VisitAction};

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
