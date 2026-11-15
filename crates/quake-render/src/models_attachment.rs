// SPDX-License-Identifier: GPL-2.0-or-later
//! Model-socket alignment without size change.
//! Port of `src/render/scene/models/attachment.ts`.

use crate::transform::{compose_model_transform, model_local_delta, ModelTransform};
use quake_contracts::math::Vec3;
use quake_core::math::{scale3, vec3};

/// `alignModelAttachment` in `render/scene/models/attachment.ts`: register a
/// model-space grip against a destination socket without changing its size.
pub fn align_model_attachment(
    source: &ModelTransform,
    destination: &ModelTransform,
) -> Result<ModelTransform, String> {
    let negated = scale3(source.origin, -1.0);
    let inverse = ModelTransform {
        origin: model_local_delta(source, negated)?,
        axis: quake_contracts::math::Axis {
            forward: model_local_delta(source, vec3(1.0, 0.0, 0.0))?,
            left: model_local_delta(source, vec3(0.0, 1.0, 0.0))?,
            up: model_local_delta(source, vec3(0.0, 0.0, 1.0))?,
        },
        scale: vec3(1.0, 1.0, 1.0),
    };
    Ok(compose_model_transform(destination, &inverse))
}

#[cfg(test)]
mod tests;
