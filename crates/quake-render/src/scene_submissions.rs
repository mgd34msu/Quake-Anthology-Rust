// SPDX-License-Identifier: GPL-2.0-or-later
//! Scene submissions execution (`src/render/scene/submissions.ts`).
//!
//! The ordering/merging kernels live in `crate::submissions` (the staged
//! render-contract facets submissions.ts reads); this module is the
//! scene-level execution surface over them: source-view creation and
//! refentity reservation, draw-group construction, and the
//! finish/merge passes that turn admitted scene operations into render
//! operations.

use std::rc::Rc;

pub use crate::submissions::{
    compiled_draw_group, create_source_scene_order, finish_scene_operations,
    merge_draw_operations, scene_model_batches, sequence_draw_group, shadow_volume_group,
    source_draw_group, CompiledMaterial, DrawBatch, RegisteredSceneMaterial, RenderOperation,
    SceneGroup, SceneGroupOrder, SceneMaterialRegistrations, SceneOperation, SequencePhase,
    ShaderRegistration, ShadowVolume, SourceEntityOrder, SourceSurfaceOrder, SourceViewOrder,
};

/// `SourceSceneOrder` in `render/scene/submissions.ts` (alias of
/// `SourceViewOrder`).
pub type SourceSceneOrder = SourceViewOrder;

/// `createSourceSceneOrder` in `render/scene/submissions.ts`.
pub fn create_scene_order(registrations: Rc<SceneMaterialRegistrations>) -> SourceSceneOrder {
    create_source_scene_order(registrations)
}

/// `reserveSourceEntityRange(view, count)` in
/// `render/scene/submissions.ts`: reserves `count` refentity slots on
/// the view and returns the first index. The view rejects reservations
/// past the 1022-entry draw-sort field. Error kind: RangeError.
pub fn reserve_source_entity_range(view: &SourceSceneOrder, count: f64) -> Result<u32, String> {
    view.reserve_source_entity_range(count)
}

/// `SceneModelGroup` in `render/scene/submissions.ts` (a `SceneGroup`
/// whose operations are draws; staged as the same type).
pub type SceneModelGroup = SceneGroup;

/// `SceneShadowGroup` in `render/scene/submissions.ts` (a `SceneGroup`
/// whose operations are shadow volumes; staged as the same type).
pub type SceneShadowGroup = SceneGroup;

/// Sequence-phase name to phase (`SequencePhase` in
/// `render/scene/submissions.ts`).
pub fn sequence_phase(phase: &str) -> Option<SequencePhase> {
    match phase {
        "sky" => Some(SequencePhase::Sky),
        "opaque" => Some(SequencePhase::Opaque),
        "translucent" => Some(SequencePhase::Translucent),
        _ => None,
    }
}

/// `priority` sequence leg in `render/scene/submissions.ts`: sky draws
/// at sort 2, opaque at 3, translucent at 9.
pub fn sequence_priority(phase: SequencePhase) -> f64 {
    match phase {
        SequencePhase::Sky => 2.0,
        SequencePhase::Opaque => 3.0,
        SequencePhase::Translucent => 9.0,
    }
}

/// `finishSceneOperations` + `mergeDrawOperations` execution: sort the
/// admitted scene groups into render operations, then merge adjacent
/// mergeable draw batches. Error kinds follow `submissions`.
pub fn finish_and_merge_scene_operations(
    input: &[SceneOperation],
) -> Result<Vec<RenderOperation>, String> {
    let finished = finish_scene_operations(input)?;
    Ok(merge_draw_operations(&finished))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn phases_and_ranges() {
        assert_eq!(sequence_phase("sky"), Some(SequencePhase::Sky));
        assert_eq!(sequence_phase("opaque"), Some(SequencePhase::Opaque));
        assert_eq!(sequence_phase("unknown"), None);
        assert_eq!(sequence_priority(SequencePhase::Sky), 2.0);
        assert_eq!(sequence_priority(SequencePhase::Opaque), 3.0);
        assert_eq!(sequence_priority(SequencePhase::Translucent), 9.0);
        let view = create_scene_order(Rc::new(SceneMaterialRegistrations {
            snapshot: Vec::new(),
            identity: 1,
        }));
        assert_eq!(reserve_source_entity_range(&view, 0.0).unwrap(), 0);
        assert_eq!(reserve_source_entity_range(&view, 4.0).unwrap(), 0);
        assert_eq!(reserve_source_entity_range(&view, 2.0).unwrap(), 4);
        assert!(reserve_source_entity_range(&view, 1022.0).is_err());
        assert!(reserve_source_entity_range(&view, -1.0).is_err());
    }
}
