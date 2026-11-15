// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 aim core (`PF_aim`). Port of `src/world/gameplay/q1-aim.ts`.
//!
//! Pure selection logic: a straight ahead trace may end the call early;
//! otherwise visible targets compete by alignment (`dot >= best`, ties
//! keep the later target) and the winner's height correction preserves
//! horizontal aim. All scene interaction is injected through
//! [`Q1AimTargets`].

use quake_contracts::identity::ActorId;
use quake_contracts::math::Vec3;

use crate::body::BodyState;

/// Aim target services (`Q1AimTargets`): actors in native source slot
/// order, with body reads, eligibility, and a point trace.
pub trait Q1AimTargets {
    /// Target actors in native source slot order.
    fn targets(&self) -> &[ActorId];
    fn body(&self, actor: &ActorId) -> Option<BodyState>;
    fn eligible(&self, actor: &ActorId) -> bool;
    fn trace(&self, start: Vec3, end: Vec3) -> Option<ActorId>;
}

fn store(value: f64) -> f64 {
    // `NumericOperations.store`: always binary32 (`Math.fround`).
    (value as f32) as f64
}

fn dot(a: (f64, f64, f64), b: (f64, f64, f64)) -> f64 {
    (a.0 * b.0 + a.1 * b.1) + a.2 * b.2
}

fn subtract(a: (f64, f64, f64), b: (f64, f64, f64)) -> (f64, f64, f64) {
    (store(a.0 - b.0), store(a.1 - b.1), store(a.2 - b.2))
}

fn scale(a: (f64, f64, f64), factor: f64) -> (f64, f64, f64) {
    (
        store(a.0 * factor),
        store(a.1 * factor),
        store(a.2 * factor),
    )
}

fn normalize(vector: &mut (f64, f64, f64)) {
    let length = dot(*vector, *vector).sqrt();
    // Donor "preserve" rule: a zero length leaves the vector untouched.
    if length != 0.0 {
        let factor = 1.0 / length;
        *vector = scale(*vector, factor);
    }
}

fn to_vec3(vector: (f64, f64, f64)) -> Vec3 {
    Vec3 {
        x: store(vector.0) as f32,
        y: store(vector.1) as f32,
        z: store(vector.2) as f32,
    }
}

/// `aimQ1(origin, forward, threshold, targets)`: PF_aim's speed
/// argument is unused; target height correction preserves horizontal aim.
pub fn aim_q1<T: Q1AimTargets>(origin: Vec3, forward: Vec3, threshold: f64, targets: &T) -> Vec3 {
    let origin_f = (origin.x as f64, origin.y as f64, origin.z as f64);
    let forward_f = (forward.x as f64, forward.y as f64, forward.z as f64);
    let start = (origin_f.0, origin_f.1, store(origin_f.2 + 20.0));
    let end = (
        store(start.0 + 2048.0 * forward_f.0),
        store(start.1 + 2048.0 * forward_f.1),
        store(start.2 + 2048.0 * forward_f.2),
    );
    if let Some(straight) = targets.trace(to_vec3(start), to_vec3(end)) {
        if targets.eligible(&straight) {
            return forward;
        }
    }
    let mut best = threshold;
    let mut selected: Option<Vec3> = None;
    for actor in targets.targets() {
        if !targets.eligible(actor) {
            continue;
        }
        let Some(body) = targets.body(actor) else {
            continue;
        };
        let origin_b = (
            body.origin.x as f64,
            body.origin.y as f64,
            body.origin.z as f64,
        );
        let center = (
            store(origin_b.0 + 0.5 * (body.bounds.min.x as f64 + body.bounds.max.x as f64)),
            store(origin_b.1 + 0.5 * (body.bounds.min.y as f64 + body.bounds.max.y as f64)),
            store(origin_b.2 + 0.5 * (body.bounds.min.z as f64 + body.bounds.max.z as f64)),
        );
        let mut direction = subtract(center, start);
        normalize(&mut direction);
        let distance = dot(direction, forward_f);
        if distance < best {
            continue;
        }
        if let Some(hit) = targets.trace(to_vec3(start), to_vec3(center)) {
            if hit.equals(actor) {
                best = distance;
                selected = Some(body.origin);
            }
        }
    }
    let Some(selected) = selected else {
        return forward;
    };
    let delta = subtract(
        (selected.x as f64, selected.y as f64, selected.z as f64),
        origin_f,
    );
    let mut end = scale(forward_f, dot(delta, forward_f));
    end.2 = delta.2;
    normalize(&mut end);
    to_vec3(end)
}

#[cfg(test)]
#[path = "aim_goldens.rs"]
mod aim_goldens;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::aim::aim_goldens::{AimActor, AimCase, AimVec, AIM_CASES};
    use quake_contracts::identity::create_identity_owner;
    use quake_contracts::math::{bounds as mk_bounds, vec3};
    use std::cell::Cell;
    use std::cell::RefCell;

    fn bits(vector: Vec3) -> (u32, u32, u32) {
        (vector.x.to_bits(), vector.y.to_bits(), vector.z.to_bits())
    }

    fn vec_from(vector: AimVec) -> Vec3 {
        vec3(
            f32::from_bits(vector.x),
            f32::from_bits(vector.y),
            f32::from_bits(vector.z),
        )
    }

    struct AimFixtures {
        actors: Vec<ActorId>,
        fixtures: Vec<AimActor>,
        calls: Cell<usize>,
        recorded: RefCell<Vec<(Vec3, Vec3)>>,
        hits: Vec<Option<usize>>,
    }

    impl Q1AimTargets for AimFixtures {
        fn targets(&self) -> &[ActorId] {
            &self.actors
        }

        fn body(&self, actor: &ActorId) -> Option<BodyState> {
            let index = self.actors.iter().position(|id| id == actor)?;
            let body = self.fixtures[index].body.as_ref()?;
            Some(BodyState {
                origin: vec_from(body.origin),
                angles: vec3(0.0, 0.0, 0.0),
                velocity: vec3(0.0, 0.0, 0.0),
                bounds: mk_bounds(vec_from(body.min), vec_from(body.max)),
                ground: None,
            })
        }

        fn eligible(&self, actor: &ActorId) -> bool {
            match self.actors.iter().position(|id| id == actor) {
                Some(index) => self.fixtures[index].eligible,
                None => false,
            }
        }

        fn trace(&self, start: Vec3, end: Vec3) -> Option<ActorId> {
            let call = self.calls.get();
            self.calls.set(call + 1);
            self.recorded.borrow_mut().push((start, end));
            self.hits
                .get(call)
                .copied()
                .flatten()
                .map(|hit| self.actors[hit].clone())
        }
    }

    fn run_case(case: &AimCase) {
        let owner = create_identity_owner("qcaim-test");
        let actors: Vec<ActorId> = case
            .actors
            .iter()
            .enumerate()
            .map(|(index, _)| owner.actor(index as u32, 0))
            .collect();
        let fixtures = AimFixtures {
            actors: actors.clone(),
            fixtures: case.actors.to_vec(),
            calls: Cell::new(0),
            recorded: RefCell::new(Vec::new()),
            hits: case.trace.to_vec(),
        };
        let result = aim_q1(
            vec_from(case.origin),
            vec_from(case.forward),
            f64::from_bits(case.threshold),
            &fixtures,
        );
        assert_eq!(
            bits(result),
            (case.expected.x, case.expected.y, case.expected.z),
            "aim result {}",
            case.name
        );
        let recorded = fixtures.recorded.borrow();
        assert_eq!(
            recorded.len(),
            case.trace_calls.len(),
            "trace calls {}",
            case.name
        );
        for (index, ((start, end), (expected_start, expected_end))) in
            recorded.iter().zip(case.trace_calls.iter()).enumerate()
        {
            assert_eq!(
                bits(*start),
                {
                    let v = vec_from(*expected_start);
                    (v.x.to_bits(), v.y.to_bits(), v.z.to_bits())
                },
                "{} call {index} start",
                case.name
            );
            assert_eq!(
                bits(*end),
                {
                    let v = vec_from(*expected_end);
                    (v.x.to_bits(), v.y.to_bits(), v.z.to_bits())
                },
                "{} call {index} end",
                case.name
            );
        }
    }

    #[test]
    fn aim_matches_oracle() {
        for case in AIM_CASES {
            run_case(case);
        }
    }
}
