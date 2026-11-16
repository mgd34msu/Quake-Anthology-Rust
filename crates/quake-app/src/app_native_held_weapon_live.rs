// NEEDS-LIB-REGISTRATION: pub mod app_native_held_weapon_live; in crates/quake-app/src/lib.rs
// SPDX-License-Identifier: GPL-2.0-or-later
//! Native held-weapon live layer.
//! Port of `NativeHeldWeapons` in
//! `src/app/bootstrap/native-held-weapon.ts`: the per-content grip
//! cache (`grip`), carrier attachment preparation (`attachment`),
//! and the resolved held-entity transform composition
//! (`composeModelTransform` / `alignModelAttachment` over the
//! sampled hand grip).
//!
//! Scores kernels are reused, not re-declared:
//! [`crate::scores::attachment_path`] (sidecar path),
//! [`crate::scores::grip_key`] (cache key) and
//! [`crate::scores::OPACITY_DEFAULT`] (inherited opacity default).
//! Attachment definitions come from the content seams
//! (`read_model_attachment` for the `.attachment.json` sidecar,
//! `q2_weapon_attachment_unified` for the built-in Q2 table) and
//! the hand registration from `Q3_WEAPON_HAND_GRIP`.
//!
//! Divergences: the TS cache holds `Promise`s and `attachment` is
//! `async`; the Rust layer is synchronous and caches the settled
//! `Result` (a failed grip preparation re-raises on every later
//! lookup, like a cached rejected promise). `createModelGrip`
//! (`render/scene/models/grip.ts`) stays behind the
//! [`NativeHeldAssets::create_grip`] seam because its Rust port
//! lives in `quake-render` over decoded format models and
//! `quake-app` does not depend on `quake-render`; the grip value
//! keeps the TS shape `(entity) => ModelTransform | null` (plus
//! `Err` for the TS throws). Transform composition is ported here
//! over the contracts [`ModelTransform`], mirroring
//! `render/scene/models/transform.ts` and `attachment.ts`.

use std::collections::HashMap;
use std::rc::Rc;

use quake_content::model_attachment::{
    read_model_attachment, ModelAttachment, ModelGrip as ContentModelGrip,
};
use quake_content::q2_weapon_attachments::{
    q2_weapon_attachment_unified, AttachmentAnchor, GripTransform, UnifiedAttachment,
};
use quake_content::q3_held_weapons::{HandGrip, Q3_WEAPON_HAND_GRIP};
use quake_contracts::math::{Axis, Vec3};
use quake_contracts::scene::{DecodedModel, ModelTransform, SceneEntity};
use quake_core::math::{cross3, dot3, length3, scale3, sub3, vec3};

use crate::app_settings_io::{ModelDistance, ModelReplacementPolicy};
use crate::scores::{attachment_path, grip_key, OPACITY_DEFAULT};

/// Error when the selected replacement has no prepared grip
/// (`Native attachment replacement changed after preparation`).
pub const NATIVE_ATTACHMENT_CHANGED_MESSAGE: &str =
    "Native attachment replacement changed after preparation";

/// Held-entity resolution purpose (`"view" | "shadow"`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HeldPurpose {
    View,
    Shadow,
}

impl HeldPurpose {
    /// TS purpose string.
    pub fn name(self) -> &'static str {
        match self {
            HeldPurpose::View => "view",
            HeldPurpose::Shadow => "shadow",
        }
    }
}

/// Alias model kinds that may carry a replacement
/// (`"q1-mdl" | "q2-md2"` in `replacements.ts`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HeldAliasKind {
    Q1Mdl,
    Q2Md2,
}

/// Alias kind of a decoded model, `None` for non-alias models.
pub fn held_alias_kind(model: &DecodedModel) -> Option<HeldAliasKind> {
    match model {
        DecodedModel::Q1Alias { .. } => Some(HeldAliasKind::Q1Mdl),
        DecodedModel::Q2Alias { .. } => Some(HeldAliasKind::Q2Md2),
        _ => None,
    }
}

/// Attachment anchor (`ModelAttachmentDefinition` kind union).
#[derive(Clone, Debug, PartialEq)]
pub enum HeldAttachmentKind {
    Joint { name: String },
    Mesh { reference_frame: i32, vertices: [i32; 3] },
}

/// Attachment definition (`ModelAttachmentDefinition` in
/// `contracts/model-attachment.ts`): source digest, model-space
/// grip transform, and joint/mesh anchor.
#[derive(Clone, Debug, PartialEq)]
pub struct HeldAttachmentDefinition {
    pub digest: String,
    pub grip: ModelTransform,
    pub kind: HeldAttachmentKind,
}

/// Content grip (sidecar `readModelAttachment` output) as a
/// contracts transform.
pub fn model_transform_from_content_grip(grip: &ContentModelGrip) -> ModelTransform {
    ModelTransform {
        origin: grip.origin,
        axis: Axis {
            forward: grip.axis[0],
            left: grip.axis[1],
            up: grip.axis[2],
        },
        scale: grip.scale,
    }
}

/// Q2 table grip (`f64` carriers, scale always 1) as a contracts
/// transform; the narrowing matches the TS `fround` storage.
pub fn model_transform_from_grip_transform(grip: &GripTransform) -> ModelTransform {
    let narrow = |value: [f64; 3]| vec3(value[0] as f32, value[1] as f32, value[2] as f32);
    ModelTransform {
        origin: narrow(grip.origin),
        axis: Axis {
            forward: narrow(grip.axis[0]),
            left: narrow(grip.axis[1]),
            up: narrow(grip.axis[2]),
        },
        scale: vec3(1.0, 1.0, 1.0),
    }
}

/// Q3 hand grip (`HandGrip` carriers) as a contracts transform.
pub fn model_transform_from_hand_grip(grip: &HandGrip) -> ModelTransform {
    let narrow = |value: [f64; 3]| vec3(value[0] as f32, value[1] as f32, value[2] as f32);
    ModelTransform {
        origin: narrow(grip.origin),
        axis: Axis {
            forward: narrow(grip.axis[0]),
            left: narrow(grip.axis[1]),
            up: narrow(grip.axis[2]),
        },
        scale: narrow(grip.scale),
    }
}

/// `Q3_WEAPON_HAND_GRIP` in contracts transform form: Q3's native
/// guns share this authored tag registration across player models.
pub fn q3_weapon_hand_grip() -> ModelTransform {
    model_transform_from_hand_grip(&Q3_WEAPON_HAND_GRIP)
}

/// Sidecar definition (`readModelAttachment` output) normalized to
/// [`HeldAttachmentDefinition`].
pub fn definition_from_sidecar(attachment: &ModelAttachment) -> HeldAttachmentDefinition {
    match attachment {
        ModelAttachment::Joint { digest, grip, name } => HeldAttachmentDefinition {
            digest: digest.clone(),
            grip: model_transform_from_content_grip(grip),
            kind: HeldAttachmentKind::Joint { name: name.clone() },
        },
        ModelAttachment::Mesh { digest, grip, reference_frame, vertices } => {
            HeldAttachmentDefinition {
                digest: digest.clone(),
                grip: model_transform_from_content_grip(grip),
                kind: HeldAttachmentKind::Mesh {
                    reference_frame: *reference_frame,
                    vertices: *vertices,
                },
            }
        }
    }
}

/// Built-in Q2 definition (`q2WeaponAttachment` output) normalized
/// to [`HeldAttachmentDefinition`].
pub fn definition_from_q2_attachment(attachment: &UnifiedAttachment) -> HeldAttachmentDefinition {
    HeldAttachmentDefinition {
        digest: attachment.digest.to_string(),
        grip: model_transform_from_grip_transform(&attachment.grip),
        kind: match &attachment.anchor {
            AttachmentAnchor::Joint { joint_name } => HeldAttachmentKind::Joint {
                name: (*joint_name).to_string(),
            },
            AttachmentAnchor::Mesh { reference_frame, vertices } => HeldAttachmentKind::Mesh {
                reference_frame: *reference_frame as i32,
                vertices: [vertices[0] as i32, vertices[1] as i32, vertices[2] as i32],
            },
        },
    }
}

// ---------------------------------------------------------------------------
// Transform composition (`render/scene/models/transform.ts` +
// `attachment.ts`, over the contracts transform).
// ---------------------------------------------------------------------------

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
/// into axis columns; this also retains shear.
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

/// `alignModelAttachment`: register a model-space grip against a
/// destination socket without changing its size.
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
// Replacement selection (`render/scene/models/replacements.ts`, over
// the contracts scene entity).
// ---------------------------------------------------------------------------

/// `replacementEntity`: the entity re-pointed at its MD5
/// replacement resource/model, or `None` when the model is not an
/// alias model or carries no replacement.
pub fn replacement_entity(entity: &SceneEntity) -> Option<SceneEntity> {
    let replacement = match &entity.model {
        DecodedModel::Q1Alias { replacement, .. } | DecodedModel::Q2Alias { replacement, .. } => {
            replacement.as_ref()?
        }
        _ => return None,
    };
    let mut replaced = entity.clone();
    replaced.resource = replacement.resource.clone();
    replaced.model = DecodedModel::Md5(replacement.model.clone());
    Some(replaced)
}

/// `selectModelEntity`: Q2 shadows use the loaded skeleton
/// independently of the eye-distance LOD (`purpose` gate).
pub fn select_model_entity(
    entity: &SceneEntity,
    camera: Vec3,
    policy: &ModelReplacementPolicy,
    purpose: HeldPurpose,
) -> SceneEntity {
    let Some(alias) = held_alias_kind(&entity.model) else {
        return entity.clone();
    };
    let enabled = match alias {
        HeldAliasKind::Q1Mdl => policy.q1_enhanced,
        HeldAliasKind::Q2Md2 => policy.q2_load && policy.q2_use,
    };
    if !enabled {
        return entity.clone();
    }
    let distance = match &policy.distance {
        ModelDistance::Value(value) => *value,
        ModelDistance::Source => match alias {
            HeldAliasKind::Q2Md2 => policy.q2_distance,
            HeldAliasKind::Q1Mdl => 0.0,
        },
    };
    if purpose == HeldPurpose::View
        && distance > 0.0
        && f64::from(length3(sub3(entity.transform.origin, camera))) > distance
    {
        return entity.clone();
    }
    replacement_entity(entity).unwrap_or_else(|| entity.clone())
}

/// Carrier inheritance (`inherit` in `attachment`): the held tree
/// takes the carrier's flags, opacity (defaulting to
/// [`OPACITY_DEFAULT`]), lighting origin and shadow plane,
/// recursively through attachments.
pub fn inherit_held_entity(carrier: &SceneEntity, entity: &SceneEntity) -> SceneEntity {
    let mut inherited = entity.clone();
    inherited.flags = carrier.flags;
    inherited.opacity = Some(carrier.opacity.unwrap_or(OPACITY_DEFAULT));
    inherited.lighting_origin = carrier.lighting_origin;
    inherited.shadow_plane = carrier.shadow_plane;
    inherited.attachments = entity
        .attachments
        .iter()
        .map(|attachment| {
            let mut nested = attachment.clone();
            nested.entity = Box::new(inherit_held_entity(carrier, &attachment.entity));
            nested
        })
        .collect();
    inherited
}

// ---------------------------------------------------------------------------
// Live class (`NativeHeldWeapons`).
// ---------------------------------------------------------------------------

/// Prepared grip (`Grip` in TS): samples the carrier's hand
/// transform for one posed entity; `Ok(None)` is the TS `null`
/// (degenerate socket at evaluation time).
pub type HeldGrip = Rc<dyn Fn(&SceneEntity) -> Result<Option<ModelTransform>, String>>;

/// Asset seam (`NativeHeldAssets` in TS): the replacement policy,
/// the per-content mount opener, and grip preparation
/// (`createModelGrip`, staged — see the module note).
pub trait NativeHeldAssets {
    /// Replacement policy (`modelPolicy`).
    fn model_policy(&self) -> ModelReplacementPolicy;
    /// Open `path` in `content`'s mounts (`provider(content)`
    /// then `mounts.open`); `None` when absent (TS `null` file).
    fn open(&self, content: &str, path: &str) -> Option<Vec<u8>>;
    /// Prepare a grip for `reference` from `definition`
    /// (`createModelGrip`).
    fn create_grip(
        &self,
        reference: &SceneEntity,
        definition: &HeldAttachmentDefinition,
    ) -> Result<HeldGrip, String>;
}

/// `NativeHeldWeapons`: grip cache plus attachment preparation
/// over the asset seam.
pub struct NativeHeldWeapons<A: NativeHeldAssets> {
    assets: A,
    grips: HashMap<String, Result<Option<HeldGrip>, String>>,
}

impl<A: NativeHeldAssets> NativeHeldWeapons<A> {
    /// Construct with an empty grip cache.
    pub fn new(assets: A) -> Self {
        Self { assets, grips: HashMap::new() }
    }

    /// Borrow the asset seam.
    pub fn assets(&self) -> &A {
        &self.assets
    }

    /// Cached grip preparations (settled results, failures kept).
    pub fn grip_cache_len(&self) -> usize {
        self.grips.len()
    }

    /// Cached grip preparation (`grip` in TS): keyed by
    /// `{content}/{resource-id}`; the sidecar wins when present
    /// (its parse errors propagate), otherwise the built-in Q2
    /// table by digest, otherwise no grip.
    fn grip(
        &mut self,
        content: &str,
        entity: &SceneEntity,
    ) -> Result<Option<HeldGrip>, String> {
        let key = grip_key(content, &entity.resource.id);
        if let Some(existing) = self.grips.get(&key) {
            return existing.clone();
        }
        let prepared = self.prepare_grip(content, entity);
        self.grips.insert(key, prepared.clone());
        prepared
    }

    fn prepare_grip(
        &self,
        content: &str,
        entity: &SceneEntity,
    ) -> Result<Option<HeldGrip>, String> {
        let path = attachment_path(&entity.resource.requested_path);
        let definition = match self.assets.open(content, &path) {
            Some(bytes) => Some(definition_from_sidecar(&read_model_attachment(&bytes)?)),
            None => q2_weapon_attachment_unified(&entity.resource.digest)
                .as_ref()
                .map(definition_from_q2_attachment),
        };
        let Some(definition) = definition else {
            return Ok(None);
        };
        Ok(Some(self.assets.create_grip(entity, &definition)?))
    }

    /// Prepare the carrier's attachment (`attachment` in TS). A
    /// carrier model with no attachment definition (a third-party
    /// player model) holds no weapon: `Ok(None)`, not a fault.
    /// The replacement grip is prepared alongside the original so
    /// resolution can switch with the selected model.
    pub fn attachment(
        &mut self,
        content: &str,
        carrier: &SceneEntity,
    ) -> Result<Option<HeldAttachment>, String> {
        let Some(original) = self.grip(content, carrier)? else {
            return Ok(None);
        };
        let enhanced = match replacement_entity(carrier) {
            None => None,
            Some(replacement) => self.grip(content, &replacement)?,
        };
        Ok(Some(HeldAttachment {
            carrier: carrier.clone(),
            original,
            enhanced,
            policy: self.assets.model_policy(),
        }))
    }
}

/// Prepared carrier attachment (the `child => ResolvedHeldEntity`
/// closure returned by `attachment` in TS).
pub struct HeldAttachment {
    carrier: SceneEntity,
    original: HeldGrip,
    enhanced: Option<HeldGrip>,
    policy: ModelReplacementPolicy,
}

impl HeldAttachment {
    /// Carrier the attachment was prepared for.
    pub fn carrier(&self) -> &SceneEntity {
        &self.carrier
    }

    /// Whether a replacement grip was prepared (the carrier has a
    /// replacement with its own attachment definition).
    pub fn has_enhanced_grip(&self) -> bool {
        self.enhanced.is_some()
    }

    /// Bind one held child (TS returned closure applied to
    /// `child`): carrier facts are inherited once, here.
    pub fn bind(&self, child: &SceneEntity) -> ResolvedHeldEntity {
        ResolvedHeldEntity {
            carrier: self.carrier.clone(),
            held: inherit_held_entity(&self.carrier, child),
            original: Rc::clone(&self.original),
            enhanced: self.enhanced.as_ref().map(Rc::clone),
            policy: self.policy.clone(),
        }
    }
}

/// Resolved held entity (`ResolvedHeldEntity` in TS): callable
/// per camera/purpose via [`ResolvedHeldEntity::resolve`].
pub struct ResolvedHeldEntity {
    carrier: SceneEntity,
    held: SceneEntity,
    original: HeldGrip,
    enhanced: Option<HeldGrip>,
    policy: ModelReplacementPolicy,
}

impl ResolvedHeldEntity {
    /// Held entity with carrier facts inherited (pre-resolution).
    pub fn held(&self) -> &SceneEntity {
        &self.held
    }

    /// Resolve for `camera`/`purpose` (the TS call): select the
    /// carrier model, sample its grip, and compose
    /// `align(hand-grip, hand) * held`. `Ok(None)` when the
    /// sampled grip is degenerate; selecting a replacement whose
    /// grip was not prepared is an error.
    pub fn resolve(
        &self,
        camera: Vec3,
        purpose: HeldPurpose,
    ) -> Result<Option<SceneEntity>, String> {
        let selected = select_model_entity(&self.carrier, camera, &self.policy, purpose);
        let sample = if selected.resource.id == self.carrier.resource.id {
            Some(&self.original)
        } else {
            self.enhanced.as_ref()
        };
        let Some(sample) = sample else {
            return Err(NATIVE_ATTACHMENT_CHANGED_MESSAGE.to_string());
        };
        let Some(grip) = sample(&selected)? else {
            return Ok(None);
        };
        let hand = compose_model_transform(&selected.transform, &grip);
        let aligned = align_model_attachment(&q3_weapon_hand_grip(), &hand)?;
        let transform = compose_model_transform(&aligned, &self.held.transform);
        let mut resolved = self.held.clone();
        resolved.previous_origin = transform.origin;
        resolved.transform = transform;
        Ok(Some(resolved))
    }
}
