// NEEDS-LIB-REGISTRATION: add `pub mod model_attachment;` to crates/quake-contracts/src/lib.rs (orchestrator step).
// SPDX-License-Identifier: GPL-2.0-or-later
//! Model attachment definitions.
//! Port of `src/contracts/model-attachment.ts`
//! (`ModelAttachmentDefinition`).
//!
//! An attachment pins a sub-object to a model by content digest and
//! grip transform, then either to a named joint or to a mesh vertex
//! triple. [`validate_model_attachment`] guards the descriptive
//! fields; pose resolution stays with the scene/model layer.

use crate::content::is_content_digest;
use crate::math::Vec3;
use crate::scene::ModelTransform;

/// Where an attached model hangs: a named joint, or a mesh vertex
/// triple at a reference frame. Port of the union in
/// `src/contracts/model-attachment.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum ModelAttachmentKind {
    /// Attached to a named joint.
    Joint {
        /// Joint name.
        name: String,
    },
    /// Attached to a mesh vertex triple at a reference frame.
    Mesh {
        /// Reference animation frame.
        reference_frame: i64,
        /// Vertex triple.
        vertices: Vec3,
    },
}

/// A model attachment declaration. Port of
/// `ModelAttachmentDefinition` in `src/contracts/model-attachment.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct ModelAttachmentDefinition {
    /// Content digest of the attached model.
    pub digest: String,
    /// Grip transform in model space.
    pub grip: ModelTransform,
    /// Joint or mesh anchor.
    pub kind: ModelAttachmentKind,
}

fn finite_vec3(value: Vec3) -> bool {
    value.x.is_finite() && value.y.is_finite() && value.z.is_finite()
}

fn finite_transform(transform: &ModelTransform) -> bool {
    finite_vec3(transform.origin)
        && finite_vec3(transform.axis.forward)
        && finite_vec3(transform.axis.left)
        && finite_vec3(transform.axis.up)
        && finite_vec3(transform.scale)
}

/// Validates a [`ModelAttachmentDefinition`]: SHA-256 content digest,
/// finite grip transform, nonempty joint name, and a nonnegative
/// reference frame with finite mesh vertices.
pub fn validate_model_attachment(definition: &ModelAttachmentDefinition) -> Result<(), String> {
    if !is_content_digest(&definition.digest) {
        return Err("Model attachment digest must be a SHA-256 content digest".to_string());
    }
    if !finite_transform(&definition.grip) {
        return Err("Model attachment grip must be finite".to_string());
    }
    match &definition.kind {
        ModelAttachmentKind::Joint { name } => {
            if name.trim().is_empty() {
                return Err("Model attachment joint name must be nonempty".to_string());
            }
        }
        ModelAttachmentKind::Mesh {
            reference_frame,
            vertices,
        } => {
            if *reference_frame < 0 {
                return Err("Model attachment reference frame must be nonnegative".to_string());
            }
            if !finite_vec3(*vertices) {
                return Err("Model attachment mesh vertices must be finite".to_string());
            }
        }
    }
    Ok(())
}
