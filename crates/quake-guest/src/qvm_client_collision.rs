// SPDX-License-Identifier: GPL-2.0-or-later
//! Cgame collision syscall dispatch.
//! Port of the trap routing in
//! `src/compat/qvm/client-collision-syscalls.ts`
//! (`qvmClientCollisionSyscall`); the clip-model host is a trait.

use crate::qvm_trace_record::{QvmTraceRecord, SourceTracePlane};
use quake_contracts::math::{Bounds, Vec3};
use quake_contracts::scene_trace::TraceShape;

/// Source trace result.
#[derive(Clone, Debug, PartialEq)]
pub struct CollisionTrace {
    pub record: QvmTraceRecord,
}

/// Trace query.
#[derive(Clone, Debug, PartialEq)]
pub struct CollisionQuery {
    pub start: Vec3,
    pub end: Vec3,
    pub shape: TraceShape,
    pub mask: i32,
}

/// Clip-model surface (subset of `QvmClientClipModels` in
/// `src/compat/qvm/client-collision-syscalls.ts`).
pub trait ClipModels {
    fn model_count(&self) -> i32;
    fn inline_model(&self, index: i32) -> i32;
    fn temp_box_model(&self, mins: Vec3, maxs: Vec3, must_be_unrotated: bool) -> i32;
    fn has_nodes(&self) -> bool;
    fn point_contents(&self, point: Vec3, model: i32) -> i32;
    fn transformed_point_contents(
        &self,
        point: Vec3,
        model: i32,
        origin: Vec3,
        angles: Vec3,
    ) -> i32;
    fn trace_without_nodes(&self, model: i32) -> Option<CollisionTrace>;
    fn trace(&self, query: &CollisionQuery, model: i32) -> CollisionTrace;
    fn transformed_trace(
        &self,
        query: &CollisionQuery,
        model: i32,
        origin: Vec3,
        angles: Vec3,
    ) -> CollisionTrace;
}

/// Collision services.
pub trait CollisionServices {
    fn models(&self) -> &dyn ClipModels;
}

/// `SOURCE_BOX_MODEL_HANDLE` in
/// `src/world/collision/q3/clip-models.ts`.
pub const SOURCE_BOX_MODEL_HANDLE: i32 = 1;

/// A decoded collision call.
#[derive(Clone, Debug, PartialEq)]
pub struct CollisionCall {
    pub trap: i32,
    pub words: Vec<i32>,
    pub vectors: Vec<Vec3>,
}

/// Dispatch outcome.
#[derive(Clone, Debug, PartialEq)]
pub enum CollisionOutcome {
    Unhandled,
    Value(i32),
    TraceOk,
    TraceResult(CollisionTrace),
}

fn vector_at(call: &CollisionCall, index: usize) -> Vec3 {
    call.vectors.get(index).copied().unwrap_or_default()
}

/// `qvmClientCollisionSyscall` trap routing (traps 19, 20, 22-26,
/// 82-84); trap 18 (load map) is driven by the host's map
/// lifecycle. Trace outcomes carry the resolved result for
/// `writeQvmTrace`, with `entityNum` cleared, per `CM_Trace`.
pub fn dispatch_collision(
    call: &CollisionCall,
    services: &dyn CollisionServices,
) -> CollisionOutcome {
    let models = services.models();
    match call.trap {
        19 => CollisionOutcome::Value(models.model_count()),
        20 => CollisionOutcome::Value(
            models.inline_model(call.words.get(0).copied().unwrap_or(0)),
        ),
        22 | 82 => CollisionOutcome::Value(models.temp_box_model(
            vector_at(call, 0),
            vector_at(call, 1),
            call.trap == 82,
        )),
        23 => {
            let model = call.words.get(1).copied().unwrap_or(0);
            if models.has_nodes() {
                CollisionOutcome::Value(models.point_contents(vector_at(call, 0), model))
            } else {
                CollisionOutcome::Value(0)
            }
        }
        24 => {
            let model = call.words.get(1).copied().unwrap_or(0);
            let angles = if model == SOURCE_BOX_MODEL_HANDLE {
                Vec3::default()
            } else {
                vector_at(call, 3)
            };
            CollisionOutcome::Value(models.transformed_point_contents(
                vector_at(call, 0),
                model,
                vector_at(call, 2),
                angles,
            ))
        }
        25 | 26 | 83 | 84 => {
            let model = call.words.get(5).copied().unwrap_or(0);
            let mask = call.words.get(6).copied().unwrap_or(0);
            let bounds = Bounds {
                min: vector_at(call, 3),
                max: vector_at(call, 4),
            };
            let query = CollisionQuery {
                start: vector_at(call, 1),
                end: vector_at(call, 2),
                shape: if matches!(call.trap, 83 | 84) {
                    TraceShape::Capsule { bounds }
                } else {
                    TraceShape::Box { bounds }
                },
                mask,
            };
            if matches!(call.trap, 25 | 83) {
                if let Some(unloaded) = models.trace_without_nodes(model) {
                    let mut record = unloaded.record;
                    record.entity_num = 0;
                    return CollisionOutcome::TraceResult(CollisionTrace { record });
                }
            }
            let mut result = if matches!(call.trap, 26 | 84) {
                let angles = if model == SOURCE_BOX_MODEL_HANDLE {
                    Vec3::default()
                } else {
                    vector_at(call, 8)
                };
                models.transformed_trace(&query, model, vector_at(call, 7), angles)
            } else {
                models.trace(&query, model)
            };
            result.record.entity_num = 0;
            CollisionOutcome::TraceResult(result)
        }
        _ => CollisionOutcome::Unhandled,
    }
}

/// Source box default angles.
pub fn box_angles(model: i32, angles: Vec3) -> Vec3 {
    if model == SOURCE_BOX_MODEL_HANDLE {
        Vec3::default()
    } else {
        angles
    }
}

/// Fresh trace record.
pub fn empty_trace() -> QvmTraceRecord {
    QvmTraceRecord {
        all_solid: false,
        start_solid: false,
        fraction: 1.0,
        end: Vec3::default(),
        plane: SourceTracePlane {
            normal: Vec3::default(),
            distance: 0.0,
            plane_type: 0,
            signbits: 0,
        },
        surface_flags: 0,
        contents: 0,
        entity_num: 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct FakeModels;
    impl ClipModels for FakeModels {
        fn model_count(&self) -> i32 {
            7
        }
        fn inline_model(&self, index: i32) -> i32 {
            index + 1
        }
        fn temp_box_model(&self, _mins: Vec3, _maxs: Vec3, _unrotated: bool) -> i32 {
            3
        }
        fn has_nodes(&self) -> bool {
            true
        }
        fn point_contents(&self, _point: Vec3, model: i32) -> i32 {
            model
        }
        fn transformed_point_contents(
            &self,
            _point: Vec3,
            model: i32,
            _origin: Vec3,
            _angles: Vec3,
        ) -> i32 {
            model
        }
        fn trace_without_nodes(&self, _model: i32) -> Option<CollisionTrace> {
            None
        }
        fn trace(&self, _query: &CollisionQuery, _model: i32) -> CollisionTrace {
            CollisionTrace { record: empty_trace() }
        }
        fn transformed_trace(
            &self,
            _query: &CollisionQuery,
            _model: i32,
            _origin: Vec3,
            _angles: Vec3,
        ) -> CollisionTrace {
            CollisionTrace { record: empty_trace() }
        }
    }

    struct Services;
    impl CollisionServices for Services {
        fn models(&self) -> &dyn ClipModels {
            &FakeModels
        }
    }

    #[test]
    fn trap_routing() {
        let services = Services;
        let call = CollisionCall { trap: 19, words: vec![], vectors: vec![] };
        assert_eq!(dispatch_collision(&call, &services), CollisionOutcome::Value(7));
        let call = CollisionCall { trap: 20, words: vec![4], vectors: vec![] };
        assert_eq!(dispatch_collision(&call, &services), CollisionOutcome::Value(5));
        let call = CollisionCall {
            trap: 23,
            words: vec![0, 9],
            vectors: vec![Vec3 { x: 1.0, y: 2.0, z: 3.0 }],
        };
        assert_eq!(dispatch_collision(&call, &services), CollisionOutcome::Value(9));
        let call = CollisionCall { trap: 18, words: vec![], vectors: vec![] };
        assert_eq!(dispatch_collision(&call, &services), CollisionOutcome::Unhandled);
        let call = CollisionCall { trap: 25, words: vec![0; 7], vectors: vec![] };
        assert!(matches!(
            dispatch_collision(&call, &services),
            CollisionOutcome::TraceResult(_)
        ));
        assert_eq!(box_angles(1, Vec3 { x: 1.0, y: 1.0, z: 1.0 }), Vec3::default());
    }
}
