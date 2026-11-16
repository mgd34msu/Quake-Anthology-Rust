// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 pusher movement kernels.
//! Port of `src/movement/q1/pusher.ts`: the pure halves
//! (`overlap`/`rider` classification, the zero-displacement fast
//! path, and the solid/corpse collapse shape) plus the
//! service-driven transaction (`pushQ1Pusher`/`moveQ1Pusher`/
//! `stepQ1Pusher`) over the [`PusherServices`] host seam.

use quake_contracts::math::{Bounds, Vec3};

/// `overlap` in `movement/q1/pusher.ts`.
pub fn overlap(a: &Bounds, b: &Bounds) -> bool {
    a.min.x < b.max.x
        && a.min.y < b.max.y
        && a.min.z < b.max.z
        && a.max.x > b.min.x
        && a.max.y > b.min.y
        && a.max.z > b.min.z
}

/// `rider` in `movement/q1/pusher.ts`: an on-ground actor whose
/// ground is the pusher.
pub fn rider(onground: bool, ground_actor: Option<&str>, pusher: &str) -> bool {
    onground && ground_actor == Some(pusher)
}

/// Zero-displacement fast path (`pushQ1Pusher`): only local time
/// advances.
pub fn is_stationary(displacement: Vec3, angular: Vec3) -> bool {
    displacement.x == 0.0
        && displacement.y == 0.0
        && displacement.z == 0.0
        && angular.x == 0.0
        && angular.y == 0.0
        && angular.z == 0.0
}

/// `Q1_MOVE_*` ids in `movement/q1/types.ts` (canonical values from
/// `crate::constants`): NONE 0, WALK 3, PUSH 7, NOCLIP 8.
pub const Q1_MOVE_NONE: i32 = crate::constants::Q1_MOVE_NONE as i32;
/// `Q1_MOVE_PUSH`.
pub const Q1_MOVE_PUSH: i32 = crate::constants::Q1_MOVE_PUSH as i32;
/// `Q1_MOVE_WALK`.
pub const Q1_MOVE_WALK: i32 = crate::constants::Q1_MOVE_WALK as i32;
/// `Q1_MOVE_NOCLIP`.
pub const Q1_MOVE_NOCLIP: i32 = crate::constants::Q1_MOVE_NOCLIP as i32;
/// `Q1_FLAG_ONGROUND` (512).
pub const Q1_FLAG_ONGROUND: i32 = crate::constants::Q1_FLAG_ONGROUND as i32;

/// Whether a mover type is skipped by the pusher sweep.
pub fn move_type_skipped(move_type: i32) -> bool {
    move_type == Q1_MOVE_PUSH || move_type == Q1_MOVE_NONE || move_type == Q1_MOVE_NOCLIP
}

/// Collapsed bounds for not/trigger/corpse solids: `min = max =
/// (0, 0, bounds.min.z)`.
pub fn collapse_bounds(bounds: &Bounds) -> Bounds {
    let minimum = Vec3 {
        x: 0.0,
        y: 0.0,
        z: bounds.min.z,
    };
    Bounds {
        min: minimum,
        max: minimum,
    }
}

/// Whether the solid must collapse after a successful push.
pub fn must_collapse(solid: &str) -> bool {
    solid == "not" || solid == "trigger" || solid == "corpse"
}

/// Native Q1 pusher source merge: physical plus source ltime,
/// think time, and flags.
pub fn merge_native_pusher(
    physical: Option<(f64, f64, i32)>,
    source: Option<(f64, f64, i32)>,
) -> Option<(f64, f64, i32)> {
    match (physical, source) {
        (Some(value), Some(source_value)) => Some(source_value),
        (Some(value), None) => Some(value),
        _ => None,
    }
}

/// Whether the merge writes back to the source.
pub fn merge_writes(physical_present: bool) -> bool {
    physical_present
}

fn add(a: Vec3, b: Vec3) -> Vec3 {
    Vec3 {
        x: a.x + b.x,
        y: a.y + b.y,
        z: a.z + b.z,
    }
}

fn sub(a: Vec3, b: Vec3) -> Vec3 {
    Vec3 {
        x: a.x - b.x,
        y: a.y - b.y,
        z: a.z - b.z,
    }
}

fn scale(v: Vec3, s: f32) -> Vec3 {
    Vec3 {
        x: v.x * s,
        y: v.y * s,
        z: v.z * s,
    }
}

/// Pusher record (`Q1PhysicsEntity` kernel view): plain data the host
/// owns; the transaction reads/writes through [`PusherServices`].
#[derive(Clone, Debug, PartialEq)]
pub struct PusherEntity {
    pub actor: String,
    pub origin: Vec3,
    pub angles: Vec3,
    pub velocity: Vec3,
    pub angular_velocity: Vec3,
    pub bounds: Bounds,
    pub absolute_bounds: Bounds,
    pub move_type: i32,
    pub flags: i32,
    pub ground_actor: Option<String>,
    pub solid: String,
    pub local_time: f64,
    pub next_think: f64,
}

impl PusherEntity {
    pub fn zero(actor: &str) -> Self {
        Self {
            actor: actor.to_string(),
            origin: Vec3::default(),
            angles: Vec3::default(),
            velocity: Vec3::default(),
            angular_velocity: Vec3::default(),
            bounds: Bounds::default(),
            absolute_bounds: Bounds::default(),
            move_type: Q1_MOVE_NONE,
            flags: 0,
            ground_actor: None,
            solid: "bsp".to_string(),
            local_time: 0.0,
            next_think: 0.0,
        }
    }
}

/// Host seam (`Q1PusherServices` in `movement/q1/types.ts`): trace/
/// write/link/cache callbacks stay with the world host; the
/// transaction algorithm is host-independent.
pub trait PusherServices {
    fn read(&self, actor: &str) -> Option<PusherEntity>;
    fn candidates(&self) -> Vec<String>;
    fn write(&mut self, entity: PusherEntity);
    fn link(&mut self, actor: &str, touch_triggers: bool);
    fn collision_enabled(&mut self, actor: &str, enabled: bool);
    /// `testPosition`: `"none"` (no hit) blocks, anything else passes.
    fn test_position(&self, entity: &PusherEntity) -> bool;
    /// `push` (`SV_PushEntity`): returns the moved entity or `None`
    /// when the actor was removed mid-push.
    fn push(&mut self, entity: PusherEntity, displacement: Vec3) -> Option<PusherEntity>;
    fn blocked(&mut self, pusher: &str, obstacle: &str);
    fn think(&mut self, pusher: &str);
}

/// Transaction input (`Q1PushInput`).
#[derive(Clone, Debug, PartialEq)]
pub struct PushInput {
    pub actor: String,
    pub displacement: Vec3,
    pub angular_displacement: Vec3,
    pub elapsed_seconds: f64,
}

/// Velocity-driven input (`Q1PusherInput`).
#[derive(Clone, Debug, PartialEq)]
pub struct MoveInput {
    pub actor: String,
    pub elapsed_seconds: f64,
    pub movement: MoveKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MoveKind {
    Translate,
    Rotate,
}

/// Transaction outcome (`Q1PusherResult`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PusherResult {
    pub actor: String,
    pub status: PusherStatus,
    pub moved: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PusherStatus {
    Moved,
    Blocked,
    ActorRemoved,
}

fn pusher_axes(neg_angular: Vec3) -> (Vec3, Vec3, Vec3) {
    let mut forward = quake_contracts::math::MutableVec3::default();
    let mut right = quake_contracts::math::MutableVec3::default();
    let mut up = quake_contracts::math::MutableVec3::default();
    quake_core::math::donor_angle_vectors(
        neg_angular,
        Some(&mut forward),
        Some(&mut right),
        Some(&mut up),
    );
    (
        Vec3 {
            x: forward.x,
            y: forward.y,
            z: forward.z,
        },
        Vec3 {
            x: right.x,
            y: right.y,
            z: right.z,
        },
        Vec3 {
            x: up.x,
            y: up.y,
            z: up.z,
        },
    )
}

fn is_rider(entity: &PusherEntity, pusher: &str) -> bool {
    entity.flags & Q1_FLAG_ONGROUND != 0 && entity.ground_actor.as_deref() == Some(pusher)
}

fn removed_result(actor: &str, moved: Vec<String>) -> PusherResult {
    PusherResult {
        actor: actor.to_string(),
        status: PusherStatus::ActorRemoved,
        moved,
    }
}

/// `moveQ1Pusher` (`movement/q1/pusher.ts`): velocity-driven entry;
/// displacement callers share the same transaction.
pub fn move_q1_pusher<S: PusherServices>(services: &mut S, input: &MoveInput) -> PusherResult {
    let Some(pusher) = services.read(&input.actor) else {
        return removed_result(&input.actor, Vec::new());
    };
    let motion = match input.movement {
        MoveKind::Rotate => pusher.angular_velocity,
        MoveKind::Translate => pusher.velocity,
    };
    let delta = scale(motion, input.elapsed_seconds as f32);
    let zero = Vec3::default();
    push_q1_pusher(
        services,
        &PushInput {
            actor: input.actor.clone(),
            elapsed_seconds: input.elapsed_seconds,
            displacement: if input.movement == MoveKind::Translate {
                delta
            } else {
                zero
            },
            angular_displacement: if input.movement == MoveKind::Rotate {
                delta
            } else {
                zero
            },
        },
    )
}

/// `pushQ1Pusher` (`movement/q1/pusher.ts`): one source pusher
/// transaction with full blocked-rollback semantics.
pub fn push_q1_pusher<S: PusherServices>(services: &mut S, input: &PushInput) -> PusherResult {
    let Some(pusher) = services.read(&input.actor) else {
        return removed_result(&input.actor, Vec::new());
    };
    let actor = pusher.actor.clone();
    if !input.elapsed_seconds.is_finite() || input.elapsed_seconds < 0.0 {
        panic!("Invalid pusher interval");
    }
    let original_origin = pusher.origin;
    let original_angles = pusher.angles;
    let original_bounds = pusher.absolute_bounds;
    let delta = input.displacement;
    let angular = input.angular_displacement;
    let rotating = angular.x != 0.0 || angular.y != 0.0 || angular.z != 0.0;
    if is_stationary(delta, angular) {
        let mut stored = pusher;
        stored.local_time += input.elapsed_seconds;
        services.write(stored);
        return PusherResult {
            actor,
            status: PusherStatus::Moved,
            moved: Vec::new(),
        };
    }
    let mut moved_pusher = pusher.clone();
    moved_pusher.origin = add(pusher.origin, delta);
    moved_pusher.angles = add(pusher.angles, angular);
    moved_pusher.local_time += input.elapsed_seconds;
    services.write(moved_pusher);
    services.link(&actor, false);
    let Some(linked) = services.read(&actor) else {
        return removed_result(&actor, Vec::new());
    };
    let pusher_bounds = if !rotating {
        Bounds {
            min: add(original_bounds.min, delta),
            max: add(original_bounds.max, delta),
        }
    } else {
        linked.absolute_bounds
    };
    let axes = pusher_axes(scale(angular, -1.0));
    let mut pushed: Vec<(String, Vec3, Vec3)> = Vec::new();
    for candidate in services.candidates() {
        let Some(mut entity) = services.read(&candidate) else {
            continue;
        };
        if entity.actor == actor {
            continue;
        }
        if move_type_skipped(entity.move_type) {
            continue;
        }
        if !is_rider(&entity, &actor) {
            if !overlap(&entity.absolute_bounds, &pusher_bounds) {
                continue;
            }
            if !services.test_position(&entity) {
                continue;
            }
        }
        if entity.move_type != Q1_MOVE_WALK {
            entity.flags &= !Q1_FLAG_ONGROUND;
        }
        let original = entity.origin;
        pushed.push((candidate.clone(), original, entity.angles));
        let mut displacement = delta;
        if rotating {
            displacement = rotating_displacement(entity.origin, delta, linked.origin, axes.0, axes.1, axes.2);
        }
        services.collision_enabled(&actor, false);
        let pushed_entity = services.push(entity, displacement);
        if services.read(&actor).is_some() {
            services.collision_enabled(&actor, true);
        }
        let Some(current_pusher) = services.read(&actor) else {
            return removed_result(
                &actor,
                pushed.iter().map(|(name, _, _)| name.clone()).collect(),
            );
        };
        let _ = current_pusher;
        let Some(mut entity) = pushed_entity else {
            continue;
        };
        if !services.test_position(&entity) {
            if rotating {
                entity.angles = add(entity.angles, angular);
                services.write(entity);
            }
            continue;
        }
        if entity.bounds.min.x == entity.bounds.max.x {
            continue;
        }
        if must_collapse(&entity.solid) {
            services.write(PusherEntity {
                bounds: collapse_bounds(&entity.bounds),
                ..entity
            });
            continue;
        }
        entity.origin = original;
        services.write(entity.clone());
        services.link(&entity.actor, true);
        let Some(current) = services.read(&actor) else {
            return removed_result(
                &actor,
                pushed.iter().map(|(name, _, _)| name.clone()).collect(),
            );
        };
        let mut rolled = current.clone();
        rolled.origin = original_origin;
        rolled.angles = original_angles;
        rolled.local_time -= input.elapsed_seconds;
        services.write(rolled);
        services.link(&actor, false);
        services.blocked(&actor, &candidate);
        for (name, origin, angles) in &pushed {
            let Some(mut current_entity) = services.read(name) else {
                continue;
            };
            current_entity.origin = *origin;
            if rotating {
                current_entity.angles = sub(current_entity.angles, angular);
            } else {
                let _ = angles;
            }
            services.write(current_entity);
            services.link(name, false);
        }
        let status = if services.read(&actor).is_none() {
            PusherStatus::ActorRemoved
        } else {
            PusherStatus::Blocked
        };
        return PusherResult {
            actor,
            status,
            moved: pushed.iter().map(|(name, _, _)| name.clone()).collect(),
        };
    }
    PusherResult {
        actor,
        status: PusherStatus::Moved,
        moved: pushed.iter().map(|(name, _, _)| name.clone()).collect(),
    }
}

/// `stepQ1Pusher` (`movement/q1/pusher.ts`): think-timed step over
/// the shared transaction.
pub fn step_q1_pusher<S: PusherServices>(services: &mut S, input: &MoveInput) -> PusherResult {
    let Some(pusher) = services.read(&input.actor) else {
        return removed_result(&input.actor, Vec::new());
    };
    let old_time = pusher.local_time;
    let think_time = pusher.next_think;
    let move_time = if think_time < old_time + input.elapsed_seconds {
        (think_time - old_time).max(0.0)
    } else {
        input.elapsed_seconds
    };
    let result = if move_time == 0.0 {
        PusherResult {
            actor: input.actor.clone(),
            status: PusherStatus::Moved,
            moved: Vec::new(),
        }
    } else {
        let mut step_input = input.clone();
        step_input.elapsed_seconds = move_time;
        move_q1_pusher(services, &step_input)
    };
    let Some(mut current) = services.read(&input.actor) else {
        return removed_result(&input.actor, result.moved);
    };
    if think_time > old_time && think_time <= current.local_time {
        current.next_think = 0.0;
        services.write(current);
        services.think(&input.actor);
    }
    if services.read(&input.actor).is_none() {
        return removed_result(&input.actor, result.moved);
    }
    result
}

/// Rotating-pusher displacement: delta plus the rotated offset
/// difference (`pushQ1Pusher` rotating arm). `forward`/`right`/`up`
/// are the negated-angle axes from `m.angles`.
pub fn rotating_displacement(
    entity_origin: Vec3,
    delta: Vec3,
    pusher_origin: Vec3,
    forward: Vec3,
    right: Vec3,
    up: Vec3,
) -> Vec3 {
    let offset = Vec3 {
        x: entity_origin.x + delta.x - pusher_origin.x,
        y: entity_origin.y + delta.y - pusher_origin.y,
        z: entity_origin.z + delta.z - pusher_origin.z,
    };
    let dot = |a: Vec3, b: Vec3| a.x * b.x + a.y * b.y + a.z * b.z;
    let rotated = Vec3 {
        x: dot(offset, forward),
        y: -dot(offset, right),
        z: dot(offset, up),
    };
    Vec3 {
        x: delta.x + (rotated.x - offset.x),
        y: delta.y + (rotated.y - offset.y),
        z: delta.z + (rotated.z - offset.z),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overlap_and_classify() {
        let a = Bounds {
            min: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
            max: Vec3 { x: 1.0, y: 1.0, z: 1.0 },
        };
        let b = Bounds {
            min: Vec3 { x: 0.5, y: 0.5, z: 0.5 },
            max: Vec3 { x: 2.0, y: 2.0, z: 2.0 },
        };
        assert!(overlap(&a, &b));
        assert!(rider(true, Some("a"), "a"));
        assert!(!rider(false, Some("a"), "a"));
        assert!(!rider(true, None, "a"));
        assert!(move_type_skipped(Q1_MOVE_PUSH));
        assert!(!move_type_skipped(Q1_MOVE_WALK));
    }

    #[test]
    fn collapse() {
        let bounds = Bounds {
            min: Vec3 { x: 1.0, y: 2.0, z: 42.0 },
            max: Vec3 { x: 3.0, y: 4.0, z: 50.0 },
        };
        let collapsed = collapse_bounds(&bounds);
        assert_eq!(collapsed.min.z, 42.0);
        assert_eq!(collapsed.min, collapsed.max);
        assert!(must_collapse("corpse"));
        assert!(!must_collapse("bbox"));
        assert_eq!(merge_native_pusher(Some((1.0, 2.0, 3)), Some((4.0, 5.0, 6))), Some((4.0, 5.0, 6)));
        assert_eq!(merge_native_pusher(Some((1.0, 2.0, 3)), None), Some((1.0, 2.0, 3)));
        assert_eq!(merge_native_pusher(None, Some((4.0, 5.0, 6))), None);
        assert!(merge_writes(true));
        assert!(!merge_writes(false));
    }

    #[test]
    fn stationary() {
        assert!(is_stationary(Vec3 { x: 0.0, y: 0.0, z: 0.0 }, Vec3 { x: 0.0, y: 0.0, z: 0.0 }));
        assert!(!is_stationary(Vec3 { x: 1.0, y: 0.0, z: 0.0 }, Vec3 { x: 0.0, y: 0.0, z: 0.0 }));
    }

    struct Memory {
        entities: std::collections::BTreeMap<String, PusherEntity>,
        blocked: Vec<(String, String)>,
        thinks: Vec<String>,
        push_removes: bool,
    }

    impl Memory {
        fn insert(&mut self, entity: PusherEntity) {
            self.entities.insert(entity.actor.clone(), entity);
        }
    }

    impl PusherServices for Memory {
        fn read(&self, actor: &str) -> Option<PusherEntity> {
            self.entities.get(actor).cloned()
        }

        fn candidates(&self) -> Vec<String> {
            self.entities.keys().cloned().collect()
        }

        fn write(&mut self, entity: PusherEntity) {
            self.entities.insert(entity.actor.clone(), entity);
        }

        fn link(&mut self, _actor: &str, _touch: bool) {}

        fn collision_enabled(&mut self, _actor: &str, _enabled: bool) {}

        fn test_position(&self, entity: &PusherEntity) -> bool {
            // Two-phase: the sweep sees a hit; after a successful push
            // the entity is free (no hit).
            entity.origin.x < 2.0
        }

        fn push(&mut self, mut entity: PusherEntity, displacement: Vec3) -> Option<PusherEntity> {
            if self.push_removes {
                return None;
            }
            entity.origin = Vec3 {
                x: entity.origin.x + displacement.x,
                y: entity.origin.y + displacement.y,
                z: entity.origin.z + displacement.z,
            };
            self.entities.insert(entity.actor.clone(), entity.clone());
            Some(entity)
        }

        fn blocked(&mut self, pusher: &str, obstacle: &str) {
            self.blocked.push((pusher.to_string(), obstacle.to_string()));
        }

        fn think(&mut self, pusher: &str) {
            self.thinks.push(pusher.to_string());
        }
    }

    fn pusher(actor: &str) -> PusherEntity {
        let mut entity = PusherEntity::zero(actor);
        entity.velocity = Vec3 {
            x: 10.0,
            y: 0.0,
            z: 0.0,
        };
        entity.absolute_bounds = Bounds {
            min: Vec3 {
                x: -1.0,
                y: -1.0,
                z: -1.0,
            },
            max: Vec3 {
                x: 1.0,
                y: 1.0,
                z: 1.0,
            },
        };
        entity
    }

    fn walker(actor: &str, x: f32) -> PusherEntity {
        let mut entity = PusherEntity::zero(actor);
        entity.move_type = Q1_MOVE_WALK;
        entity.origin = Vec3 {
            x,
            y: 0.0,
            z: 0.0,
        };
        entity.absolute_bounds = Bounds {
            min: Vec3 {
                x: x - 1.0,
                y: -1.0,
                z: -1.0,
            },
            max: Vec3 {
                x: x + 1.0,
                y: 1.0,
                z: 1.0,
            },
        };
        entity.bounds = Bounds {
            min: Vec3 {
                x: -1.0,
                y: -1.0,
                z: -1.0,
            },
            max: Vec3 {
                x: 1.0,
                y: 1.0,
                z: 1.0,
            },
        };
        entity
    }

    fn memory() -> Memory {
        Memory {
            entities: std::collections::BTreeMap::new(),
            blocked: Vec::new(),
            thinks: Vec::new(),
            push_removes: false,
        }
    }

    #[test]
    fn push_moves_rider() {
        let mut services = memory();
        services.insert(pusher("p"));
        let mut rider = walker("w", 0.0);
        rider.flags = Q1_FLAG_ONGROUND;
        rider.ground_actor = Some("p".to_string());
        services.insert(rider);
        let result = push_q1_pusher(
            &mut services,
            &PushInput {
                actor: "p".to_string(),
                displacement: Vec3 {
                    x: 2.0,
                    y: 0.0,
                    z: 0.0,
                },
                angular_displacement: Vec3::default(),
                elapsed_seconds: 1.0,
            },
        );
        assert_eq!(result.status, PusherStatus::Moved);
        assert_eq!(result.moved, vec!["w".to_string()]);
        assert_eq!(services.read("p").unwrap().origin.x, 2.0);
        assert_eq!(services.read("w").unwrap().origin.x, 2.0);
    }

    #[test]
    fn push_blocked_rolls_back() {
        // A solid non-collapsing entity that stays glued after the
        // push triggers blocked rollback: pusher origin and local time
        // restore, pushed entity origin restores, blocked() fires.
        struct NeverFree {
            inner: Memory,
        }

        impl PusherServices for NeverFree {
            fn read(&self, actor: &str) -> Option<PusherEntity> {
                self.inner.read(actor)
            }

            fn candidates(&self) -> Vec<String> {
                self.inner.candidates()
            }

            fn write(&mut self, entity: PusherEntity) {
                self.inner.write(entity)
            }

            fn link(&mut self, actor: &str, touch: bool) {
                self.inner.link(actor, touch)
            }

            fn collision_enabled(&mut self, actor: &str, enabled: bool) {
                self.inner.collision_enabled(actor, enabled)
            }

            fn test_position(&self, _entity: &PusherEntity) -> bool {
                true
            }

            fn push(&mut self, entity: PusherEntity, displacement: Vec3) -> Option<PusherEntity> {
                self.inner.push(entity, displacement)
            }

            fn blocked(&mut self, pusher: &str, obstacle: &str) {
                self.inner.blocked(pusher, obstacle)
            }

            fn think(&mut self, pusher: &str) {
                self.inner.think(pusher)
            }
        }

        let mut services = NeverFree { inner: memory() };
        services.inner.insert(pusher("p"));
        let blocker = walker("w", 0.5);
        services.inner.insert(blocker);
        let result = push_q1_pusher(
            &mut services,
            &PushInput {
                actor: "p".to_string(),
                displacement: Vec3 {
                    x: 2.0,
                    y: 0.0,
                    z: 0.0,
                },
                angular_displacement: Vec3::default(),
                elapsed_seconds: 1.0,
            },
        );
        assert_eq!(result.status, PusherStatus::Blocked);
        assert_eq!(result.moved, vec!["w".to_string()]);
        assert_eq!(services.inner.read("p").unwrap().origin.x, 0.0);
        assert_eq!(services.inner.read("p").unwrap().local_time, 0.0);
        assert_eq!(
            services.inner.blocked,
            vec![("p".to_string(), "w".to_string())]
        );
    }

    #[test]
    fn stationary_advances_time() {
        let mut services = memory();
        services.insert(pusher("p"));
        let result = push_q1_pusher(
            &mut services,
            &PushInput {
                actor: "p".to_string(),
                displacement: Vec3::default(),
                angular_displacement: Vec3::default(),
                elapsed_seconds: 0.5,
            },
        );
        assert_eq!(result.status, PusherStatus::Moved);
        assert_eq!(services.read("p").unwrap().local_time, 0.5);
    }

    #[test]
    fn move_and_step() {
        let mut services = memory();
        services.insert(pusher("p"));
        let result = move_q1_pusher(
            &mut services,
            &MoveInput {
                actor: "p".to_string(),
                elapsed_seconds: 0.5,
                movement: MoveKind::Translate,
            },
        );
        assert_eq!(result.status, PusherStatus::Moved);
        assert_eq!(services.read("p").unwrap().origin.x, 5.0);

        let missing = move_q1_pusher(
            &mut services,
            &MoveInput {
                actor: "ghost".to_string(),
                elapsed_seconds: 1.0,
                movement: MoveKind::Translate,
            },
        );
        assert_eq!(missing.status, PusherStatus::ActorRemoved);

        let mut services = memory();
        let mut entity = pusher("p");
        entity.next_think = 0.5;
        services.insert(entity);
        let result = step_q1_pusher(
            &mut services,
            &MoveInput {
                actor: "p".to_string(),
                elapsed_seconds: 1.0,
                movement: MoveKind::Translate,
            },
        );
        assert_eq!(result.status, PusherStatus::Moved);
        assert_eq!(services.read("p").unwrap().local_time, 0.5);
        assert_eq!(services.thinks, vec!["p".to_string()]);
    }

    #[test]
    fn canonical_ids() {
        assert_eq!(Q1_MOVE_WALK, 3);
        assert_eq!(Q1_MOVE_PUSH, 7);
        assert_eq!(Q1_MOVE_NOCLIP, 8);
        assert_eq!(Q1_FLAG_ONGROUND, 512);
    }

    #[test]
    fn rotating() {
        let displacement = rotating_displacement(
            Vec3 { x: 10.0, y: 0.0, z: 0.0 },
            Vec3 { x: 1.0, y: 0.0, z: 0.0 },
            Vec3 { x: 0.0, y: 0.0, z: 0.0 },
            Vec3 { x: 0.0, y: 1.0, z: 0.0 },
            Vec3 { x: -1.0, y: 0.0, z: 0.0 },
            Vec3 { x: 0.0, y: 0.0, z: 1.0 },
        );
        // offset (11,0,0) -> rotated (0,-(-11)?): forward·o = 0,
        // right·o = -11, so y' = 11 -> displacement y = 11 - 0 = 11.
        assert_eq!(displacement.y, 11.0);
    }
}
