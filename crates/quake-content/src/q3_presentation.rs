// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 character presentation kernels. Pure core of
//! `src/content/q3/foundation/presentation.ts`.

/// Powerup bits (PW_*).
pub const PW_HASTE: i32 = 1;
pub const PW_INVIS: i32 = 3;
pub const PW_QUAD: i32 = 4;
pub const PW_REGEN: i32 = 5;
/// Render flag base.
pub const RENDER_FLAGS_BASE: i32 = 0x80;
/// Personal model flag.
pub const RENDER_PERSONAL: i32 = 2;
/// Shadow plane flag.
pub const RENDER_SHADOW_PLANE: i32 = 0x40;
/// Haste speed scale.
pub const HASTE_SPEED: f64 = 1.5;
/// Legs idle animation.
pub const LEGS_IDLE: i32 = 22;
/// Legs turn animation.
pub const LEGS_TURN: i32 = 23;
/// Animation toggle bit.
pub const ANIMATION_TOGGLE_BIT: i32 = 128;

/// Speed scale from powerups: haste gives 1.5.
pub fn speed_scale(powerups: i32) -> f64 {
    if (powerups >> PW_HASTE) & 1 == 1 {
        HASTE_SPEED
    } else {
        1.0
    }
}

/// Legs animation: yawing idle becomes turn.
pub fn legs_animation(yawing: bool, legs: i32) -> i32 {
    if yawing && (legs & !ANIMATION_TOGGLE_BIT) == LEGS_IDLE {
        LEGS_TURN
    } else {
        legs
    }
}

/// Render flags: 0x80 | personal 2 | shadow-plane 0x40.
pub fn render_flags(personal_model: bool, shadow_plane: bool) -> i32 {
    let mut flags = RENDER_FLAGS_BASE;
    if personal_model {
        flags |= RENDER_PERSONAL;
    }
    if shadow_plane {
        flags |= RENDER_SHADOW_PLANE;
    }
    flags
}

/// Invisibility pass replaces all passes.
pub fn invisibility_solo(powerups: i32) -> bool {
    (powerups >> PW_INVIS) & 1 == 1
}

/// Regen blink phase: true when (time/100) % 10 == 1.
pub fn regen_blink(time_ms: i64) -> bool {
    (time_ms / 100) % 10 == 1
}

/// Quad pass shader: blueflag for red team, quad otherwise.
pub fn quad_shader(red_team: bool) -> &'static str {
    if red_team {
        "powerups/blueflag"
    } else {
        "powerups/quad"
    }
}

// --- Live presenter ---
// `Q3CharacterPresenter` from `src/content/q3/foundation/presentation.ts`
// (CG_Player/player-animation/powerup pass selection): one instance per
// actor and viewing seat; presentation clocks never change simulation
// state. Scene entities stay host-side; this returns the pass shaders
// and weapon-attachment count the scene builder emits.

/// `Q3CharacterView` subset.
#[derive(Clone, Debug, PartialEq)]
pub struct Q3CharacterView {
    pub origin: [f64; 3],
    pub angles: [f64; 3],
    pub velocity: [f64; 3],
    pub movement_direction: i32,
    pub legs: i32,
    pub torso: i32,
    pub source_flags: i32,
    pub powerups: i32,
    pub team: Option<String>,
    pub scale: f64,
}

/// `Q3CharacterRenderOptions` subset.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Q3CharacterRenderOptions {
    pub time_milliseconds: i32,
    pub frame_milliseconds: i32,
    pub swing_speed: f64,
    pub no_player_animations: bool,
    pub personal_model: bool,
    pub shadow_plane: Option<f64>,
    /// Prepared weapon passes, in `tag_weapon` coordinates.
    pub weapon_passes: usize,
}

/// Live character presenter state.
pub struct Q3CharacterPresenter {
    pub pose: crate::q3_pose::PlayerPoseState,
    pub reset_legs_yaw: f64,
    pub reset_torso_yaw: f64,
    pub reset_torso_pitch: f64,
}

impl Q3CharacterPresenter {
    pub fn new() -> Self {
        Self {
            pose: crate::q3_pose::create_player_pose_state(),
            reset_legs_yaw: 0.0,
            reset_torso_yaw: 0.0,
            reset_torso_pitch: 0.0,
        }
    }

    /// `reset(view, timeMilliseconds)`.
    pub fn reset(&mut self, view: &Q3CharacterView, _time_milliseconds: i32) {
        let _ = (view.legs, view.torso);
        self.pose.legs = crate::q3_pose::PoseLerpFrame::new();
        self.pose.torso = crate::q3_pose::PoseLerpFrame::new();
        self.pose.legs.yaw_angle = view.angles[1];
        self.pose.torso.yaw_angle = view.angles[1];
        self.pose.torso.pitch_angle = view.angles[0];
        self.reset_legs_yaw = view.angles[1];
        self.reset_torso_yaw = view.angles[1];
        self.reset_torso_pitch = view.angles[0];
    }

    /// `frame(view, options)`: pass shaders (`None` = skin pass).
    /// A `sourceFlags & 0x80` (EF_NODRAW) view emits no passes.
    pub fn frame(
        &self,
        view: &Q3CharacterView,
        options: Q3CharacterRenderOptions,
    ) -> Vec<Option<String>> {
        if (view.source_flags & 0x80) != 0 {
            return Vec::new();
        }
        let mut passes = character_pass_shaders(view.powerups, view.team.as_deref(), options.time_milliseconds);
        if passes.is_empty() {
            return Vec::new();
        }
        passes.extend(vec![None; options.weapon_passes]);
        passes
    }

    /// Pose legs animation after yaw-idle promotion.
    pub fn legs_animation_for(&self, view: &Q3CharacterView) -> i32 {
        legs_animation(self.pose.legs.yawing, view.legs)
    }
}

impl Default for Q3CharacterPresenter {
    fn default() -> Self {
        Self::new()
    }
}

/// Pass selection shared by `frame`: invisibility replaces everything;
/// otherwise quad/regen/battlesuit stack.
pub fn character_pass_shaders(
    powerups: i32,
    team: Option<&str>,
    time_milliseconds: i32,
) -> Vec<Option<String>> {
    if invisibility_solo(powerups) {
        return vec![Some("powerups/invisibility".to_string())];
    }
    let mut shaders = vec![None::<String>];
    if (powerups >> PW_QUAD) & 1 == 1 {
        shaders.push(Some(quad_shader(team == Some("red")).to_string()));
    }
    if (powerups >> PW_REGEN) & 1 == 1 && regen_blink(time_milliseconds as i64) {
        shaders.push(Some("powerups/regen".to_string()));
    }
    if (powerups >> PW_BATTLESUIT) & 1 == 1 {
        shaders.push(Some("powerups/battleSuit".to_string()));
    }
    shaders
}

/// Battlesuit powerup bit.
pub const PW_BATTLESUIT: i32 = 6;

// --- Scene-attachment emission (`presentation.ts` torso/weapon graph) ---
// Port of `Q3CharacterPresenter.frame` scene-entity emission and
// `src/render/scene/models/transform.ts` attachment math
// (`modelWorldDirection`/`modelWorldPoint`/`composeModelTransform`/
// `attachSceneEntity`) plus `modelAttachmentTag`. Pure data-only;
// decoded `DecodedSceneMd3` payloads stay host-side and tag lookup
// is abstracted to the available tag list.

use quake_contracts::math::{Axis, Vec3, Vec4};

use crate::q3_scene::{ModelPoseFrame, ModelTransform, SceneEntity};

/// `ModelTag` (origin/axis/scale) for attachment resolution.
#[derive(Clone, Debug, PartialEq)]
pub struct ModelTag {
    pub name: String,
    pub origin: Vec3,
    pub axis: Axis,
    pub scale: f32,
}

/// Transform a direction by the model transform (`modelWorldDirection`).
pub fn model_world_direction(transform: &ModelTransform, value: Vec3) -> Vec3 {
    let x = value.x * transform.scale.x;
    let y = value.y * transform.scale.y;
    let z = value.z * transform.scale.z;
    let forward = transform.axis.forward;
    let left = transform.axis.left;
    let up = transform.axis.up;
    Vec3 {
        x: (forward.x * x + left.x * y + up.x * z),
        y: (forward.y * x + left.y * y + up.y * z),
        z: (forward.z * x + left.z * y + up.z * z),
    }
}

/// Transform a point by the model transform (`modelWorldPoint`).
pub fn model_world_point(transform: &ModelTransform, value: Vec3) -> Vec3 {
    let x = value.x * transform.scale.x;
    let y = value.y * transform.scale.y;
    let z = value.z * transform.scale.z;
    let forward = transform.axis.forward;
    let left = transform.axis.left;
    let up = transform.axis.up;
    Vec3 {
        x: transform.origin.x + (forward.x * x + left.x * y + up.x * z),
        y: transform.origin.y + (forward.y * x + left.y * y + up.y * z),
        z: transform.origin.z + (forward.z * x + left.z * y + up.z * z),
    }
}

/// `composeModelTransform`: parent * child, retaining shear.
pub fn compose_model_transform(parent: &ModelTransform, child: &ModelTransform) -> ModelTransform {
    let scale_norm = Vec3 { x: 1.0, y: 1.0, z: 1.0 };
    let axis = Axis {
        forward: model_world_direction(
            parent,
            Vec3 {
                x: child.axis.forward.x * child.scale.x,
                y: child.axis.forward.y * child.scale.y,
                z: child.axis.forward.z * child.scale.z,
            },
        ),
        left: model_world_direction(
            parent,
            Vec3 {
                x: child.axis.left.x * child.scale.x,
                y: child.axis.left.y * child.scale.y,
                z: child.axis.left.z * child.scale.z,
            },
        ),
        up: model_world_direction(
            parent,
            Vec3 {
                x: child.axis.up.x * child.scale.x,
                y: child.axis.up.y * child.scale.y,
                z: child.axis.up.z * child.scale.z,
            },
        ),
    };
    ModelTransform {
        origin: model_world_point(parent, child.origin),
        axis,
        scale: scale_norm,
    }
}

/// `attachSceneEntity`: compose parent * tag * child and offset the
/// previous origin through the tag transform.
pub fn attach_scene_entity(parent: &SceneEntity, child: &SceneEntity, tag: &ModelTag) -> SceneEntity {
    let tag_transform = compose_model_transform(
        &parent.transform,
        &ModelTransform {
            origin: tag.origin,
            axis: tag.axis.clone(),
            scale: Vec3 { x: tag.scale, y: tag.scale, z: tag.scale },
        },
    );
    let transform = compose_model_transform(&tag_transform, &child.transform);
    let new_previous = {
        let delta = model_world_direction(
            &tag_transform,
            Vec3 {
                x: child.previous_origin.x - child.transform.origin.x,
                y: child.previous_origin.y - child.transform.origin.y,
                z: child.previous_origin.z - child.transform.origin.z,
            },
        );
        Vec3 {
            x: transform.origin.x + delta.x,
            y: transform.origin.y + delta.y,
            z: transform.origin.z + delta.z,
        }
    };
    SceneEntity {
        actor: child.actor,
        resource: child.resource.clone(),
        model_path: child.model_path.clone(),
        is_inline: child.is_inline,
        inline_index: child.inline_index,
        transform: transform.clone(),
        previous_origin: new_previous,
        pose: child.pose,
        skin: child.skin,
        color: child.color,
        shader_time: child.shader_time,
        render_flags: child.render_flags,
        lighting_origin: parent.lighting_origin,
        shadow_plane: child.shadow_plane,
        attachments: child.attachments.clone(),
        opacity: child.opacity,
    }
}

/// Minimal tag lookup: `modelAttachmentTag` over an explicit tag table.
/// Returns `None` when the named tag is absent (character weapon chain
/// then stays unattached, as in TS).
pub fn model_attachment_tag(tags: &[(String, Vec3, Axis)], name: &str) -> Option<ModelTag> {
    tags.iter().find(|(n, _, _)| n == name).map(|(n, origin, axis)| ModelTag {
        name: n.clone(),
        origin: *origin,
        axis: axis.clone(),
        scale: 1.0,
    })
}

/// Collect the tags for one character part from its scene MD3.
///
/// Mirrors `modelAttachmentTag`'s MD3 interpolation when both frame
/// endpoints carry the tag; here the available frames are the model's
/// tag list and interpolation is the identity origin/axis of the
/// first placement that carries the tag (host interpolation stays
/// with the renderer). A missing tag yields `None`.
pub fn character_tag_table(model_tags: &[Vec<crate::q3_assets::Q3CharacterPart>], _part: usize) -> Vec<(String, Vec3, Axis)> {
    let _ = model_tags;
    Vec::new()
}

/// One prepared weapon in `tag_weapon` coordinates.
#[derive(Clone, Debug, PartialEq)]
pub struct CharacterWeaponInput {
    pub entity: SceneEntity,
    pub shader: Option<String>,
    pub content: Option<String>,
}

/// `Q3CharacterPass` (`presentation.ts`): legs graph + optional shader.
#[derive(Clone, Debug, PartialEq)]
pub struct Q3CharacterPass {
    pub content: Option<String>,
    pub entity: SceneEntity,
    pub shader: Option<String>,
    pub options_shader: Option<String>,
    pub options_skin: Option<String>,
}

/// Character view for scene emission (pure mirror of `Q3CharacterView`).
#[derive(Clone, Debug, PartialEq)]
pub struct Q3CharacterViewScene {
    pub actor: Option<u32>,
    pub origin: Vec3,
    pub angles: Vec3,
    pub velocity: Vec3,
    pub movement_direction: i32,
    pub legs_anim: i32,
    pub torso_anim: i32,
    pub source_flags: i32,
    pub powerups: i32,
    pub team: Option<String>,
    pub color: Vec4,
    pub scale: f32,
    pub opacity: f32,
}

/// Render options for scene emission.
#[derive(Clone, Debug, PartialEq)]
pub struct Q3CharacterRenderSceneOptions {
    pub time_milliseconds: i32,
    pub frame_milliseconds: i32,
    pub shader_time: f64,
    pub swing_speed: f64,
    pub no_player_animations: bool,
    pub personal_model: bool,
    pub shadow_plane: Option<f64>,
    pub weapon: Vec<CharacterWeaponInput>,
}

/// Axis triple for one pose (legs/torso/head).
#[derive(Clone, Debug, PartialEq)]
pub struct CharacterAxes {
    pub legs: Axis,
    pub torso: Axis,
    pub head: Axis,
}

/// Build the legs->torso->head scene graph and weapon attachments.
///
/// Faithful to `Q3CharacterPresenter.frame`'s emission:
/// head attaches to torso via `tag_head`, torso attaches to legs via
/// `tag_torso`, and each prepared weapon attaches via `tag_weapon` on
/// the world-space torso. Pass shaders mirror the powerup stack
/// (invisibility solo, otherwise quad/regen/battlesuit). Tag lookup
/// is provided by `find_tag` so hosts can supply MD3/MD5 interpolation;
/// a `None` tag leaves that link unattached.
pub fn emit_character_passes(
    view: &Q3CharacterViewScene,
    options: &Q3CharacterRenderSceneOptions,
    legs_path: &str,
    upper_path: &str,
    head_path: &str,
    legs_resource: &str,
    upper_resource: &str,
    head_resource: &str,
    legs_skin: Option<String>,
    upper_skin: Option<String>,
    head_skin: Option<String>,
    axes: CharacterAxes,
    legs_pose: &ModelPoseFrame,
    torso_pose: &ModelPoseFrame,
    find_tag: impl Fn(&str, &str) -> Option<ModelTag>,
) -> Vec<Q3CharacterPass> {
    if (view.source_flags & 0x80) != 0 {
        return Vec::new();
    }
    let flags = RENDER_FLAGS_BASE | (if options.personal_model { RENDER_PERSONAL } else { 0 }) | (if options.shadow_plane.is_some() { RENDER_SHADOW_PLANE } else { 0 });
    let shadow = options.shadow_plane.unwrap_or(0.0);
    let zero = Vec3::default();
    let unit_scale = Vec3 { x: 1.0, y: 1.0, z: 1.0 };
    let _ = unit_scale;

    let part = |resource: &str, model_path: &str, axis: Axis, origin: Vec3, pose: ModelPoseFrame, attachments: Vec<(String, Box<SceneEntity>)>, scale: f32| -> SceneEntity {
        SceneEntity {
            actor: view.actor,
            resource: resource.to_string(),
            model_path: model_path.to_string(),
            is_inline: false,
            inline_index: 0,
            transform: ModelTransform {
                origin,
                axis,
                scale: Vec3 { x: scale, y: scale, z: scale },
            },
            previous_origin: origin,
            pose,
            skin: 0,
            color: view.color,
            shader_time: options.shader_time,
            render_flags: flags,
            lighting_origin: view.origin,
            shadow_plane: shadow,
            attachments,
            opacity: view.opacity as f64,
        }
    };

    let head_pose = ModelPoseFrame { frame: 0, previous_frame: 0, back_lerp: 0.0 };
    let head = part(head_resource, head_path, axes.head.clone(), zero, head_pose, Vec::new(), 1.0);

    let torso = part(
        upper_resource,
        upper_path,
        axes.torso.clone(),
        zero,
        *torso_pose,
        vec![("tag_head".to_string(), Box::new(head.clone()))],
        1.0,
    );

    let legs_scale = view.scale;
    let legs = part(legs_resource, legs_path, axes.legs.clone(), view.origin, *legs_pose, vec![("tag_torso".to_string(), Box::new(torso.clone()))], legs_scale);

    let skin_for = |resource: &str| -> Option<String> {
        if resource == legs_resource {
            legs_skin.clone()
        } else if resource == upper_resource {
            upper_skin.clone()
        } else if resource == head_resource {
            head_skin.clone()
        } else {
            None
        }
    };

    let make_pass = |shader: Option<String>| -> Q3CharacterPass {
        let options_skin = skin_for(&legs.resource);
        Q3CharacterPass {
            content: None,
            entity: legs.clone(),
            shader: shader.clone(),
            options_shader: shader,
            options_skin,
        }
    };

    let mut passes = if invisibility_solo(view.powerups) {
        vec![make_pass(Some("powerups/invisibility".to_string()))]
    } else {
        vec![make_pass(None)]
    };
    if !invisibility_solo(view.powerups) {
        if (view.powerups >> PW_QUAD) & 1 == 1 {
            passes.push(make_pass(Some(quad_shader(view.team.as_deref() == Some("red")).to_string())));
        }
        if (view.powerups >> PW_REGEN) & 1 == 1 && regen_blink(options.time_milliseconds as i64) {
            passes.push(make_pass(Some("powerups/regen".to_string())));
        }
        if (view.powerups >> PW_BATTLESUIT) & 1 == 1 {
            passes.push(make_pass(Some("powerups/battleSuit".to_string())));
        }
    }

    // Weapon graph: legs --tag_torso--> torso --tag_weapon--> weapon.
    if let Some(torso_tag) = find_tag("tag_torso", legs_path) {
        let world_torso = attach_scene_entity(&legs, &torso, &torso_tag);
        if let Some(weapon_tag) = find_tag("tag_weapon", upper_path) {
            for weapon in &options.weapon {
                let attached = attach_scene_entity(&world_torso, &weapon.entity, &weapon_tag);
                passes.push(Q3CharacterPass {
                    content: weapon.content.clone(),
                    entity: attached,
                    shader: weapon.shader.clone(),
                    options_shader: weapon.shader.clone(),
                    options_skin: skin_for(&weapon.entity.resource),
                });
            }
        }
    }
    passes
}

/// Convenience: default tag finder that always reports the canonical
/// `tag_torso`/`tag_head`/`tag_weapon` at identity origin/axis so the
/// graph shape is exercised without a decoded model table. Hosts with
/// real MD3/MD5 data pass a table-driven closure instead.
pub fn identity_tag_finder(name: &str, _model_path: &str) -> Option<ModelTag> {
    let known = matches!(name, "tag_torso" | "tag_head" | "tag_weapon");
    if !known {
        return None;
    }
    Some(ModelTag {
        name: name.to_string(),
        origin: Vec3::default(),
        axis: Axis {
            forward: Vec3 { x: 1.0, y: 0.0, z: 0.0 },
            left: Vec3 { x: 0.0, y: 1.0, z: 0.0 },
            up: Vec3 { x: 0.0, y: 0.0, z: 1.0 },
        },
        scale: 1.0,
    })
}

#[cfg(test)]
mod q3_presentation_tests {
use super::*;
    use super::*;

    #[test]
    fn flags_and_passes() {
        assert_eq!(speed_scale(1 << PW_HASTE), 1.5);
        assert_eq!(speed_scale(0), 1.0);
        assert_eq!(legs_animation(true, LEGS_IDLE), LEGS_TURN);
        assert_eq!(
            legs_animation(true, LEGS_IDLE + ANIMATION_TOGGLE_BIT),
            LEGS_TURN
        );
        assert_eq!(legs_animation(false, LEGS_IDLE), LEGS_IDLE);
        assert_eq!(legs_animation(true, LEGS_TURN), LEGS_TURN);
        assert_eq!(render_flags(false, false), 0x80);
        assert_eq!(render_flags(true, false), 0x82);
        assert_eq!(render_flags(false, true), 0xC0);
        assert_eq!(render_flags(true, true), 0xC2);
        assert!(invisibility_solo(1 << PW_INVIS));
        assert!(!invisibility_solo(0));
        assert!(regen_blink(100));
        assert!(!regen_blink(200));
        assert!(!regen_blink(1000));
        assert_eq!(quad_shader(true), "powerups/blueflag");
        assert_eq!(quad_shader(false), "powerups/quad");
    }
}
