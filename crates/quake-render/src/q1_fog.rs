// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 scene fog application (port of `src/render/scene/q1-fog.ts`).

use crate::submissions::{BatchFog, BlendFactor, DrawBatch, RenderOperation};

/// Q1 scene fog (the `q1` variant of `SceneFog` in `contracts/render.ts`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Q1SceneFog {
    pub density: f64,
    pub color: [f64; 3],
}

/// `fogSceneOperations` in `render/scene/q1-fog.ts`.
pub fn fog_scene_operations(
    operations: &[RenderOperation],
    fog: Option<Q1SceneFog>,
) -> Vec<RenderOperation> {
    let Some(fog) = fog else {
        return operations.to_vec();
    };
    if fog.density <= 0.0 {
        return operations.to_vec();
    }
    operations
        .iter()
        .map(|operation| match operation {
            RenderOperation::Draw { batches } => RenderOperation::Draw {
                batches: batches.iter().map(|batch| apply_fog(batch, &fog)).collect(),
            },
            RenderOperation::ObjectOpacity { opacity, batches } => RenderOperation::ObjectOpacity {
                opacity: *opacity,
                batches: batches.iter().map(|batch| apply_fog(batch, &fog)).collect(),
            },
            other => other.clone(),
        })
        .collect()
}

fn apply_fog(batch: &DrawBatch, fog: &Q1SceneFog) -> DrawBatch {
    if batch.fog.is_some() {
        return batch.clone();
    }
    let additive = batch.state.blend_destination == BlendFactor::One;
    let mut batch = batch.clone();
    use quake_contracts::math::Vec3;
    batch.fog = Some(BatchFog::Exp2 {
        effect: None,
        color: if additive {
            Vec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            }
        } else {
            Vec3 {
                x: fog.color[0] as f32,
                y: fog.color[1] as f32,
                z: fog.color[2] as f32,
            }
        },
        density: fog.density,
    });
    batch
}

#[cfg(test)]
mod tests;
