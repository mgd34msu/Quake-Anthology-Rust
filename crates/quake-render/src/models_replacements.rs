// SPDX-License-Identifier: GPL-2.0-or-later
//! Model replacement selection (port of `render/scene/models/replacements.ts`).
use crate::resources::ResolvedResourceReference;
use crate::transform::ModelTransform;
use quake_contracts::content::GameFamily;
use quake_core::math::{length3, sub3};

/// `ModelReplacementPolicy` in `render/scene/models/replacements.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ModelReplacementPolicy {
    pub q1_enhanced: bool,
    pub q2_load: bool,
    pub q2_use: bool,
    pub q2_distance: f32,
    /// `None` is the TS `"source"` sentinel (kind-dependent distance).
    pub distance: Option<f32>,
}

/// `DEFAULT_MODEL_REPLACEMENT_POLICY` in `render/scene/models/replacements.ts`.
pub const DEFAULT_MODEL_REPLACEMENT_POLICY: ModelReplacementPolicy = ModelReplacementPolicy {
    q1_enhanced: true,
    q2_load: true,
    q2_use: true,
    q2_distance: 2048.0,
    distance: None,
};

/// `loadModelReplacement` in `render/scene/models/replacements.ts`.
pub fn load_model_replacement(family: GameFamily, policy: &ModelReplacementPolicy) -> bool {
    match family {
        GameFamily::Q1 => policy.q1_enhanced,
        GameFamily::Q2 => policy.q2_load,
        GameFamily::Q3 => false,
    }
}

/// Alias model kind tag for `DecodedModel`/`ModelReplacement` in `contracts/scene.ts`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AliasModelKind {
    Q1Mdl,
    Q2Md2,
}

impl AliasModelKind {
    pub fn is_alias(&self) -> bool {
        true
    }
}

/// Staged `DecodedModel` capability: kind discrimination plus the
/// replacement attachment the selector branches on.
#[derive(Clone, Debug, PartialEq)]
pub enum ReplacementKind {
    Q1Mdl {
        replacement: Option<Box<ModelReplacement>>,
    },
    Q2Md2 {
        replacement: Option<Box<ModelReplacement>>,
    },
    Other {
        kind: &'static str,
    },
}

impl ReplacementKind {
    pub fn alias(&self) -> Option<AliasModelKind> {
        match self {
            ReplacementKind::Q1Mdl { .. } => Some(AliasModelKind::Q1Mdl),
            ReplacementKind::Q2Md2 { .. } => Some(AliasModelKind::Q2Md2),
            ReplacementKind::Other { .. } => None,
        }
    }

    pub fn replacement(&self) -> Option<&ModelReplacement> {
        match self {
            ReplacementKind::Q1Mdl { replacement } | ReplacementKind::Q2Md2 { replacement } => {
                replacement.as_deref()
            }
            ReplacementKind::Other { .. } => None,
        }
    }
}

/// `ModelReplacement` in `contracts/scene.ts` (selection fields).
#[derive(Clone, Debug, PartialEq)]
pub struct ModelReplacement {
    pub resource: ResolvedResourceReference,
    /// Replacement mesh kind (the TS `model` mesh; staged as its own kind).
    pub model: ReplacementKind,
}

/// Staged `SceneEntity` subset used by the replacements selector.
#[derive(Clone, Debug, PartialEq)]
pub struct SceneEntityModel {
    pub resource: ResolvedResourceReference,
    pub model: ReplacementKind,
    pub transform: ModelTransform,
}

fn with_replacement(entity: &SceneEntityModel) -> Option<SceneEntityModel> {
    let replacement = entity.model.replacement()?;
    Some(SceneEntityModel {
        resource: replacement.resource.clone(),
        model: replacement.model.clone(),
        transform: entity.transform.clone(),
    })
}

/// `replacementEntity` in `render/scene/models/replacements.ts`.
pub fn replacement_entity(entity: &SceneEntityModel) -> Option<SceneEntityModel> {
    entity.model.alias()?;
    with_replacement(entity)
}

/// `selectModelEntity` in `render/scene/models/replacements.ts`.
pub fn select_model_entity(
    entity: &SceneEntityModel,
    camera: quake_contracts::math::Vec3,
    policy: &ModelReplacementPolicy,
    purpose_view: bool,
) -> SceneEntityModel {
    let Some(alias) = entity.model.alias() else {
        return entity.clone();
    };
    let enabled = match alias {
        AliasModelKind::Q1Mdl => policy.q1_enhanced,
        AliasModelKind::Q2Md2 => policy.q2_load && policy.q2_use,
    };
    if !enabled {
        return entity.clone();
    }
    let distance = policy.distance.unwrap_or(match alias {
        AliasModelKind::Q2Md2 => policy.q2_distance,
        AliasModelKind::Q1Mdl => 0.0,
    });
    if purpose_view && distance > 0.0 && length3(sub3(entity.transform.origin, camera)) > distance {
        return entity.clone();
    }
    replacement_entity(entity).unwrap_or_else(|| entity.clone())
}
