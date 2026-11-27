// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 weapon attachment live kernels. Port of
//! `src/content/q2/foundation/weapon-attachments.ts` (eight grip
//! `ModelTransform` carriers + `q2WeaponAttachment` lookup) and the
//! pure live execution over those grips in
//! `src/render/scene/models/transform.ts` (`modelWorldDirection`,
//! `modelWorldPoint`, `modelLocalDelta`, `composeModelTransform`,
//! `q3ModelViewOrigin`, `modelWorldBounds`, `at`),
//! `src/render/scene/models/attachment.ts` (`alignModelAttachment`),
//! `src/render/scene/models/grip.ts` (`triangle`, mesh/joint grip
//! composition in `createModelGrip`), and the grip selection in
//! `src/app/bootstrap/held-weapon.ts` / `native-held-weapon.ts`.
//!
//! The 119-entry digest tables (81 mesh + 38 joint) stay in
//! [`crate::q2_weapon_attachments`] and are composed here, not
//! re-declared. Decoded-model pose sampling (`interpolateSceneMd2`,
//! MD3/MD5 tag lookup, async caches) stays in `quake-render` /
//! `quake-app`; this module owns the transform/grip math over
//! already-sampled vertex positions and tag transforms.

use quake_contracts::math::{Axis, Bounds, Vec3};
use quake_contracts::scene::ModelTransform;
use quake_core::math::{cross3, dot3, length3, scale3, sub3, vec3};

use crate::q2_weapon_attachments as tables;
use crate::q3_held_weapons::Q3_WEAPON_HAND_GRIP;

/// Total joint entries in the digest table.
pub use crate::q2_weapon_attachments::ATTACHMENT_JOINT_COUNT;
/// Total mesh entries in the digest table.
pub use crate::q2_weapon_attachments::ATTACHMENT_MESH_COUNT;
/// Total entries (mesh + joint) in the digest table.
pub use crate::q2_weapon_attachments::ATTACHMENT_TOTAL;

/// Male origin.
pub const MALE_ORIGIN: [f64; 3] = [-2.5316379070281982, -9.270092010498047, 4.795251846313477];
/// Male joint origin.
pub const MALE_JOINT_ORIGIN: [f64; 3] = [3.670729637145996, 6.094974517822266, 0.8551912307739258];
/// Male classic origin.
pub const MALE_CLASSIC_ORIGIN: [f64; 3] =
    [-2.198841094970703, -9.209379196166992, 5.1354217529296875];
/// Female origin.
pub const FEMALE_ORIGIN: [f64; 3] = [1.5657100677490234, -5.886165618896484, 1.9254425764083862];
/// Female joint origin.
pub const FEMALE_JOINT_ORIGIN: [f64; 3] =
    [3.9060494899749756, 6.173057556152344, -0.7284674644470215];
/// Female classic origin.
pub const FEMALE_CLASSIC_ORIGIN: [f64; 3] =
    [1.8566161394119263, -5.973968029022217, 2.301879405975342];
/// Male grenades joint origin (`maleGrenadesJoint`).
pub const MALE_GRENADES_JOINT_ORIGIN: [f64; 3] =
    [3.6707301139831543, 6.094974040985107, 0.8551921844482422];
/// Female grenades joint origin (`femaleGrenadesJoint`).
pub const FEMALE_GRENADES_JOINT_ORIGIN: [f64; 3] =
    [3.9060494899749756, 6.173057556152344, -0.7284660339355469];

/// Shared unit scale of every weapon-attachment grip.
pub const GRIP_SCALE: [f64; 3] = [1.0, 1.0, 1.0];

/// Full grip carrier (`ModelTransform` in `weapon-attachments.ts`):
/// model-space origin, forward/left/up axes, and scale.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AttachmentGrip {
    pub origin: [f64; 3],
    pub axis: [[f64; 3]; 3],
    pub scale: [f64; 3],
}

/// Grip `male`.
pub const MALE_GRIP: AttachmentGrip = AttachmentGrip {
    origin: MALE_ORIGIN,
    axis: [
        [
            0.9701912999153137,
            -0.16778743267059326,
            -0.17486034333705902,
        ],
        [
            0.16538193821907043,
            0.9858221411705017,
            -0.02834496460855007,
        ],
        [
            0.17713716626167297,
            -0.0014186727348715067,
            0.9841850996017456,
        ],
    ],
    scale: GRIP_SCALE,
};

/// Grip `maleJoint`.
pub const MALE_JOINT_GRIP: AttachmentGrip = AttachmentGrip {
    origin: MALE_JOINT_ORIGIN,
    axis: [
        [0.0, 1.0, -9.313225746154785e-9],
        [-1.862645149230957e-9, 2.3283064365386963e-9, -1.0],
        [-1.0, 0.0, 0.0],
    ],
    scale: GRIP_SCALE,
};

/// Grip `maleClassic`.
pub const MALE_CLASSIC_GRIP: AttachmentGrip = AttachmentGrip {
    origin: MALE_CLASSIC_ORIGIN,
    axis: [
        [
            0.9739808440208435,
            -0.16668719053268433,
            -0.15354691445827484,
        ],
        [
            0.12157008051872253,
            0.9560694098472595,
            -0.26674318313598633,
        ],
        [0.19126416742801666, 0.24113602936267853, 0.9514575004577637],
    ],
    scale: GRIP_SCALE,
};

/// Grip `female`.
pub const FEMALE_GRIP: AttachmentGrip = AttachmentGrip {
    origin: FEMALE_ORIGIN,
    axis: [
        [
            0.9919583797454834,
            0.036155037581920624,
            -0.12129008769989014,
        ],
        [
            -0.03602835536003113,
            0.9993454813957214,
            0.003238283796235919,
        ],
        [
            0.12132780998945236,
            0.0011576636461541057,
            0.992611825466156,
        ],
    ],
    scale: GRIP_SCALE,
};

/// Grip `femaleJoint`.
pub const FEMALE_JOINT_GRIP: AttachmentGrip = AttachmentGrip {
    origin: FEMALE_JOINT_ORIGIN,
    axis: [
        [-7.450580596923828e-9, 1.0, 5.820766091346741e-11],
        [0.0, 4.132743924856186e-9, -1.0],
        [-1.0, -7.450580596923828e-9, 0.0],
    ],
    scale: GRIP_SCALE,
};

/// Grip `femaleClassic`.
pub const FEMALE_CLASSIC_GRIP: AttachmentGrip = AttachmentGrip {
    origin: FEMALE_CLASSIC_ORIGIN,
    axis: [
        [0.99488365650177, 0.030664639547467232, -0.09626106172800064],
        [
            -0.013402743265032768,
            0.9844618439674377,
            0.17508633434772491,
        ],
        [
            0.10013430565595627,
            -0.17290037870407104,
            0.9798359870910645,
        ],
    ],
    scale: GRIP_SCALE,
};

/// Grip `maleGrenadesJoint`.
pub const MALE_GRENADES_JOINT_GRIP: AttachmentGrip = AttachmentGrip {
    origin: MALE_GRENADES_JOINT_ORIGIN,
    axis: [
        [-2.9802322387695312e-8, 1.0, 7.310882210731506e-8],
        [
            -5.587935447692871e-9,
            3.213062882423401e-8,
            -0.9999999403953552,
        ],
        [-0.9999999403953552, 0.0, -3.3527612686157227e-8],
    ],
    scale: GRIP_SCALE,
};

/// Grip `femaleGrenadesJoint`.
pub const FEMALE_GRENADES_JOINT_GRIP: AttachmentGrip = AttachmentGrip {
    origin: FEMALE_GRENADES_JOINT_ORIGIN,
    axis: [
        [
            -5.21540641784668e-8,
            0.9999999403953552,
            1.2773671187460423e-7,
        ],
        [-6.984919309616089e-9, 5.6315911933779716e-8, -1.0],
        [-1.0, -7.450580596923828e-9, -5.51808625459671e-8],
    ],
    scale: GRIP_SCALE,
};

/// Attachment name for a digest handle: digests are opaque; unknown -> None.
pub fn attachment_known(digest: &str) -> bool {
    !digest.is_empty()
}
/// Attachment origin by gender/classic.
pub fn attachment_origin(female: bool, joint: bool, classic: bool) -> [f64; 3] {
    if classic {
        if female {
            FEMALE_CLASSIC_ORIGIN
        } else {
            MALE_CLASSIC_ORIGIN
        }
    } else if joint {
        if female {
            FEMALE_JOINT_ORIGIN
        } else {
            MALE_JOINT_ORIGIN
        }
    } else if female {
        FEMALE_ORIGIN
    } else {
        MALE_ORIGIN
    }
}

/// Full grip by gender/joint/classic; classic wins over joint,
/// matching [`attachment_origin`].
pub fn attachment_grip(female: bool, joint: bool, classic: bool) -> AttachmentGrip {
    if classic {
        if female {
            FEMALE_CLASSIC_GRIP
        } else {
            MALE_CLASSIC_GRIP
        }
    } else if joint {
        if female {
            FEMALE_JOINT_GRIP
        } else {
            MALE_JOINT_GRIP
        }
    } else if female {
        FEMALE_GRIP
    } else {
        MALE_GRIP
    }
}

/// Joint-carrier grip; `grenades` selects the `a_grenades` MD5 joint
/// variant used by the grenades table entries.
pub fn attachment_joint_grip(female: bool, grenades: bool) -> AttachmentGrip {
    match (female, grenades) {
        (true, true) => FEMALE_GRENADES_JOINT_GRIP,
        (true, false) => FEMALE_JOINT_GRIP,
        (false, true) => MALE_GRENADES_JOINT_GRIP,
        (false, false) => MALE_JOINT_GRIP,
    }
}

fn narrow3(value: [f64; 3]) -> Vec3 {
    vec3(value[0] as f32, value[1] as f32, value[2] as f32)
}

/// Grip carrier as a contracts transform; the `f64` table values
/// narrow to `f32`, matching the TS `fround` storage.
pub fn grip_model_transform(grip: &AttachmentGrip) -> ModelTransform {
    ModelTransform {
        origin: narrow3(grip.origin),
        axis: Axis {
            forward: narrow3(grip.axis[0]),
            left: narrow3(grip.axis[1]),
            up: narrow3(grip.axis[2]),
        },
        scale: narrow3(grip.scale),
    }
}

/// Table grip (`f64`, scale always 1) as a contracts transform.
pub fn table_grip_model_transform(grip: &tables::GripTransform) -> ModelTransform {
    ModelTransform {
        origin: narrow3(grip.origin),
        axis: Axis {
            forward: narrow3(grip.axis[0]),
            left: narrow3(grip.axis[1]),
            up: narrow3(grip.axis[2]),
        },
        scale: vec3(1.0, 1.0, 1.0),
    }
}

/// Identity transform (origin 0, unit axes, unit scale).
pub fn identity_transform() -> ModelTransform {
    ModelTransform {
        origin: vec3(0.0, 0.0, 0.0),
        axis: Axis {
            forward: vec3(1.0, 0.0, 0.0),
            left: vec3(0.0, 1.0, 0.0),
            up: vec3(0.0, 0.0, 1.0),
        },
        scale: vec3(1.0, 1.0, 1.0),
    }
}

/// `Q3_WEAPON_HAND_GRIP` as a contracts transform.
pub fn q3_hand_transform() -> ModelTransform {
    ModelTransform {
        origin: narrow3(Q3_WEAPON_HAND_GRIP.origin),
        axis: Axis {
            forward: narrow3(Q3_WEAPON_HAND_GRIP.axis[0]),
            left: narrow3(Q3_WEAPON_HAND_GRIP.axis[1]),
            up: narrow3(Q3_WEAPON_HAND_GRIP.axis[2]),
        },
        scale: narrow3(Q3_WEAPON_HAND_GRIP.scale),
    }
}

// ---------------------------------------------------------------------------
// Digest lookup (`q2WeaponAttachment` over the 119-entry table).
// ---------------------------------------------------------------------------

/// Attachment anchor kind (`"joint" | "mesh"`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WeaponAttachmentKind {
    Joint {
        name: &'static str,
    },
    Mesh {
        reference_frame: u32,
        vertices: [u32; 3],
    },
}

/// Resolved attachment (`ModelAttachmentDefinition`): exact `f64`
/// grip plus its contracts transform.
#[derive(Clone, Debug, PartialEq)]
pub struct WeaponAttachment {
    pub digest: &'static str,
    pub kind: WeaponAttachmentKind,
    pub grip: AttachmentGrip,
    pub transform: ModelTransform,
}

fn attachment_from_unified(unified: &tables::UnifiedAttachment) -> WeaponAttachment {
    let grip = AttachmentGrip {
        origin: unified.grip.origin,
        axis: unified.grip.axis,
        scale: GRIP_SCALE,
    };
    WeaponAttachment {
        digest: unified.digest,
        kind: match &unified.anchor {
            tables::AttachmentAnchor::Mesh {
                reference_frame,
                vertices,
            } => WeaponAttachmentKind::Mesh {
                reference_frame: *reference_frame,
                vertices: *vertices,
            },
            tables::AttachmentAnchor::Joint { joint_name } => {
                WeaponAttachmentKind::Joint { name: joint_name }
            }
        },
        grip,
        transform: grip_model_transform(&grip),
    }
}

/// `q2WeaponAttachment`: definition for a content digest, or `None`
/// (TS `null`) when the digest has no table entry. Mesh entries are
/// found before joint entries, matching the unified lookup.
pub fn q2_weapon_attachment(digest: &str) -> Option<WeaponAttachment> {
    tables::q2_weapon_attachment_unified(digest)
        .as_ref()
        .map(attachment_from_unified)
}

/// Whether a digest is known in either table. Unlike the legacy
/// [`attachment_known`] sample, this is strict table membership.
pub fn weapon_attachment_known(digest: &str) -> bool {
    tables::weapon_attachment_known(digest)
}

/// Grip transform for a digest, or `None` when unknown.
pub fn attachment_transform(digest: &str) -> Option<ModelTransform> {
    q2_weapon_attachment(digest).map(|entry| entry.transform)
}

/// Whether a digest anchors to a mesh vertex triple.
pub fn attachment_is_mesh(digest: &str) -> bool {
    matches!(
        q2_weapon_attachment(digest).map(|entry| entry.kind),
        Some(WeaponAttachmentKind::Mesh { .. })
    )
}

/// Whether a digest anchors to a named joint.
pub fn attachment_is_joint(digest: &str) -> bool {
    matches!(
        q2_weapon_attachment(digest).map(|entry| entry.kind),
        Some(WeaponAttachmentKind::Joint { .. })
    )
}

/// Mesh vertex triple for a digest, or `None` for joint/unknown.
pub fn attachment_vertices(digest: &str) -> Option<[u32; 3]> {
    match q2_weapon_attachment(digest)?.kind {
        WeaponAttachmentKind::Mesh { vertices, .. } => Some(vertices),
        WeaponAttachmentKind::Joint { .. } => None,
    }
}

/// Mesh reference frame for a digest, or `None` for joint/unknown.
pub fn attachment_reference_frame(digest: &str) -> Option<u32> {
    match q2_weapon_attachment(digest)?.kind {
        WeaponAttachmentKind::Mesh {
            reference_frame, ..
        } => Some(reference_frame),
        WeaponAttachmentKind::Joint { .. } => None,
    }
}

/// Joint name for a digest, or `None` for mesh/unknown.
pub fn attachment_joint_name(digest: &str) -> Option<&'static str> {
    match q2_weapon_attachment(digest)?.kind {
        WeaponAttachmentKind::Joint { name } => Some(name),
        WeaponAttachmentKind::Mesh { .. } => None,
    }
}

// ---------------------------------------------------------------------------
// Transform composition (`render/scene/models/transform.ts`).
// ---------------------------------------------------------------------------

/// `at`: checked indexing; missing entries are an error.
pub fn at<'a, T>(values: &'a [T], index: usize, label: &str) -> Result<&'a T, String> {
    values
        .get(index)
        .ok_or_else(|| format!("Missing {label} {index}"))
}

/// `modelWorldDirection`: transform a direction (scale, then axes).
pub fn model_world_direction(transform: &ModelTransform, value: Vec3) -> Vec3 {
    let x = value.x * transform.scale.x;
    let y = value.y * transform.scale.y;
    let z = value.z * transform.scale.z;
    vec3(
        (transform.axis.forward.x * x + transform.axis.left.x * y) + transform.axis.up.x * z,
        (transform.axis.forward.y * x + transform.axis.left.y * y) + transform.axis.up.y * z,
        (transform.axis.forward.z * x + transform.axis.left.z * y) + transform.axis.up.z * z,
    )
}

/// `modelWorldPoint`: transform a point (origin plus direction).
pub fn model_world_point(transform: &ModelTransform, value: Vec3) -> Vec3 {
    let direction = model_world_direction(transform, value);
    vec3(
        transform.origin.x + direction.x,
        transform.origin.y + direction.y,
        transform.origin.z + direction.z,
    )
}

/// `q3ModelViewOrigin`: Q3 `R_RotateForEntity` projects onto the
/// axes, with reciprocal first-axis length for non-normalized axes.
pub fn q3_model_view_origin(
    origin: Vec3,
    axis: &Axis,
    camera: Vec3,
    non_normalized_axes: bool,
) -> Vec3 {
    let delta = sub3(camera, origin);
    let length = length3(axis.forward);
    let scale = if non_normalized_axes {
        if length == 0.0 {
            0.0
        } else {
            1.0 / length
        }
    } else {
        1.0
    };
    vec3(
        dot3(delta, axis.forward) * scale,
        dot3(delta, axis.left) * scale,
        dot3(delta, axis.up) * scale,
    )
}

/// `modelLocalDelta`: inverse-transform a delta; singular
/// transforms are an error. Quotients are computed in `f64` like
/// the TS object-literal return, then stored as `f32`.
pub fn model_local_delta(transform: &ModelTransform, value: Vec3) -> Result<Vec3, String> {
    let a = scale3(transform.axis.forward, transform.scale.x);
    let b = scale3(transform.axis.left, transform.scale.y);
    let c = scale3(transform.axis.up, transform.scale.z);
    let bc = cross3(b, c);
    let ca = cross3(c, a);
    let ab = cross3(a, b);
    let determinant = f64::from(dot3(a, bc));
    if determinant == 0.0 {
        return Err("Model transform is singular".to_string());
    }
    Ok(vec3(
        (f64::from(dot3(value, bc)) / determinant) as f32,
        (f64::from(dot3(value, ca)) / determinant) as f32,
        (f64::from(dot3(value, ab)) / determinant) as f32,
    ))
}

/// `composeModelTransform`: compose complete linear transforms
/// into axis columns; this also retains shear. Result scale is 1.
pub fn compose_model_transform(parent: &ModelTransform, child: &ModelTransform) -> ModelTransform {
    ModelTransform {
        origin: model_world_point(parent, child.origin),
        axis: Axis {
            forward: model_world_direction(parent, scale3(child.axis.forward, child.scale.x)),
            left: model_world_direction(parent, scale3(child.axis.left, child.scale.y)),
            up: model_world_direction(parent, scale3(child.axis.up, child.scale.z)),
        },
        scale: vec3(1.0, 1.0, 1.0),
    }
}

fn empty_bounds() -> Bounds {
    Bounds {
        min: vec3(99999.0, 99999.0, 99999.0),
        max: vec3(-99999.0, -99999.0, -99999.0),
    }
}

fn add_point_to_bounds(bounds: &Bounds, point: Vec3) -> Bounds {
    Bounds {
        min: vec3(
            if point.x < bounds.min.x {
                point.x
            } else {
                bounds.min.x
            },
            if point.y < bounds.min.y {
                point.y
            } else {
                bounds.min.y
            },
            if point.z < bounds.min.z {
                point.z
            } else {
                bounds.min.z
            },
        ),
        max: vec3(
            if point.x > bounds.max.x {
                point.x
            } else {
                bounds.max.x
            },
            if point.y > bounds.max.y {
                point.y
            } else {
                bounds.max.y
            },
            if point.z > bounds.max.z {
                point.z
            } else {
                bounds.max.z
            },
        ),
    }
}

/// `modelWorldBounds`: transform all eight bounds corners.
pub fn model_world_bounds(transform: &ModelTransform, bounds: &Bounds) -> Bounds {
    let mut result = empty_bounds();
    for corner in 0..8 {
        let point = vec3(
            if corner & 1 != 0 {
                bounds.max.x
            } else {
                bounds.min.x
            },
            if corner & 2 != 0 {
                bounds.max.y
            } else {
                bounds.min.y
            },
            if corner & 4 != 0 {
                bounds.max.z
            } else {
                bounds.min.z
            },
        );
        result = add_point_to_bounds(&result, model_world_point(transform, point));
    }
    result
}

/// `alignModelAttachment`: register a model-space grip against a
/// destination socket without changing its size. Singular sources
/// are an error.
pub fn align_model_attachment(
    source: &ModelTransform,
    destination: &ModelTransform,
) -> Result<ModelTransform, String> {
    let inverse = ModelTransform {
        origin: model_local_delta(source, scale3(source.origin, -1.0))?,
        axis: Axis {
            forward: model_local_delta(source, vec3(1.0, 0.0, 0.0))?,
            left: model_local_delta(source, vec3(0.0, 1.0, 0.0))?,
            up: model_local_delta(source, vec3(0.0, 0.0, 1.0))?,
        },
        scale: vec3(1.0, 1.0, 1.0),
    };
    Ok(compose_model_transform(destination, &inverse))
}

// ---------------------------------------------------------------------------
// Grip sockets (`render/scene/models/grip.ts`, pure composition).
// ---------------------------------------------------------------------------

/// `triangle`: orthonormal socket from three positions, or `None`
/// (TS `null`) when the edge or area is zero. Origin is `a`,
/// forward is `b - a`, up is the triangle normal.
pub fn triangle_transform(a: Vec3, b: Vec3, c: Vec3) -> Option<ModelTransform> {
    let forward = sub3(b, a);
    let normal = cross3(forward, sub3(c, a));
    let length = length3(forward);
    let area = length3(normal);
    if length == 0.0 || area == 0.0 {
        return None;
    }
    let x = scale3(forward, 1.0 / length);
    let z = scale3(normal, 1.0 / area);
    Some(ModelTransform {
        origin: a,
        axis: Axis {
            forward: x,
            left: cross3(z, x),
            up: z,
        },
        scale: vec3(1.0, 1.0, 1.0),
    })
}

/// Mesh grip precomputation in `createModelGrip`: invert the
/// reference-frame triangle against identity, then compose with
/// the definition grip. A degenerate reference is an error.
pub fn mesh_relative_grip(
    reference_positions: [Vec3; 3],
    grip: &ModelTransform,
) -> Result<ModelTransform, String> {
    let initial = triangle_transform(
        reference_positions[0],
        reference_positions[1],
        reference_positions[2],
    )
    .ok_or_else(|| "Model attachment reference is degenerate".to_string())?;
    let inverse = align_model_attachment(&initial, &identity_transform())?;
    Ok(compose_model_transform(&inverse, grip))
}

/// [`mesh_relative_grip`] with positions picked from a frame by
/// the definition vertices (`"attachment vertex"` when missing).
pub fn mesh_relative_grip_from_vertices(
    frame_positions: &[Vec3],
    vertices: [u32; 3],
    grip: &ModelTransform,
) -> Result<ModelTransform, String> {
    let positions = [
        *at(frame_positions, vertices[0] as usize, "attachment vertex")?,
        *at(frame_positions, vertices[1] as usize, "attachment vertex")?,
        *at(frame_positions, vertices[2] as usize, "attachment vertex")?,
    ];
    mesh_relative_grip(positions, grip)
}

/// Mesh grip application: current triangle composed with the
/// relative grip, or `None` when the current triangle degenerates.
pub fn apply_mesh_grip(
    current_positions: [Vec3; 3],
    relative: &ModelTransform,
) -> Option<ModelTransform> {
    let current = triangle_transform(
        current_positions[0],
        current_positions[1],
        current_positions[2],
    )?;
    Some(compose_model_transform(&current, relative))
}

/// [`apply_mesh_grip`] with positions picked from a frame by the
/// definition vertices (`"attachment vertex"` when missing).
pub fn apply_mesh_grip_from_vertices(
    frame_positions: &[Vec3],
    vertices: [u32; 3],
    relative: &ModelTransform,
) -> Result<Option<ModelTransform>, String> {
    let positions = [
        *at(frame_positions, vertices[0] as usize, "attachment vertex")?,
        *at(frame_positions, vertices[1] as usize, "attachment vertex")?,
        *at(frame_positions, vertices[2] as usize, "attachment vertex")?,
    ];
    Ok(apply_mesh_grip(positions, relative))
}

/// Joint grip application: sampled tag transform (uniform
/// `tag_scale`) composed with the definition grip.
pub fn apply_joint_grip(
    tag_origin: Vec3,
    tag_axis: &Axis,
    tag_scale: f32,
    grip: &ModelTransform,
) -> ModelTransform {
    let tag = ModelTransform {
        origin: tag_origin,
        axis: tag_axis.clone(),
        scale: vec3(tag_scale, tag_scale, tag_scale),
    };
    compose_model_transform(&tag, grip)
}

// ---------------------------------------------------------------------------
// Held-weapon registration (foreign + native live composition).
// ---------------------------------------------------------------------------

/// Foreign held transform (`ForeignHeldWeapons.frame`): without a
/// declaration, a Q2 source uses its table grip only when that grip
/// anchors to a mesh; joint/unknown/declared sources keep
/// `held_grip`. The chosen grip is aligned to the Q3 hand socket.
pub fn foreign_held_transform(
    has_declaration: bool,
    is_q2: bool,
    digest: &str,
    held_grip: &ModelTransform,
) -> Result<ModelTransform, String> {
    let source = if !has_declaration && is_q2 {
        q2_weapon_attachment(digest)
    } else {
        None
    };
    let chosen = match &source {
        Some(entry) if matches!(entry.kind, WeaponAttachmentKind::Mesh { .. }) => {
            entry.transform.clone()
        }
        _ => held_grip.clone(),
    };
    align_model_attachment(&chosen, &q3_hand_transform())
}

/// Native held transform (`NativeHeldWeapons.attachment`):
/// `hand = compose(selected, sampled_grip)`, then
/// `compose(align(Q3 hand, hand), held)`.
pub fn native_held_transform(
    selected: &ModelTransform,
    sampled_grip: &ModelTransform,
    held: &ModelTransform,
) -> Result<ModelTransform, String> {
    let hand = compose_model_transform(selected, sampled_grip);
    let aligned = align_model_attachment(&q3_hand_transform(), &hand)?;
    Ok(compose_model_transform(&aligned, held))
}

/// Attached child placement (`attachSceneEntity` transforms):
/// the composed child transform and its previous origin carried
/// through the tag transform.
#[derive(Clone, Debug, PartialEq)]
pub struct AttachedPlacement {
    pub transform: ModelTransform,
    pub previous_origin: Vec3,
}

/// `attachSceneEntity` transform step: `parent * tag * child`,
/// with the child's previous-origin delta rotated by `parent * tag`.
pub fn attached_placement(
    parent: &ModelTransform,
    tag_origin: Vec3,
    tag_axis: &Axis,
    tag_scale: f32,
    child: &ModelTransform,
    child_previous_origin: Vec3,
) -> AttachedPlacement {
    let tag_transform = compose_model_transform(
        parent,
        &ModelTransform {
            origin: tag_origin,
            axis: tag_axis.clone(),
            scale: vec3(tag_scale, tag_scale, tag_scale),
        },
    );
    let transform = compose_model_transform(&tag_transform, child);
    let delta = model_world_direction(&tag_transform, sub3(child_previous_origin, child.origin));
    AttachedPlacement {
        previous_origin: vec3(
            transform.origin.x + delta.x,
            transform.origin.y + delta.y,
            transform.origin.z + delta.z,
        ),
        transform,
    }
}
