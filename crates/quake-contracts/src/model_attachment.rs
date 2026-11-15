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
        ModelAttachmentKind::Mesh { reference_frame, vertices } => {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::{Axis, Vec3};

    fn grip() -> ModelTransform {
        ModelTransform {
            origin: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
            axis: Axis {
                forward: Vec3 { x: 1.0, y: 0.0, z: 0.0 },
                left: Vec3 { x: 0.0, y: 1.0, z: 0.0 },
                up: Vec3 { x: 0.0, y: 0.0, z: 1.0 },
            },
            scale: Vec3 { x: 1.0, y: 1.0, z: 1.0 },
        }
    }

    fn definition(kind: ModelAttachmentKind) -> ModelAttachmentDefinition {
        ModelAttachmentDefinition {
            digest: "sha256:10cecfe08d312ff17c63529e280b976c50018f683f541cb03b2048c7a681ebf9".to_string(),
            grip: grip(),
            kind,
        }
    }

    #[test]
    fn joint_and_mesh_pass() {
        assert!(validate_model_attachment(&definition(ModelAttachmentKind::Joint { name: "spine".to_string() })).is_ok());
        assert!(validate_model_attachment(&definition(ModelAttachmentKind::Mesh {
            reference_frame: 3,
            vertices: Vec3 { x: 1.0, y: 2.0, z: 3.0 },
        })).is_ok());
    }

    #[test]
    fn rejects_bad_digest_and_frame() {
        let mut broken = definition(ModelAttachmentKind::Joint { name: "hips".to_string() });
        broken.digest = "not-a-digest".to_string();
        assert!(validate_model_attachment(&broken).is_err());
        assert!(validate_model_attachment(&definition(ModelAttachmentKind::Mesh {
            reference_frame: -1,
            vertices: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
        })).is_err());
    }

    #[test]
    fn rejects_empty_joint() {
        assert!(validate_model_attachment(&definition(ModelAttachmentKind::Joint { name: "  ".to_string() })).is_err());
    }
}
