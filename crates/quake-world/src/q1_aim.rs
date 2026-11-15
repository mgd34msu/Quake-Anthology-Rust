// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 PF_aim targeting.
//! Port of `src/world/gameplay/q1-aim.ts` (`aimQ1`): the
//! straight trace wins immediately; otherwise the best aligned
//! visible target keeps its horizontal aim with a height
//! correction. `PF_aim`'s speed argument is unused.

use quake_contracts::identity::{same_actor, ActorId};
use quake_contracts::math::{Bounds, Vec3};

/// Target body state the aim consults.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BodyState {
    pub origin: Vec3,
    pub bounds: Bounds,
}

/// Target queries `aimQ1` needs.
pub trait Q1AimTargets {
    fn body(&self, actor: &ActorId) -> Option<BodyState>;
    fn eligible(&self, actor: &ActorId) -> bool;
    fn trace(&self, start: Vec3, end: Vec3) -> Option<ActorId>;
}

fn dot(a: Vec3, b: Vec3) -> f32 {
    a.x * b.x + a.y * b.y + a.z * b.z
}

fn length(value: Vec3) -> f32 {
    dot(value, value).sqrt()
}

fn normalize(value: Vec3) -> Vec3 {
    let scale = length(value);
    if scale == 0.0 {
        return value;
    }
    Vec3 {
        x: value.x / scale,
        y: value.y / scale,
        z: value.z / scale,
    }
}

/// PF_aim's speed argument is unused; target height correction
/// preserves horizontal aim.
pub fn aim_q1(
    origin: Vec3,
    forward: Vec3,
    threshold: f32,
    targets: &[ActorId],
    queries: &dyn Q1AimTargets,
) -> Vec3 {
    let start = Vec3 {
        x: origin.x,
        y: origin.y,
        z: (origin.z + 20.0) as f32,
    };
    let end = Vec3 {
        x: start.x + forward.x * 2048.0,
        y: start.y + forward.y * 2048.0,
        z: start.z + forward.z * 2048.0,
    };
    if let Some(straight) = queries.trace(start, end) {
        if queries.eligible(&straight) {
            return forward;
        }
    }
    // Native source slot order: equal alignment selects the
    // later visible target.
    let mut best = threshold;
    let mut selected: Option<Vec3> = None;
    for actor in targets {
        if !queries.eligible(actor) {
            continue;
        }
        let Some(body) = queries.body(actor) else {
            continue;
        };
        let end = Vec3 {
            x: (body.origin.x + 0.5 * (body.bounds.min.x + body.bounds.max.x)) as f32,
            y: (body.origin.y + 0.5 * (body.bounds.min.y + body.bounds.max.y)) as f32,
            z: (body.origin.z + 0.5 * (body.bounds.min.z + body.bounds.max.z)) as f32,
        };
        let direction = normalize(Vec3 {
            x: end.x - start.x,
            y: end.y - start.y,
            z: end.z - start.z,
        });
        let distance = dot(direction, forward);
        if distance < best {
            continue;
        }
        if queries
            .trace(start, end)
            .is_some_and(|hit| same_actor(&hit, actor))
        {
            best = distance;
            selected = Some(body.origin);
        }
    }
    let Some(selected) = selected else {
        return forward;
    };
    let delta = Vec3 {
        x: selected.x - origin.x,
        y: selected.y - origin.y,
        z: selected.z - origin.z,
    };
    let alignment = dot(delta, forward);
    normalize(Vec3 {
        x: forward.x * alignment,
        y: forward.y * alignment,
        z: delta.z,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use quake_contracts::identity::create_identity_owner;

    struct Mock {
        bodies: Vec<Option<BodyState>>,
        eligible: Vec<bool>,
        hits: Vec<Option<usize>>,
    }

    impl Q1AimTargets for Mock {
        fn body(&self, _actor: &ActorId) -> Option<BodyState> {
            None
        }
        fn eligible(&self, _actor: &ActorId) -> bool {
            true
        }
        fn trace(&self, _start: Vec3, _end: Vec3) -> Option<ActorId> {
            None
        }
    }

    #[test]
    fn keeps_forward_without_targets() {
        let owner = create_identity_owner("aim");
        let actor = owner.actor(1, 0);
        let forward = Vec3 { x: 1.0, y: 0.0, z: 0.0 };
        let mock = Mock {
            bodies: vec![None],
            eligible: vec![true],
            hits: vec![None],
        };
        assert_eq!(
            aim_q1(
                Vec3 { x: 0.0, y: 0.0, z: 0.0 },
                forward,
                0.9,
                &[actor],
                &mock
            ),
            forward
        );
    }
}
