// NEEDS-LIB-REGISTRATION: add `pub mod app_presentation_live;` to crates/quake-app/src/lib.rs (orchestrator-owned; this task must not edit lib.rs).
// SPDX-License-Identifier: GPL-2.0-or-later
//! Live presentation orchestration.
//!
//! Port of the live legs of `ApplicationWorldScene`
//! (`presentation-scene.ts` `prepare`/`view`/`supplemental`/
//! `modelOperations`), `WorldSeatPresentation` (`presentation.ts`
//! `prepare`/`frame`/`effectFrame`) and the `SourceFinale` draw gating
//! (`finale.ts`, over `app_frontend_finale`).
//!
//! The headless kernels live in `app_presentation_host` (light styles,
//! seat viewport, camera composition, scene admission and operation
//! ordering) and the pure view kernels in `weapon_view` / `q1_view_rect`;
//! this module owns the sequencing over them: per-frame prepare
//! classification (beams, flares, grapple cables, brush/inline routing,
//! Q1 spin, Q2 model fallback, component bodies and posed materials),
//! Q3 character-presenter and held-weapon resolution, the style tables,
//! the model-operation / shadow / view assembly, the `SourceFinale`
//! state machine and reveal layout, the Q3-client / source prepare
//! branches and the finale-gated draw order. Pixel emission, model
//! loading and file I/O stay host-bound behind the seams below.

use std::collections::{HashMap, HashSet};

use quake_content::q3_presentation::{
    Q3CharacterPresenter, Q3CharacterRenderOptions, Q3CharacterView,
};
use quake_contracts::held_weapon::HeldWeaponDeclaration;

use crate::app_presentation_host::{
    model_group_key, order_effect_operations, ApplicationWorldSceneHost, SceneAdmissionOp,
};
use crate::scores;

/// Native render flag that drops the world model (`nativeView`
/// `renderFlags & 2` in `presentation.ts`).
pub const RENDER_FLAG_NO_WORLD_MODEL: i64 = 2;
/// Native render flag that forces infrared (`renderFlags & 4`).
pub const RENDER_FLAG_INFRARED: i64 = 4;
/// Clip kind that reveals personal (own-body) models (`portal` in
/// `modelOperations`).
pub const CLIP_PORTAL: &str = "portal";
/// Flare fallback path (`misc/flare.tga` in `presentation-scene.ts`).
pub const FLARE_FALLBACK_PATH: &str = "misc/flare.tga";
/// Q2 player-model fallback (`players/male/tris.md2` in
/// `presentation-scene.ts` when another player's model is absent).
pub const Q2_FALLBACK_MODEL_PATH: &str = "players/male/tris.md2";
/// Q2 player-model fallback skin (`players/male/grunt.pcx`).
pub const Q2_FALLBACK_SKIN_PATH: &str = "players/male/grunt.pcx";
/// Attachment tag held weapons attach to (`tag_weapon` in
/// `presentation-scene.ts`).
pub const TAG_WEAPON: &str = "tag_weapon";
/// Default field of view when no client overrides it
/// (`fieldOfView = 90` in `prepare`).
pub const DEFAULT_FIELD_OF_VIEW: f64 = 90.0;
/// `cg_drawGun` value when the cvar is absent (`?? 1` in
/// `presentation.ts`).
pub const CG_DRAW_GUN_DEFAULT: i64 = 1;
/// `cg_fov` value when the cvar is absent (`?? 90`).
pub const CG_FOV_DEFAULT: i64 = 90;
/// Clear color with the world model suppressed (`0.3` grey in
/// `frame`).
pub const NO_WORLD_MODEL_CLEAR: [f64; 4] = [0.3, 0.3, 0.3, 1.0];
/// Clear color with the world model drawn (opaque black).
pub const WORLD_MODEL_CLEAR: [f64; 4] = [0.0, 0.0, 0.0, 1.0];
/// Q3 dynamic-light budget per frame (`q3Lights.slice(0, 32)` in
/// `effectFrame`).
pub const Q3_LIGHT_BUDGET: usize = 32;
/// Q1 MDL spin flag (`modelFlags & 8` in `prepare`).
pub const Q1_SPIN_FLAG: i64 = 8;
/// Grapple pull distance (`> 64` pulls in `prepare`).
pub const CABLE_PULL_DISTANCE: f64 = 64.0;
/// Grapple segment ceiling (`count > 65536` throws in `prepare`).
pub const CABLE_SEGMENT_LIMIT: f64 = 65536.0;
/// Light-style table size (`Array.from({ length: 256 })` in `styles`).
pub const STYLE_TABLE_LEN: usize = 256;
/// Absent-style fallback (`style(index, 12)` in `styles`/`frame`).
pub const STYLE_ABSENT: u32 = 12;
/// Q1 style scale (`style * 22`, absent `256`, in `styles`).
pub const Q1_STYLE_SCALE: u32 = 22;
/// Q1 style value with no style at all (`256` in `styles`).
pub const Q1_STYLE_MISSING: u32 = 256;
/// Finale banner picture (`gfx/finale.lmp` in `finale.ts`).
pub const FINALE_PICTURE_PATH: &str = "gfx/finale.lmp";
/// Finale transparent palette index (`{ kind: "index", index: 255 }`).
pub const FINALE_TRANSPARENT_INDEX: u32 = 255;
/// Finale line cap (`sourceLine.slice(0, 40)` in `draw`).
pub const FINALE_LINE_CHARS: usize = 40;
/// Finale banner top (`16 * scale` in `draw`).
pub const FINALE_BANNER_Y: f64 = 16.0;
/// Perspective far plane (`perspectiveProjection(..., 16384)`).
pub const PROJECTION_FAR: f64 = 16384.0;
/// Default viewsize (`viewSize()?.size ?? 100` in `frame`).
pub const DEFAULT_VIEWSIZE: f64 = 100.0;
/// Weapon-HUD viewsize ceiling (`< 120` in `frame`).
pub const WEAPON_HUD_VIEWSIZE: f64 = 120.0;

// ---------------------------------------------------------------------------
// Live rows: the orchestration inputs.
// ---------------------------------------------------------------------------

/// One live actor identity (`ActorId` slot + generation in TS; the
/// contracts `ActorId` is opaque so the orchestration carries the
/// comparable pair).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct LiveActor {
    /// Actor slot.
    pub slot: u32,
    /// Actor generation.
    pub generation: u32,
}

impl LiveActor {
    /// Equality (`actor.equals` in TS).
    pub fn equals(&self, other: &LiveActor) -> bool {
        self.slot == other.slot && self.generation == other.generation
    }
}

/// One shader beam (`shaderBeam` in `simulation/types.ts`).
#[derive(Clone, Debug, PartialEq)]
pub struct ShaderBeamInput {
    /// Material path (`beam.path`).
    pub path: String,
    /// Beam end (`beam.end`).
    pub end: [f64; 3],
    /// Beam width (`beam.width`).
    pub width: f64,
}

/// One flare (`SceneFlare` in `contracts/flare.ts`, load seam only;
/// fade/scale/color stay with `prepareFlare` on the host).
#[derive(Clone, Debug, PartialEq)]
pub struct FlareInput {
    /// Requested image (`flare.image`).
    pub image: String,
    /// Whether the requested texture loaded
    /// (`textures.load(image) !== null`).
    pub texture_present: bool,
    /// Whether the fallback texture loaded on retry.
    pub fallback_present: bool,
}

/// One Q3 grapple cable (`q3GrappleCable` in `simulation/types.ts`).
#[derive(Clone, Debug, PartialEq)]
pub struct GrappleCableInput {
    /// Cable owner.
    pub owner: LiveActor,
    /// Owner origin.
    pub owner_origin: [f64; 3],
    /// Owner angles.
    pub owner_angles: [f64; 3],
    /// Owner view height.
    pub view_height: f64,
    /// Offhand grapple.
    pub offhand: bool,
    /// Cable attached.
    pub attached: bool,
    /// Flight model path.
    pub flight: String,
    /// Pull model path.
    pub pull: String,
    /// Hold model path.
    pub hold: String,
    /// Segment length.
    pub segment_length: f64,
}

/// One model attachment (`modelAttachments` entry plus its resolved
/// tag/resource seam).
#[derive(Clone, Debug, PartialEq)]
pub struct ModelAttachmentInput {
    /// Attachment model path.
    pub path: String,
    /// Attachment tag.
    pub tag: String,
    /// Whether the parent carries the tag
    /// (`modelAttachmentTag(entity, tag) !== null` in `appendBody`).
    pub tag_present: bool,
    /// Child resource id (character-part resolution; empty = unknown).
    pub resource_id: String,
}

/// One scene presentation row (`SimulationPresentation` in
/// `simulation/types.ts`, the fields the scene prepare branches on).
#[derive(Clone, Debug, PartialEq)]
pub struct ScenePresentationRow {
    /// Inline held-weapon declaration (`heldWeapon`).
    pub held_weapon: Option<HeldWeaponDeclaration>,
    /// Native held-weapon carrier (`nativeHeldWeapon: true`).
    pub native_held_weapon: bool,
    /// Shader-beam entity (`shaderBeam`).
    pub shader_beam: Option<ShaderBeamInput>,
    /// Flare entity (`flare`).
    pub flare: Option<FlareInput>,
    /// Grapple cable (`q3GrappleCable`).
    pub grapple_cable: Option<GrappleCableInput>,
    /// Model attachments (`modelAttachments`).
    pub model_attachments: Vec<ModelAttachmentInput>,
    /// Owned by the source client (`renderOwner: "source-client"`).
    pub render_owner_source_client: bool,
    /// Loaded model flags (`q1-mdl` flags or its md5 replacement's).
    pub model_flags: i64,
    /// Model load failure (`assets.model` threw).
    pub model_error: Option<String>,
    /// Q2 fallback load failure (second `assets.model` threw).
    pub fallback_error: Option<String>,
    /// Brush model (`asset.model.kind === "brush-model"`).
    pub is_brush: bool,
    /// Brush scene is the world (`brushScene === assets.world`).
    pub brush_in_world: bool,
    /// Detached brush scene prepared (`brushScene !== null`).
    pub brush_scene_present: bool,
    /// Detached brush scene is Q1 (`brush.scene.map.kind` in `view`).
    pub brush_scene_q1: bool,
    /// Selected-weapon frame produced an entity (`held !== null`).
    pub q3_frame_present: bool,
    /// Host-resolved held pass count (`passes.length` seams).
    pub held_pass_count: usize,
    /// Native attachment resolved (`nativeWeapons.attachment`).
    pub native_attachment_present: bool,
    /// Entity resource id (posed key / part resolution).
    pub resource_id: String,
    /// Custom skin shader (`skinPath ?? null` in `options`).
    pub skin_path: Option<String>,
    /// Eye point the view weapon was authored against (`viewOrigin`).
    pub view_origin: Option<[f64; 3]>,
    /// Eye angles the view weapon was authored against
    /// (`viewAngles`; presence carries a `viewAxis`).
    pub view_angles: Option<[f64; 3]>,
    /// Previous origin (`previousOrigin ?? origin`).
    pub previous_origin: Option<[f64; 3]>,
    /// Scene actor.
    pub actor: LiveActor,
    /// Content identity.
    pub content: String,
    /// Model path.
    pub path: String,
    /// Game family (`q1`/`q2`/`q3`).
    pub family: String,
    /// Animation frame.
    pub frame: i64,
    /// Previous animation frame.
    pub old_frame: i64,
    /// Back-lerp factor.
    pub back_lerp: f64,
    /// Skin index.
    pub skin: i64,
    /// Model render flags.
    pub render_flags: i64,
    /// Origin.
    pub origin: [f64; 3],
    /// Angles.
    pub angles: [f64; 3],
    /// Uniform scale.
    pub scale: f64,
    /// Alpha (`None` = opaque).
    pub alpha: Option<f64>,
    /// Visibility.
    pub visible: bool,
    /// First-person view weapon.
    pub view_weapon: bool,
    /// Cgame weapon (`q3Weapon`).
    pub q3_weapon: bool,
}

impl ScenePresentationRow {
    /// Opacity (`alpha ?? 1` in TS).
    pub fn opacity(&self) -> f64 {
        self.alpha.unwrap_or(1.0)
    }
}

/// One character to present (`Q3CharacterView` in TS plus its actor).
#[derive(Clone, Debug, PartialEq)]
pub struct CharacterInput {
    /// Character actor.
    pub actor: LiveActor,
    /// Character view fed to the presenter.
    pub view: Q3CharacterView,
    /// Opacity (`None` = opaque).
    pub opacity: Option<f64>,
}

/// One QVM source pass (`QvmHeldWeapon.passes` entry in TS).
#[derive(Clone, Debug, PartialEq)]
pub struct HeldSourcePass {
    /// Custom shader (`shader: string | null`).
    pub shader: Option<String>,
    /// Shader color in 0..255 (`color`).
    pub color: [f64; 4],
    /// Shader time in seconds (`shaderTime`).
    pub shader_time: f64,
}

/// One QVM held weapon to attach (`QvmHeldWeapon` in TS).
#[derive(Clone, Debug, PartialEq)]
pub struct HeldWeaponInput {
    /// Parent (torso) actor.
    pub parent_actor: LiveActor,
    /// Parent content (shader content of the first pass).
    pub content: String,
    /// Source passes expanding the first weapon pass (`passes`).
    pub passes: Vec<HeldSourcePass>,
    /// Host-resolved weapon pass count (`passes.length` seam).
    pub resolved_passes: usize,
    /// Whether the torso carries the `tag_weapon` attachment
    /// (`modelAttachmentTag(parent, "tag_weapon") !== null`).
    pub weapon_tag_present: bool,
    /// Parent origin/lighting origin (weapon frame seam).
    pub parent_origin: [f64; 3],
}

/// One component-body material (`BodyMaterial` in
/// `component-bodies.ts`).
#[derive(Clone, Debug, PartialEq)]
pub struct BodyMaterialInput {
    /// Custom shader name (`customShader?.name ?? null`).
    pub custom_shader: Option<String>,
    /// Custom skin surfaces, pre-serialized for the material key
    /// (`customSkin?.surfaces`; only keyed when no shader is set).
    pub custom_skin: Option<String>,
    /// Shader color in 0..255 (`shaderRGBA`).
    pub shader_rgba: [f64; 4],
    /// Shader tex-coord gen (`shaderTexCoord`).
    pub shader_tex_coord: [f64; 2],
    /// Shader time (`shaderTime`).
    pub shader_time: f64,
    /// Render flags (`renderFlags`).
    pub render_flags: i64,
    /// Lighting origin (`lightingOrigin`).
    pub lighting_origin: [f64; 3],
    /// Shadow plane (`shadowPlane`).
    pub shadow_plane: f64,
    /// Non-normalized axes (`nonNormalizedAxes`).
    pub non_normalized_axes: bool,
}

/// One component-body part (`ComponentBody.parts` entry).
#[derive(Clone, Debug, PartialEq)]
pub struct BodyPartInput {
    /// Body part (`lower`/`upper`/`head`/`body`).
    pub part: String,
    /// Base geometry stays visible (`base`).
    pub base: bool,
    /// Material passes (`passes`).
    pub passes: Vec<BodyMaterialInput>,
}

/// One component body (`ComponentBody` in `component-bodies.ts`;
/// `owner` identity stays with the seat effect binding).
#[derive(Clone, Debug, PartialEq)]
pub struct ComponentBodyInput {
    /// Body actor.
    pub actor: LiveActor,
    /// Shader content (`content`).
    pub content: String,
    /// Body time in milliseconds (`time`).
    pub time_ms: i64,
    /// Body parts (`parts`).
    pub parts: Vec<BodyPartInput>,
}

/// Character part resource ids (`characterAssets.lower/upper/head`
/// in `appendBody`).
#[derive(Clone, Debug, PartialEq)]
pub struct CharacterPartIds {
    /// Lower resource id.
    pub lower: String,
    /// Upper resource id.
    pub upper: String,
    /// Head resource id.
    pub head: String,
}

/// One primary component body (`PreparedPrimaryBody` in TS).
#[derive(Clone, Debug, PartialEq)]
pub struct PrimaryBodyInput {
    /// Body actor.
    pub actor: LiveActor,
    /// Body part (`lower`/`upper`/`head`/`body`).
    pub part: String,
    /// Base pass (visibility-gated by component bodies).
    pub base: bool,
    /// Base pass content.
    pub content: String,
    /// Shader content (`shaderContent`).
    pub shader_content: Option<String>,
    /// Body time in milliseconds (`time`).
    pub time_ms: i64,
    /// Entity resource id (posed key).
    pub resource_id: String,
    /// Entity origin.
    pub origin: [f64; 3],
    /// Entity opacity (`None` = opaque).
    pub opacity: Option<f64>,
}

// ---------------------------------------------------------------------------
// Pure sequencing kernels.
// ---------------------------------------------------------------------------

/// Character-presenter key (`${slot}:${generation}` in
/// `presentation-scene.ts`).
pub fn character_presenter_key(actor: &LiveActor) -> String {
    format!("{}:{}", actor.slot, actor.generation)
}

/// Selected-weapon presenter key
/// (`${content}/${slot}/${generation}` in `presentation-scene.ts`).
pub fn weapon_presenter_key(content: &str, actor: &LiveActor) -> String {
    format!("{content}/{}/{}", actor.slot, actor.generation)
}

/// Milliseconds for the presenter clock
/// (`Math.trunc(this.preparedTime * 1000)`).
pub fn time_milliseconds(prepared_seconds: f64) -> i64 {
    (prepared_seconds * 1000.0).trunc() as i64
}

/// Frame delta for presenters (`max(0, trunc(time*1000) - trunc(prev*1000))`).
pub fn frame_milliseconds(prepared_seconds: f64, previous_seconds: f64) -> i64 {
    (time_milliseconds(prepared_seconds) - time_milliseconds(previous_seconds)).max(0)
}

/// Whether the viewer sees their own body (`personalModel` in the
/// character frame; own-actor pass flag in `append`).
pub fn personal_model(viewer: &Option<LiveActor>, actor: &LiveActor) -> bool {
    viewer.is_some_and(|viewer| viewer.equals(actor))
}

/// Viewer for one frame (`nativeView !== null || chase === null ?
/// actor : null` in `presentation.ts` `frame`). `None` only in chase
/// mode.
pub fn frame_viewer(native_view: bool, chase: bool, actor: &LiveActor) -> Option<LiveActor> {
    if native_view || !chase {
        Some(*actor)
    } else {
        None
    }
}

/// Whether the world model is suppressed (`native renderFlags & 2`).
pub fn no_world_model(native_render_flags: Option<i64>) -> bool {
    native_render_flags.is_some_and(|flags| flags & RENDER_FLAG_NO_WORLD_MODEL != 0)
}

/// Infrared mode (`native renderFlags & 4`, else the player's
/// infrared state).
pub fn infrared(native_render_flags: Option<i64>, player_infrared: bool) -> bool {
    match native_render_flags {
        Some(flags) => flags & RENDER_FLAG_INFRARED != 0,
        None => player_infrared,
    }
}

/// View-weapon draw gate (`drawWeapon` in `presentation.ts`:
/// `componentWeaponVisible() && (sharedEquipmentViewVisible ??
/// cg_drawGun != 0)`). `cg_draw_gun` defaults to 1 when the cvar is
/// absent.
pub fn draw_weapon_visible(
    component_visible: bool,
    shared_equipment_visible: Option<bool>,
    cg_draw_gun: Option<i64>,
) -> bool {
    component_visible
        && shared_equipment_visible
            .unwrap_or_else(|| cg_draw_gun.unwrap_or(CG_DRAW_GUN_DEFAULT) != 0)
}

/// Third-person scene viewer (`nativeView === null && cg_thirdPerson
/// != 0` in `presentation.ts`).
pub fn third_person(native_view: bool, cg_third_person: i64) -> bool {
    !native_view && cg_third_person != 0
}

/// Pose-override gate for Q3 supplemental rows (`viewWeapon ? null :
/// q3Client.bodyPose(actor)` in `presentation.ts`).
pub fn supplemental_pose_override(is_view_weapon: bool, has_pose: bool) -> bool {
    !is_view_weapon && has_pose
}

/// Clear color for the world pass (`noWorldModel` in `frame`).
pub fn clear_color(no_world_model: bool) -> [f64; 4] {
    if no_world_model {
        NO_WORLD_MODEL_CLEAR
    } else {
        WORLD_MODEL_CLEAR
    }
}

/// Whether the source view order is used (`q3Client === null` in
/// `frame`).
pub fn source_view_order_active(q3_client: bool) -> bool {
    !q3_client
}

/// Fog inclusion (`q1Fog.active` in `frame`).
pub fn fog_active(q1_fog_active: bool) -> bool {
    q1_fog_active
}

/// Q3 light budget (`q3Lights.slice(0, 32)` in `effectFrame`).
pub fn cap_q3_lights<T: Clone>(lights: Vec<T>) -> Vec<T> {
    lights.into_iter().take(Q3_LIGHT_BUDGET).collect()
}

/// Whether a view-model pass renders under the clip (`viewModel &&
/// clip === "portal"` skips in `modelOperations`).
pub fn view_model_clipped(view_model: bool, clip_kind: &str) -> bool {
    view_model && clip_kind == CLIP_PORTAL
}

/// Whether a personal pass renders under the clip (`personal &&
/// clip !== "portal"` skips).
pub fn personal_clipped(personal: bool, clip_kind: &str) -> bool {
    personal && clip_kind != CLIP_PORTAL
}

/// Opacity grouping for one object (`modelOperations`: opacity 1
/// direct, 0 skipped, otherwise one translucent `object-opacity`
/// operation).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum OpacityPlan {
    /// Draw directly.
    Direct,
    /// Skip entirely.
    Skipped,
    /// One translucent object-opacity operation.
    Translucent(f64),
}

/// Opacity plan for one submission object.
pub fn opacity_plan(opacity: f64) -> OpacityPlan {
    if opacity == 1.0 {
        OpacityPlan::Direct
    } else if opacity == 0.0 {
        OpacityPlan::Skipped
    } else {
        OpacityPlan::Translucent(opacity)
    }
}

/// Q2 player fallback gate (`source.family !== "q2"` rethrows;
/// `players/` except the default model falls back to
/// `players/male`).
pub fn q2_player_fallback(family: &str, path: &str) -> bool {
    family == "q2" && path.starts_with("players/") && path != Q2_FALLBACK_MODEL_PATH
}

/// Flare texture resolution (`flare` branch in `prepare`): the
/// requested image, else one retry on `misc/flare.tga` (never when
/// already requested), else no flare at all.
pub fn flare_resolved_image(
    image: &str,
    texture_present: bool,
    fallback_present: bool,
) -> Option<String> {
    if texture_present {
        Some(image.to_string())
    } else if image != FLARE_FALLBACK_PATH && fallback_present {
        Some(FLARE_FALLBACK_PATH.to_string())
    } else {
        None
    }
}

/// Flare texture fallback (`misc/flare.tga` in `prepare`).
pub fn flare_image_path(texture_present: bool, image: &str) -> String {
    flare_resolved_image(image, texture_present, true).unwrap_or_else(|| image.to_string())
}

/// View-weapon origin (`weaponViewOrigin` in `weapon-view.ts`): Q1
/// view weapons rise two units (V_CalcRefdef viewsize calibration).
pub fn weapon_view_origin(view_weapon: bool, family: &str, origin: [f64; 3]) -> [f64; 3] {
    if view_weapon && family == "q1" {
        [origin[0], origin[1], origin[2] + 2.0]
    } else {
        origin
    }
}

/// Model-load outcome (`assets.model` try/catch in `prepare`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModelLoadPlan {
    /// The requested model loaded.
    Loaded,
    /// Non-Q2 failure propagates (`throw error`).
    Rethrow,
    /// Q2 failure outside the player fallback: warn once and skip.
    SkipWarn,
    /// Q2 player fallback loaded (`players/male/tris.md2`).
    FallbackLoaded,
    /// Q2 player fallback also failed: warn once and skip.
    FallbackSkipWarn,
}

/// Classify one model load (`R_RegisterModel` fallback in `prepare`:
/// Q1 rethrows, Q2 skips, Q2 players fall back to `players/male`).
pub fn q2_model_load_plan(
    family: &str,
    path: &str,
    model_error: bool,
    fallback_error: bool,
) -> ModelLoadPlan {
    if !model_error {
        return ModelLoadPlan::Loaded;
    }
    if family != "q2" {
        return ModelLoadPlan::Rethrow;
    }
    if !q2_player_fallback(family, path) {
        return ModelLoadPlan::SkipWarn;
    }
    if fallback_error {
        ModelLoadPlan::FallbackSkipWarn
    } else {
        ModelLoadPlan::FallbackLoaded
    }
}

/// Skip warning (`skipModel`/`warnOnce` in `prepare`).
pub fn skip_model_warning(content: &str, path: &str, error: &str) -> (String, String) {
    (
        format!("model:{content}/{path}"),
        format!("Model {path} cannot be drawn: {error}\n"),
    )
}

/// Q2 player-model source test (`options.player` in `prepare`).
pub fn is_q2_player_model(family: &str, path: &str) -> bool {
    family == "q2" && path.starts_with("players/")
}

/// Q1 MDL spin yaw (`(modelFlags & 8)` in `prepare`, `Math.fround`
/// over `100 * preparedTime` and the 65536 cycle).
pub fn q1_spin_yaw(prepared_seconds: f64) -> f64 {
    let steps = (((100.0 * prepared_seconds) as f32 as f64 * (65536.0 / 360.0)).trunc() as i64
        & 0xFFFF) as f64;
    (steps * (360.0 / 65536.0)) as f32 as f64
}

/// Spin-applied angles (`family === "q1" && (modelFlags & 8)` yaw
/// replacement in `prepare`; other axes pass through).
pub fn spun_angles(
    family: &str,
    model_flags: i64,
    angles: [f64; 3],
    prepared_seconds: f64,
) -> [f64; 3] {
    if family == "q1" && model_flags & Q1_SPIN_FLAG != 0 {
        [angles[0], q1_spin_yaw(prepared_seconds), angles[2]]
    } else {
        angles
    }
}

/// Brush alternate animation (`family === "q1" && frame !== 0` for
/// inline models; `scene.map.kind === "q1-bsp" && frame !== 0` for
/// detached brushes in `modelOperations`).
pub fn brush_alternate_animation(is_q1: bool, frame: i64) -> bool {
    is_q1 && frame != 0
}

/// Brush entity alpha byte (`w: alpha * 255` in `prepare`).
pub fn brush_alpha_byte(alpha: f64) -> f64 {
    alpha * 255.0
}

/// Brush shadow casting (`castsShadow: alpha === 1` in `prepare`).
pub fn brush_casts_shadow(alpha: f64) -> bool {
    alpha == 1.0
}

/// Detached-brush scene gate (`brushScene === null` throws).
pub fn require_brush_scene(path: &str, in_world: bool, scene_present: bool) -> Result<(), String> {
    if in_world || scene_present {
        Ok(())
    } else {
        Err(format!("Brush model {path} has no prepared scene"))
    }
}

/// Grapple-cable start (`ownerOrigin + z, offhand right offset` in
/// `prepare`).
pub fn cable_start(
    owner_origin: [f64; 3],
    owner_angles: [f64; 3],
    view_height: f64,
    offhand: bool,
    local: bool,
) -> [f64; 3] {
    let right = q3_angle_right(owner_angles);
    let forward_offset = if local && offhand { 3.0 } else { 0.0 };
    let start = if offhand {
        add(
            add(owner_origin, [0.0, 0.0, 26.0]),
            scale(right, if local { -10.0 } else { -6.0 }),
        )
    } else {
        add(
            owner_origin,
            [0.0, 0.0, if local { view_height } else { 0.0 }],
        )
    };
    if forward_offset == 0.0 {
        start
    } else {
        let forward = q3_angle_forward(owner_angles);
        add(start, scale(forward, forward_offset))
    }
}

/// Grapple-cable path selection (`> 64` units pulls).
pub fn cable_path(attached: bool, distance: f64, flight: &str, pull: &str, hold: &str) -> String {
    if !attached {
        flight.to_string()
    } else if distance > CABLE_PULL_DISTANCE {
        pull.to_string()
    } else {
        hold.to_string()
    }
}

/// Grapple-cable segment count (`floor(distance / segmentLength)`,
/// with the model-segment ceiling error). Emission is inclusive:
/// `count + 1` segments (`index <= count` in `prepare`).
pub fn cable_segment_count(distance: f64, segment_length: f64) -> Result<u64, String> {
    let count = (distance / segment_length).floor();
    if count > CABLE_SEGMENT_LIMIT {
        return Err("Source grapple cable exceeds the model segment limit".to_string());
    }
    Ok(count as u64)
}

/// Vector difference (`sub3`).
pub fn sub3(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

/// Vector length (`length3`).
pub fn length3(a: [f64; 3]) -> f64 {
    (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt()
}

/// Unit vector or zero (`normalize3OrZero`).
pub fn normalize3_or_zero(a: [f64; 3]) -> [f64; 3] {
    let length = length3(a);
    if length == 0.0 {
        [0.0, 0.0, 0.0]
    } else {
        [a[0] / length, a[1] / length, a[2] / length]
    }
}

/// Distance between two points (`length3(sub3(a, b))`).
pub fn distance3(a: [f64; 3], b: [f64; 3]) -> f64 {
    length3(sub3(a, b))
}

/// Grapple-cable segment origins (`prepare` cable emission: from
/// `cableStart` back toward the hook origin in `segmentLength`
/// steps, `sub3(cableStart, direction * (index + 1) * segmentLength)`
/// for `index <= count`). The segment axis
/// (`anglesToAxis(vectorToAngles(direction))`) stays host-bound.
pub fn cable_segment_origins(
    hook_origin: [f64; 3],
    start: [f64; 3],
    segment_length: f64,
) -> Result<Vec<[f64; 3]>, String> {
    let delta = sub3(start, hook_origin);
    let count = cable_segment_count(length3(delta), segment_length)?;
    let direction = normalize3_or_zero(delta);
    let mut origins = Vec::with_capacity(count as usize + 1);
    for index in 0..=count {
        origins.push(sub3(
            start,
            scale(direction, (index as f64 + 1.0) * segment_length),
        ));
    }
    Ok(origins)
}

/// Style closure (`(index, absent) => scene.style` in `frame`) at
/// prepared time `prepared_seconds`.
pub fn scene_style(
    scene: &ApplicationWorldSceneHost,
    index: u32,
    prepared_seconds: f64,
    absent: u32,
) -> u32 {
    scene.style(index, prepared_seconds, absent)
}

fn add(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn scale(a: [f64; 3], s: f64) -> [f64; 3] {
    [a[0] * s, a[1] * s, a[2] * s]
}

fn fround(value: f64) -> f64 {
    value as f32 as f64
}

/// QVM angle vectors (`qvmAngleVectors`/`angleVectorsRule(..., "vm")`
/// in `core/math.ts`: `Math.fround` at every step, roll included).
/// The `right` vector follows the Q3 convention (negated in axes).
fn angle_vectors(angles: [f64; 3]) -> ([f64; 3], [f64; 3], [f64; 3]) {
    let vm_radians = fround(std::f64::consts::PI * 2.0 / 360.0);
    let yaw = fround(fround(angles[1]) * vm_radians);
    let pitch = fround(fround(angles[0]) * vm_radians);
    let roll = fround(fround(angles[2]) * vm_radians);
    let (sy, cy) = (fround(yaw.sin()), fround(yaw.cos()));
    let (sp, cp) = (fround(pitch.sin()), fround(pitch.cos()));
    let (sr, cr) = (fround(roll.sin()), fround(roll.cos()));
    let forward = [fround(cp * cy), fround(cp * sy), fround(-sp)];
    let right = [
        fround(fround(fround(-sr * sp) * cy) + fround(-cr * -sy)),
        fround(fround(fround(-sr * sp) * sy) + fround(-cr * cy)),
        fround(-sr * cp),
    ];
    let up = [
        fround(fround(fround(cr * sp) * cy) + fround(-sr * -sy)),
        fround(fround(fround(cr * sp) * sy) + fround(-sr * cy)),
        fround(cr * cp),
    ];
    (forward, right, up)
}

fn q3_angle_forward(angles: [f64; 3]) -> [f64; 3] {
    angle_vectors(angles).0
}

fn q3_angle_right(angles: [f64; 3]) -> [f64; 3] {
    angle_vectors(angles).1
}

// ---------------------------------------------------------------------------
// Held-weapon declarations and presenter choice.
// ---------------------------------------------------------------------------

/// Declaration file seam (`ForeignHeldWeapons` in `held-weapon.ts`:
/// the host reads `{path}.held.json` for the content).
pub trait HeldWeaponDeclHost {
    /// Look up the file declaration for `(content, path)`.
    fn declaration(
        &mut self,
        content: &str,
        path: &str,
    ) -> Result<Option<HeldWeaponDeclaration>, String>;
}

/// Declaration cache with the inline/empty short-circuits
/// (`ForeignHeldWeapons.declaration` in `held-weapon.ts`).
#[derive(Clone, Debug, Default)]
pub struct ForeignDeclarationCache {
    /// Resolved declarations by `content/path`.
    cache: HashMap<String, Option<HeldWeaponDeclaration>>,
}

impl ForeignDeclarationCache {
    /// Open an empty cache.
    pub fn new() -> Self {
        Self::default()
    }

    /// Resolve the declaration for one row: an inline `heldWeapon`
    /// wins and an empty path has none (`source.heldWeapon !==
    /// undefined || source.path === ""` in TS).
    pub fn declaration<H: HeldWeaponDeclHost>(
        &mut self,
        host: &mut H,
        row: &ScenePresentationRow,
    ) -> Result<Option<HeldWeaponDeclaration>, String> {
        if row.held_weapon.is_some() || row.path.is_empty() {
            return Ok(row.held_weapon.clone());
        }
        let key = format!("{}/{}", row.content, row.path);
        if let Some(cached) = self.cache.get(&key) {
            return Ok(cached.clone());
        }
        let declaration = host.declaration(&row.content, &row.path)?;
        self.cache.insert(key, declaration.clone());
        Ok(declaration)
    }
}

/// Whether the declaration suppresses the weapon
/// (`declaration?.kind === "none"` skips in `prepare`).
pub fn declaration_suppresses(declaration: &Option<HeldWeaponDeclaration>) -> bool {
    declaration
        .as_ref()
        .is_some_and(|declaration| declaration.is_none())
}

/// Selected-vs-foreign choice (`equipped.q3Weapon !== undefined &&
/// declaration === undefined` selects the Q3 presenter).
pub fn use_selected_weapon(
    has_q3_weapon: bool,
    declaration: &Option<HeldWeaponDeclaration>,
) -> bool {
    has_q3_weapon && declaration.is_none()
}

/// Error when a held weapon yields no passes
/// (`passes.length === 0` throws in `prepare`).
pub fn require_held_passes(path: &str, count: usize) -> Result<(), String> {
    if count == 0 {
        Err(format!("Selected weapon {path} has no source held model"))
    } else {
        Ok(())
    }
}

/// Attachment failure for QVM held weapons
/// (`modelAttachmentTag(parent, "tag_weapon") === null` throws).
pub fn require_weapon_tag(tag_present: bool) -> Result<(), String> {
    if tag_present {
        Ok(())
    } else {
        Err("Original source torso has no weapon attachment".to_string())
    }
}

/// Held-model validity (`referenceFrame >= frames.length` and
/// brush-model rejection in `ForeignHeldWeapons.frame`).
pub fn require_held_model(
    reference_frame: i64,
    frame_count: i64,
    is_brush: bool,
) -> Result<(), String> {
    if is_brush || reference_frame >= frame_count {
        Err("Held model reference frame is outside its source animation".to_string())
    } else {
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// Component bodies (`component-bodies.ts` + `appendBody`/`retain` and
// the posed-material expansion in `presentation-scene.ts`).
// ---------------------------------------------------------------------------

/// Whether a source part feeds a posed part (`part === "body" ||
/// source.part === "body" || source.part === part`, shared by
/// `bodyMaterials` and `bodyBaseVisible`).
pub fn body_part_matches(part: &str, source_part: &str) -> bool {
    part == "body" || source_part == "body" || source_part == part
}

/// Material identity key (`materialKey` in `component-bodies.ts`:
/// an explicit shader replaces skin lookup, so the skin is keyed
/// only when no shader is set). Internal dedup identity only.
pub fn body_material_key(material: &BodyMaterialInput) -> String {
    let c = material.shader_rgba;
    let uv = material.shader_tex_coord;
    let light = material.lighting_origin;
    let skin = if material.custom_shader.is_none() {
        material.custom_skin.as_deref().unwrap_or("null")
    } else {
        "null"
    };
    format!(
        "[{:?},{},{},{},{},{},{},{},{},{},{},{},{},{},{}]",
        material.custom_shader,
        c[0],
        c[1],
        c[2],
        c[3],
        uv[0],
        uv[1],
        material.shader_time,
        material.render_flags,
        light[0],
        light[1],
        light[2],
        material.shadow_plane,
        material.non_normalized_axes,
        skin,
    )
}

/// Materials for one posed part (`bodyMaterials` in TS: equal
/// passes from distinct source parts collapse by per-part ordinal;
/// repetitions inside one helper remain).
pub fn body_materials<'a>(body: &'a ComponentBodyInput, part: &str) -> Vec<&'a BodyMaterialInput> {
    let mut result = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    for source in &body.parts {
        if !body_part_matches(part, &source.part) {
            continue;
        }
        let mut occurrences: HashMap<String, u64> = HashMap::new();
        for pass in &source.passes {
            let key = body_material_key(pass);
            let ordinal = occurrences.get(&key).copied().unwrap_or(0);
            occurrences.insert(key.clone(), ordinal + 1);
            if seen.insert(format!("{key}/{ordinal}")) {
                result.push(pass);
            }
        }
    }
    result
}

/// Base visibility (`bodyBaseVisible` in TS: every body of the
/// actor must have parts, and every matching part must keep its
/// base; no bodies at all is visible).
pub fn body_base_visible(bodies: &[ComponentBodyInput], actor: &LiveActor, part: &str) -> bool {
    bodies
        .iter()
        .filter(|body| body.actor.equals(actor))
        .all(|body| {
            !body.parts.is_empty()
                && body
                    .parts
                    .iter()
                    .filter(|source| body_part_matches(part, &source.part))
                    .all(|source| source.base)
        })
}

/// Whether component bodies affect an actor (`affected` in
/// `prepare`: any body, plus the host `body_actors` seam).
pub fn body_affected(bodies: &[ComponentBodyInput], seam: &[LiveActor], actor: &LiveActor) -> bool {
    seam.iter().any(|known| known.equals(actor))
        || bodies.iter().any(|body| body.actor.equals(actor))
}

/// Posed retention key (`retain` in `prepare`:
/// `${slot}/${generation}/${part}/${resource.id}`; first wins).
pub fn posed_key(actor: &LiveActor, part: &str, resource_id: &str) -> String {
    format!("{}/{}/{part}/{resource_id}", actor.slot, actor.generation)
}

/// Body part for a resource (`appendBody` part resolution against
/// the character assets; anything else is the whole `body`).
pub fn body_part_for_resource(ids: Option<&CharacterPartIds>, resource_id: &str) -> &'static str {
    match ids {
        Some(ids) if resource_id == ids.lower => "lower",
        Some(ids) if resource_id == ids.upper => "upper",
        Some(ids) if resource_id == ids.head => "head",
        _ => "body",
    }
}

/// Whether a resource is a character part (recursive `appendBody`
/// for attachment children owned by the character assets).
pub fn is_character_part(ids: Option<&CharacterPartIds>, resource_id: &str) -> bool {
    ids.is_some_and(|ids| {
        resource_id == ids.lower || resource_id == ids.upper || resource_id == ids.head
    })
}

/// Material pass color (`shaderRGBA` bytes to unit color in the
/// posed expansion and the held-weapon first-pass expansion).
pub fn shader_color_unit(rgba: [f64; 4]) -> [f64; 4] {
    [
        rgba[0] / 255.0,
        rgba[1] / 255.0,
        rgba[2] / 255.0,
        rgba[3] / 255.0,
    ]
}

// ---------------------------------------------------------------------------
// World-scene live state (`ApplicationWorldScene` in
// `presentation-scene.ts`, over the `app_presentation_host` kernels).
// ---------------------------------------------------------------------------

/// One ordered scene submission (`append` in `prepare` +
/// `modelOperations` in `view`).
#[derive(Clone, Debug, PartialEq)]
pub struct SceneSubmission {
    /// Model-group key (`${content}/${shaderContent}`).
    pub group_key: String,
    /// Content identity.
    pub content: String,
    /// Shader content (`shaderContent ?? content` in `append`).
    pub shader_content: Option<String>,
    /// Model path.
    pub path: String,
    /// Route (`model`/`cable`/`selected-weapon`/`held-weapon`/
    /// `character`/`primary-body`/`body-material`/`attachment`).
    pub kind: &'static str,
    /// Own-actor personal pass (portal/mirror only).
    pub personal: bool,
    /// View-model pass (own camera only).
    pub view_model: bool,
    /// Object opacity.
    pub opacity: f64,
    /// Opacity plan.
    pub opacity_plan: OpacityPlan,
    /// Presentation object (`PresentationObject` identity; passes
    /// sharing an id emit as one translucent object).
    pub object_id: u64,
    /// Transform origin (`weaponViewOrigin(source)` for rows).
    pub origin: [f64; 3],
    /// Transform angles (Q1 spin applied).
    pub angles: [f64; 3],
    /// Previous origin (`previousOrigin ?? origin`).
    pub previous_origin: [f64; 3],
    /// Entity color (unit; white unless a material recolors).
    pub color: [f64; 4],
    /// Custom shader (`options.customShader`; `None` = null).
    pub custom_shader: Option<String>,
    /// Pass time in milliseconds (`pass.time` when present).
    pub time_ms: Option<i64>,
    /// Shader time in seconds (held/body material passes).
    pub shader_time_seconds: Option<f64>,
    /// Anchored view axis present (`pass.viewAxis`).
    pub view_axis: bool,
    /// Resolver produced an entity (`pass.resolve(...) !== null`).
    pub resolved: bool,
    /// Model attachments carried by the pass (`entity.attachments`).
    pub attachments: Vec<ModelAttachmentInput>,
}

impl SceneSubmission {
    /// One submission with identity-color defaults (`append`).
    #[allow(clippy::too_many_arguments)]
    pub fn basic(
        group_key: String,
        content: String,
        path: String,
        kind: &'static str,
        personal: bool,
        view_model: bool,
        opacity: f64,
        object_id: u64,
        origin: [f64; 3],
        angles: [f64; 3],
    ) -> Self {
        Self {
            group_key,
            content,
            shader_content: None,
            path,
            kind,
            personal,
            view_model,
            opacity,
            opacity_plan: opacity_plan(opacity),
            object_id,
            origin,
            angles,
            previous_origin: origin,
            color: [1.0, 1.0, 1.0, 1.0],
            custom_shader: None,
            time_ms: None,
            shader_time_seconds: None,
            view_axis: false,
            resolved: true,
            attachments: Vec::new(),
        }
    }
}

/// One prepared flare (`this.flares` in `prepare`; drawn after the
/// ordered model passes in `modelOperations`).
#[derive(Clone, Debug, PartialEq)]
pub struct FlarePlan {
    /// Resolved image path (fallback applied).
    pub image_path: String,
    /// Flare origin (`source.origin`).
    pub origin: [f64; 3],
    /// Owning content.
    pub content: String,
}

/// One prepared shader beam (`this.shaderBeams` in `prepare`).
#[derive(Clone, Debug, PartialEq)]
pub struct BeamPlan {
    /// Registered material path (`beam.path`).
    pub path: String,
    /// Beam origin (`source.origin`).
    pub origin: [f64; 3],
    /// Beam end (`beam.end`).
    pub end: [f64; 3],
    /// Core width (`beam.width`; rail rings stay host-bound).
    pub width: f64,
    /// Owning content.
    pub content: String,
}

/// One inline brush model (`inlineModels` in `prepare`).
#[derive(Clone, Debug, PartialEq)]
pub struct InlineModelPlan {
    /// Owning content.
    pub content: String,
    /// Model path.
    pub path: String,
    /// Source family (alternate-animation test).
    pub family: String,
    /// Animation frame (`source.frame`).
    pub frame: i64,
    /// Alternate animation (`q1 && frame !== 0`).
    pub alternate_animation: bool,
    /// Entity alpha byte (`alpha * 255`).
    pub alpha_byte: f64,
    /// Shadow casting (`alpha === 1`).
    pub casts_shadow: bool,
    /// Transform origin (`weaponViewOrigin`).
    pub origin: [f64; 3],
    /// Transform angles (spin applied).
    pub angles: [f64; 3],
    /// Uniform scale.
    pub scale: f64,
}

/// One detached brush model (`brushModels` in `prepare`; emitted
/// before every model operation in `modelOperations`).
#[derive(Clone, Debug, PartialEq)]
pub struct BrushModelPlan {
    /// Owning content.
    pub content: String,
    /// Model path.
    pub path: String,
    /// Animation frame.
    pub frame: i64,
    /// Entity alpha.
    pub alpha: f64,
    /// Brush scene is Q1 (alternate-animation test in `view`).
    pub scene_q1: bool,
    /// Transform origin (`weaponViewOrigin`).
    pub origin: [f64; 3],
    /// Transform angles (spin applied).
    pub angles: [f64; 3],
    /// Uniform scale.
    pub scale: f64,
}

/// Frame plan for one character (`presenter.frame` in `prepare`).
#[derive(Clone, Debug, PartialEq)]
pub struct CharacterFramePlan {
    /// Presenter key.
    pub key: String,
    /// Presenter clock (ms).
    pub time_milliseconds: i64,
    /// Frame delta (ms).
    pub frame_milliseconds: i64,
    /// Personal model flag.
    pub personal_model: bool,
    /// Weapon passes to present.
    pub weapon_passes: usize,
    /// Total pass count (`presenter.frame` output).
    pub total_passes: usize,
}

/// Scene prepare request (`ApplicationWorldScene.prepare`).
#[derive(Clone, Debug, Default)]
pub struct ScenePrepareRequest {
    /// Scene viewer (chase/third-person yield `None`).
    pub viewer: Option<LiveActor>,
    /// Prepared time in seconds.
    pub prepared_seconds: f64,
    /// Scene rows in order.
    pub rows: Vec<ScenePresentationRow>,
    /// Characters to present.
    pub characters: Vec<CharacterInput>,
    /// QVM held weapons to attach.
    pub held_weapons: Vec<HeldWeaponInput>,
    /// Primary component bodies.
    pub primary_bodies: Vec<PrimaryBodyInput>,
    /// Whether character assets are present (`characterAssets !==
    /// null` gates the character loop).
    pub character_assets_present: bool,
    /// View-weapon visibility (`viewWeaponVisible`).
    pub view_weapon_visible: bool,
    /// Actors covered by component bodies (`affected`).
    pub body_actors: Vec<LiveActor>,
    /// Component bodies (`bodies` in `prepare`).
    pub component_bodies: Vec<ComponentBodyInput>,
    /// Character part resource ids (`characterAssets` parts).
    pub character_part_ids: Option<CharacterPartIds>,
    /// Fallback content for pass content without an override
    /// (`recipe.character.appearance.content` in TS).
    pub character_appearance_content: Option<String>,
}

/// Result of one scene prepare.
#[derive(Clone, Debug, Default)]
pub struct ScenePreparePlan {
    /// Ordered submissions (`this.ordered`).
    pub submissions: Vec<SceneSubmission>,
    /// Prepared flares (`this.flares`).
    pub flares: Vec<FlarePlan>,
    /// Prepared shader beams (`this.shaderBeams`).
    pub beams: Vec<BeamPlan>,
    /// Inline brush models (`this.inlineModels`).
    pub inline_models: Vec<InlineModelPlan>,
    /// Detached brush models (`this.brushModels`).
    pub brush_models: Vec<BrushModelPlan>,
    /// Character frames ready to present.
    pub characters: Vec<CharacterFramePlan>,
    /// Presenters pruned this prepare.
    pub pruned: usize,
    /// Model warnings (`skipModel`/`warnOnce` messages in TS).
    pub warnings: Vec<String>,
    /// Selected-weapon presenter keys in use.
    pub weapon_keys: Vec<String>,
}

/// One retained posed body (`posed` map in `prepare`, first wins).
struct PosedEntry {
    /// Retention key (`posed_key`).
    key: String,
    /// Posed actor.
    actor: LiveActor,
    /// Posed part.
    part: String,
    /// Posed content.
    content: String,
    /// Model path (diagnostic seam for the posed entity).
    path: String,
    /// Posed origin.
    origin: [f64; 3],
    /// Posed angles.
    angles: [f64; 3],
    /// Posed opacity.
    opacity: f64,
}

/// Retain one posed body (`retain`: `if (!posed.has(key))`).
fn retain_posed(posed: &mut Vec<PosedEntry>, entry: PosedEntry) {
    if !posed.iter().any(|known| known.key == entry.key) {
        posed.push(entry);
    }
}

/// Live world-scene state: style tables, presenter registries and the
/// per-prepare ordered submissions. Model-group rendering
/// (`SceneModelRenderer`) stays host-bound; this module owns which
/// submissions exist and in which order.
/// One Q2 light-style entry (`q2Styles` in `styles`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Q2StyleValue {
    /// Grey rgb (`v = style / 12` on every channel).
    pub rgb: [f64; 3],
    /// White level (`v * 3`).
    pub white: f64,
}

/// Style tables (`styles()` in `presentation-scene.ts`).
#[derive(Clone, Debug, PartialEq)]
pub struct SceneStyles {
    /// Q1 table (`style * 22`, or `256` with no style).
    pub q1_styles: Vec<u32>,
    /// Q2 table (`style / 12` grey, `* 3` white).
    pub q2_styles: Vec<Q2StyleValue>,
}

/// Q1 style-table value (`styles`: a present style scales, an
/// absent one is the flat `256`).
pub fn q1_style_table_value(present: bool, style: u32) -> u32 {
    if present {
        style * Q1_STYLE_SCALE
    } else {
        Q1_STYLE_MISSING
    }
}

/// Q2 style-table value (`styles`: `v = style / 12`).
pub fn q2_style_table_value(style: u32) -> Q2StyleValue {
    let v = style as f64 / 12.0;
    Q2StyleValue {
        rgb: [v, v, v],
        white: v * 3.0,
    }
}

/// Style-table cache key (`styles`: values step at 10 Hz, so the
/// tables change only on a new step or a new pattern).
pub fn styles_cache_key(prepared_seconds: f64, version: u64) -> String {
    format!("{}:{version}", (prepared_seconds * 10.0).trunc() as i64)
}

pub struct WorldSceneLive {
    /// Light-style host.
    scene: ApplicationWorldSceneHost,
    /// Prepared time (seconds).
    prepared_seconds: f64,
    /// Previous prepared time (seconds).
    previous_seconds: f64,
    /// Prepare counter (drives the pruning cadence).
    prepares: u64,
    /// Last-used prepare per tagged presenter key (`w:`/`c:`).
    last_used: Vec<(String, u64)>,
    /// Character presenters by `slot:generation`.
    characters: Vec<(String, Q3CharacterPresenter)>,
    /// Selected-weapon presenter keys by `content/slot/generation`.
    weapon_keys: Vec<String>,
    /// Next presentation-object id (reset every prepare).
    next_object: u64,
    /// Ordered submissions of the last prepare (`this.ordered`).
    ordered: Vec<SceneSubmission>,
    /// Flares of the last prepare (`this.flares`).
    flares: Vec<FlarePlan>,
    /// Shader beams of the last prepare (`this.shaderBeams`).
    beams: Vec<BeamPlan>,
    /// Inline models of the last prepare (`this.inlineModels`).
    inline_models: Vec<InlineModelPlan>,
    /// Brush models of the last prepare (`this.brushModels`).
    brush_models: Vec<BrushModelPlan>,
    /// Cached style tables (`this.stylesCache`).
    styles_cache: Option<(String, SceneStyles)>,
}

impl Default for WorldSceneLive {
    fn default() -> Self {
        Self {
            scene: ApplicationWorldSceneHost::new(),
            prepared_seconds: 0.0,
            previous_seconds: 0.0,
            prepares: 0,
            last_used: Vec::new(),
            characters: Vec::new(),
            weapon_keys: Vec::new(),
            next_object: 1,
            ordered: Vec::new(),
            flares: Vec::new(),
            beams: Vec::new(),
            inline_models: Vec::new(),
            brush_models: Vec::new(),
            styles_cache: None,
        }
    }
}

impl WorldSceneLive {
    /// Open an empty scene.
    pub fn new() -> Self {
        Self::default()
    }

    /// Light-style host.
    pub fn scene(&self) -> &ApplicationWorldSceneHost {
        &self.scene
    }

    /// Prepared time in seconds.
    pub fn prepared_seconds(&self) -> f64 {
        self.prepared_seconds
    }

    /// Previous prepared time in seconds.
    pub fn previous_seconds(&self) -> f64 {
        self.previous_seconds
    }

    /// Admit one light-style event (`ApplicationWorldScene.receive`).
    pub fn receive_light_style(
        &mut self,
        index: u32,
        pattern: impl Into<String>,
        owner: Option<String>,
    ) {
        self.scene.receive_light_style(index, pattern, owner);
    }

    /// Retire one owner's styles (`presentation-owner` retired).
    pub fn retire_owner(&mut self, owner: &str) {
        self.scene.retire_owner(owner);
    }

    /// Light-style value (`scene.style(index, absent)` in `frame`).
    pub fn style(&self, index: u32, absent: u32) -> u32 {
        self.scene.style(index, self.prepared_seconds, absent)
    }

    /// Style generation (`lightStylesVersion`).
    pub fn styles_version(&self) -> u64 {
        self.scene.version()
    }

    /// Style tables (`ApplicationWorldScene.styles`): rebuilt only
    /// on a new 10 Hz step or a new pattern version.
    pub fn styles(&mut self) -> SceneStyles {
        let key = styles_cache_key(self.prepared_seconds, self.scene.version());
        if let Some((cached, value)) = &self.styles_cache {
            if *cached == key {
                return value.clone();
            }
        }
        let mut q1_styles = Vec::with_capacity(STYLE_TABLE_LEN);
        let mut q2_styles = Vec::with_capacity(STYLE_TABLE_LEN);
        for index in 0..STYLE_TABLE_LEN as u32 {
            let present = self.scene.styles().iter().any(|style| style.index == index);
            let style = self.scene.style(index, self.prepared_seconds, STYLE_ABSENT);
            q1_styles.push(q1_style_table_value(present, style));
            q2_styles.push(q2_style_table_value(style));
        }
        let value = SceneStyles {
            q1_styles,
            q2_styles,
        };
        self.styles_cache = Some((key, value.clone()));
        value
    }

    /// Ordered submissions of the last prepare (`this.ordered`).
    pub fn ordered(&self) -> &[SceneSubmission] {
        &self.ordered
    }

    /// Flares of the last prepare.
    pub fn flares(&self) -> &[FlarePlan] {
        &self.flares
    }

    /// Shader beams of the last prepare.
    pub fn beams(&self) -> &[BeamPlan] {
        &self.beams
    }

    /// Inline models of the last prepare.
    pub fn inline_models(&self) -> &[InlineModelPlan] {
        &self.inline_models
    }

    /// Brush models of the last prepare.
    pub fn brush_models(&self) -> &[BrushModelPlan] {
        &self.brush_models
    }

    /// Allocate one presentation-object id (`PresentationObject`).
    fn fresh_object(&mut self) -> u64 {
        let object = self.next_object;
        self.next_object += 1;
        object
    }

    /// Close the scene (`ApplicationWorldScene.close`: ordered,
    /// objects, groups, presenters and beams clear; flares, styles
    /// and brush lists survive in TS and so do here).
    pub fn close(&mut self) {
        self.ordered.clear();
        self.characters.clear();
        self.weapon_keys.clear();
        self.last_used.clear();
        self.beams.clear();
    }

    /// Mark one presenter key used at the current prepare
    /// (`usedWeapon`/`usedCharacter` in TS).
    pub fn mark_used(&mut self, tagged: String) {
        match self
            .last_used
            .iter_mut()
            .find(|(known, _)| *known == tagged)
        {
            Some((_, last)) => *last = self.prepares,
            None => self.last_used.push((tagged, self.prepares)),
        }
    }

    /// Prune presenters unused for more than 256 prepares
    /// (`pruneUnused` in TS). Returns the pruned presenter keys.
    fn prune_unused(&mut self) -> Vec<String> {
        self.prepares += 1;
        if self.prepares & 0xFF != 0 {
            return Vec::new();
        }
        let mut pruned = Vec::new();
        self.last_used.retain(|(tagged, last)| {
            if presenter_kept(*last, self.prepares) {
                true
            } else {
                pruned.push(tagged.clone());
                false
            }
        });
        for key in &pruned {
            if let Some(rest) = key.strip_prefix("w:") {
                self.weapon_keys.retain(|known| known != rest);
            } else if let Some(rest) = key.strip_prefix("c:") {
                self.characters.retain(|(known, _)| known != rest);
            }
        }
        pruned
    }

    /// Get-or-create one character presenter, resetting on first
    /// sight (`new Q3CharacterPresenter + reset` in `prepare`).
    fn character_presenter(
        &mut self,
        key: &str,
        view: &Q3CharacterView,
    ) -> &mut Q3CharacterPresenter {
        let index = match self.characters.iter().position(|(known, _)| known == key) {
            Some(index) => index,
            None => {
                let mut presenter = Q3CharacterPresenter::new();
                presenter.reset(view, time_milliseconds(self.prepared_seconds) as i32);
                self.characters.push((key.to_string(), presenter));
                self.characters.len() - 1
            }
        };
        self.mark_used(format!("c:{key}"));
        &mut self.characters[index].1
    }

    /// Get-or-create one selected-weapon presenter key.
    fn weapon_key(&mut self, content: &str, actor: &LiveActor) -> String {
        let key = weapon_presenter_key(content, actor);
        if !self.weapon_keys.contains(&key) {
            self.weapon_keys.push(key.clone());
        }
        self.mark_used(format!("w:{key}"));
        key
    }

    /// Run one scene prepare (`ApplicationWorldScene.prepare`):
    /// prune, rotate the clock, classify every row into ordered
    /// submissions, then present characters, held weapons, primary
    /// bodies and the posed-material expansion. Group pass lists,
    /// objects, flares and beams reset every prepare; the closing
    /// renderer preload loop stays host-bound.
    pub fn prepare<H: HeldWeaponDeclHost>(
        &mut self,
        declarations: &mut ForeignDeclarationCache,
        decl_host: &mut H,
        request: ScenePrepareRequest,
    ) -> Result<ScenePreparePlan, String> {
        let pruned = self.prune_unused();
        self.previous_seconds = self.prepared_seconds;
        self.prepared_seconds = request.prepared_seconds;
        self.next_object = 1;
        let mut plan = ScenePreparePlan {
            pruned: pruned.len(),
            ..ScenePreparePlan::default()
        };
        let mut posed: Vec<PosedEntry> = Vec::new();

        for row in &request.rows {
            self.classify_row(
                declarations,
                decl_host,
                row,
                &request,
                &mut plan,
                &mut posed,
            )?;
        }
        if request.character_assets_present {
            self.present_characters(declarations, decl_host, &request, &mut plan)?;
        }
        self.present_held_weapons(declarations, decl_host, &request, &mut plan)?;
        for body in &request.primary_bodies {
            retain_posed(
                &mut posed,
                PosedEntry {
                    key: posed_key(&body.actor, &body.part, &body.resource_id),
                    actor: body.actor,
                    part: body.part.clone(),
                    content: body.content.clone(),
                    path: body.resource_id.clone(),
                    origin: body.origin,
                    angles: [0.0, 0.0, 0.0],
                    opacity: body.opacity.unwrap_or(1.0),
                },
            );
            if !body.base || body_base_visible(&request.component_bodies, &body.actor, &body.part) {
                let object = self.fresh_object();
                let mut submission = SceneSubmission::basic(
                    model_group_key(&body.content, body.shader_content.as_deref()),
                    body.content.clone(),
                    body.resource_id.clone(),
                    "primary-body",
                    personal_model(&request.viewer, &body.actor),
                    false,
                    body.opacity.unwrap_or(1.0),
                    object,
                    body.origin,
                    [0.0, 0.0, 0.0],
                );
                submission.shader_content = body.shader_content.clone();
                submission.time_ms = Some(body.time_ms);
                plan.submissions.push(submission);
            }
        }
        for model in &posed {
            for body in &request.component_bodies {
                if !body.actor.equals(&model.actor) {
                    continue;
                }
                for material in body_materials(body, &model.part) {
                    let object = self.fresh_object();
                    let mut submission = SceneSubmission::basic(
                        model_group_key(&model.content, Some(&body.content)),
                        model.content.clone(),
                        model.path.clone(),
                        "body-material",
                        personal_model(&request.viewer, &model.actor),
                        false,
                        model.opacity,
                        object,
                        model.origin,
                        model.angles,
                    );
                    submission.shader_content = Some(body.content.clone());
                    submission.color = shader_color_unit(material.shader_rgba);
                    submission.custom_shader = material.custom_shader.clone();
                    submission.shader_time_seconds = Some(material.shader_time);
                    submission.time_ms = Some(body.time_ms);
                    plan.submissions.push(submission);
                }
            }
        }
        self.ordered = plan.submissions.clone();
        self.flares = plan.flares.clone();
        self.beams = plan.beams.clone();
        self.inline_models = plan.inline_models.clone();
        self.brush_models = plan.brush_models.clone();
        plan.weapon_keys = self.weapon_keys.clone();
        Ok(plan)
    }

    /// Classify one row into zero or more submissions (the row
    /// loop in `prepare`, in source order).
    #[allow(clippy::too_many_arguments)]
    fn classify_row<H: HeldWeaponDeclHost>(
        &mut self,
        declarations: &mut ForeignDeclarationCache,
        decl_host: &mut H,
        row: &ScenePresentationRow,
        request: &ScenePrepareRequest,
        plan: &mut ScenePreparePlan,
        posed: &mut Vec<PosedEntry>,
    ) -> Result<(), String> {
        let viewer = &request.viewer;
        let is_viewer_actor = viewer.is_some_and(|viewer| viewer.equals(&row.actor));
        if !row.visible || (row.view_weapon && !request.view_weapon_visible && is_viewer_actor) {
            return Ok(());
        }
        if let Some(beam) = &row.shader_beam {
            plan.beams.push(BeamPlan {
                path: beam.path.clone(),
                origin: row.origin,
                end: beam.end,
                width: beam.width,
                content: row.content.clone(),
            });
            return Ok(());
        }
        if let Some(flare) = &row.flare {
            if let Some(image_path) =
                flare_resolved_image(&flare.image, flare.texture_present, flare.fallback_present)
            {
                plan.flares.push(FlarePlan {
                    image_path,
                    origin: row.origin,
                    content: row.content.clone(),
                });
            }
            return Ok(());
        }
        if row.path.is_empty() {
            return Ok(());
        }
        // Other seats' view weapons are never drawn. The viewer's own body is
        // retained as a personal pass and filtered per view in modelOperations
        // so portal/mirror child views can show it (native RF_THIRD_PERSON).
        if row.view_weapon && !is_viewer_actor {
            return Ok(());
        }
        if !row.view_weapon
            && request
                .characters
                .iter()
                .any(|character| character.actor.equals(&row.actor))
        {
            return Ok(());
        }
        let mut path = row.path.clone();
        let mut skin_path = row.skin_path.clone();
        let mut cable_origin: Option<[f64; 3]> = None;
        if let Some(cable) = &row.grapple_cable {
            let local = viewer.is_some_and(|viewer| viewer.equals(&cable.owner));
            let start = cable_start(
                cable.owner_origin,
                cable.owner_angles,
                cable.view_height,
                cable.offhand,
                local,
            );
            path = cable_path(
                cable.attached,
                distance3(row.origin, start),
                &cable.flight,
                &cable.pull,
                &cable.hold,
            );
            cable_origin = Some(start);
        }
        if row.q3_weapon {
            let _ = self.weapon_key(&row.content, &row.actor);
            if row.q3_frame_present {
                let angles = self.row_angles(row);
                let submission =
                    self.row_submission(request, row, &path, "selected-weapon", true, angles);
                plan.submissions.push(submission);
            }
            return Ok(());
        }
        match q2_model_load_plan(
            &row.family,
            &path,
            row.model_error.is_some(),
            row.fallback_error.is_some(),
        ) {
            ModelLoadPlan::Loaded => {}
            ModelLoadPlan::Rethrow => {
                return Err(row.model_error.clone().unwrap_or_default());
            }
            ModelLoadPlan::SkipWarn => {
                let (_, message) = skip_model_warning(
                    &row.content,
                    &path,
                    row.model_error.as_deref().unwrap_or_default(),
                );
                plan.warnings.push(message);
                return Ok(());
            }
            ModelLoadPlan::FallbackLoaded => {
                path = Q2_FALLBACK_MODEL_PATH.to_string();
                skin_path = Some(Q2_FALLBACK_SKIN_PATH.to_string());
            }
            ModelLoadPlan::FallbackSkipWarn => {
                let (_, message) = skip_model_warning(
                    &row.content,
                    Q2_FALLBACK_MODEL_PATH,
                    row.fallback_error.as_deref().unwrap_or_default(),
                );
                plan.warnings.push(message);
                return Ok(());
            }
        }
        let angles = self.row_angles(row);
        let origin = weapon_view_origin(row.view_weapon, &row.family, row.origin);
        if row.is_brush {
            require_brush_scene(&path, row.brush_in_world, row.brush_scene_present)?;
            let alpha = row.opacity();
            if row.brush_in_world {
                plan.inline_models.push(InlineModelPlan {
                    content: row.content.clone(),
                    path: path.clone(),
                    family: row.family.clone(),
                    frame: row.frame,
                    alternate_animation: brush_alternate_animation(row.family == "q1", row.frame),
                    alpha_byte: brush_alpha_byte(alpha),
                    casts_shadow: brush_casts_shadow(alpha),
                    origin,
                    angles,
                    scale: row.scale,
                });
            } else {
                plan.brush_models.push(BrushModelPlan {
                    content: row.content.clone(),
                    path: path.clone(),
                    frame: row.frame,
                    alpha,
                    scene_q1: row.brush_scene_q1,
                    origin,
                    angles,
                    scale: row.scale,
                });
            }
            return Ok(());
        }
        if let (Some(cable), Some(start)) = (&row.grapple_cable, cable_origin) {
            for segment_origin in cable_segment_origins(row.origin, start, cable.segment_length)? {
                let mut submission =
                    self.row_submission(request, row, &path, "cable", false, angles);
                submission.origin = segment_origin;
                submission.custom_shader = skin_path.clone();
                plan.submissions.push(submission);
            }
            return Ok(());
        }
        if row.native_held_weapon {
            self.classify_native_held(declarations, decl_host, row, request, plan)?;
            return Ok(());
        }
        if row.view_weapon {
            let mut submission = self.row_submission(request, row, &path, "model", true, angles);
            submission.view_axis = true;
            submission.custom_shader = skin_path;
            plan.submissions.push(submission);
        } else {
            self.append_body_row(request, row, &path, skin_path, angles, true, plan, posed);
        }
        Ok(())
    }

    /// Spin-applied row angles (`angles` in `prepare`).
    fn row_angles(&self, row: &ScenePresentationRow) -> [f64; 3] {
        spun_angles(
            &row.family,
            row.model_flags,
            row.angles,
            self.prepared_seconds,
        )
    }

    /// Append one world row (`appendBody(..., true)` in TS):
    /// unaffected actors append plainly; affected actors retain a
    /// posed body, gate the base pass, and expand attachments
    /// (missing tags skip; character parts stay posed).
    #[allow(clippy::too_many_arguments)]
    fn append_body_row(
        &mut self,
        request: &ScenePrepareRequest,
        row: &ScenePresentationRow,
        path: &str,
        skin_path: Option<String>,
        angles: [f64; 3],
        base: bool,
        plan: &mut ScenePreparePlan,
        posed: &mut Vec<PosedEntry>,
    ) {
        if !body_affected(&request.component_bodies, &request.body_actors, &row.actor) {
            let mut submission = self.row_submission(request, row, path, "model", false, angles);
            submission.custom_shader = skin_path;
            plan.submissions.push(submission);
            return;
        }
        let part = body_part_for_resource(request.character_part_ids.as_ref(), &row.resource_id);
        retain_posed(
            posed,
            PosedEntry {
                key: posed_key(&row.actor, part, &row.resource_id),
                actor: row.actor,
                part: part.to_string(),
                content: row.content.clone(),
                path: path.to_string(),
                origin: weapon_view_origin(row.view_weapon, &row.family, row.origin),
                angles,
                opacity: row.opacity(),
            },
        );
        if !base || body_base_visible(&request.component_bodies, &row.actor, part) {
            let mut submission = self.row_submission(request, row, path, "model", false, angles);
            submission.attachments.clear();
            submission.custom_shader = skin_path.clone();
            plan.submissions.push(submission);
        }
        for attachment in &row.model_attachments {
            if !attachment.tag_present {
                continue;
            }
            let child_part =
                is_character_part(request.character_part_ids.as_ref(), &attachment.resource_id);
            if child_part {
                let child = body_part_for_resource(
                    request.character_part_ids.as_ref(),
                    &attachment.resource_id,
                );
                retain_posed(
                    posed,
                    PosedEntry {
                        key: posed_key(&row.actor, child, &attachment.resource_id),
                        actor: row.actor,
                        part: child.to_string(),
                        content: row.content.clone(),
                        path: attachment.path.clone(),
                        origin: row.origin,
                        angles,
                        opacity: row.opacity(),
                    },
                );
                if !base || body_base_visible(&request.component_bodies, &row.actor, child) {
                    let mut submission = self.row_submission(
                        request,
                        row,
                        &attachment.path,
                        "attachment",
                        false,
                        angles,
                    );
                    submission.attachments.clear();
                    plan.submissions.push(submission);
                }
            } else {
                let submission = self.row_submission(
                    request,
                    row,
                    &attachment.path,
                    "attachment",
                    false,
                    angles,
                );
                plan.submissions.push(submission);
            }
        }
    }

    /// Native held-carrier classification (`nativeHeldWeapon`).
    fn classify_native_held<H: HeldWeaponDeclHost>(
        &mut self,
        declarations: &mut ForeignDeclarationCache,
        decl_host: &mut H,
        row: &ScenePresentationRow,
        request: &ScenePrepareRequest,
        plan: &mut ScenePreparePlan,
    ) -> Result<(), String> {
        let equipped = request
            .rows
            .iter()
            .find(|candidate| candidate.view_weapon && candidate.actor.equals(&row.actor));
        let Some(equipped) = equipped else {
            return Ok(());
        };
        if equipped.path.is_empty() && equipped.held_weapon.is_none() {
            return Ok(());
        }
        let declaration = declarations.declaration(decl_host, equipped)?;
        if declaration_suppresses(&declaration) {
            return Ok(());
        }
        // A carrier model with no attachment definition holds no
        // weapon (`attachment(...) === null` skips, not a fault).
        if !row.native_attachment_present {
            return Ok(());
        }
        if use_selected_weapon(equipped.q3_weapon, &declaration) {
            let _ = self.weapon_key(&equipped.content, &equipped.actor);
        }
        require_held_passes(&equipped.path, equipped.held_pass_count)?;
        let object = self.fresh_object();
        let angles = self.row_angles(row);
        for _ in 0..equipped.held_pass_count {
            let mut submission = self.row_submission(
                request,
                equipped,
                &equipped.path,
                "held-weapon",
                false,
                angles,
            );
            submission.object_id = object;
            submission.opacity = row.opacity();
            submission.opacity_plan = opacity_plan(submission.opacity);
            submission.origin = weapon_view_origin(row.view_weapon, &row.family, row.origin);
            plan.submissions.push(submission);
        }
        Ok(())
    }

    /// Present one round of characters (`characters` loop in
    /// `prepare`).
    fn present_characters<H: HeldWeaponDeclHost>(
        &mut self,
        declarations: &mut ForeignDeclarationCache,
        decl_host: &mut H,
        request: &ScenePrepareRequest,
        plan: &mut ScenePreparePlan,
    ) -> Result<(), String> {
        for character in &request.characters {
            let is_viewer_actor = personal_model(&request.viewer, &character.actor);
            let equipped = request.rows.iter().find(|candidate| {
                candidate.view_weapon && candidate.actor.equals(&character.actor)
            });
            let mut weapon_passes: usize = 0;
            if let Some(equipped) = equipped {
                let declaration = declarations.declaration(decl_host, equipped)?;
                if declaration_suppresses(&declaration) {
                    // `foreignWeapons.frame` returns no passes for a
                    // `none` declaration; the weapon stays empty.
                    weapon_passes = 0;
                } else if use_selected_weapon(equipped.q3_weapon, &declaration) {
                    let _ = self.weapon_key(&equipped.content, &equipped.actor);
                    weapon_passes = equipped.held_pass_count;
                } else if !is_viewer_actor {
                    weapon_passes = equipped.held_pass_count;
                }
            }
            let key = character_presenter_key(&character.actor);
            let time_ms = time_milliseconds(self.prepared_seconds) as i32;
            let frame_ms = frame_milliseconds(self.prepared_seconds, self.previous_seconds) as i32;
            let presenter = self.character_presenter(&key, &character.view);
            let options = Q3CharacterRenderOptions {
                time_milliseconds: time_ms,
                frame_milliseconds: frame_ms,
                swing_speed: 0.3,
                no_player_animations: false,
                personal_model: is_viewer_actor,
                shadow_plane: None,
                weapon_passes,
            };
            let passes = presenter.frame(&character.view, options);
            plan.characters.push(CharacterFramePlan {
                key,
                time_milliseconds: options.time_milliseconds as i64,
                frame_milliseconds: options.frame_milliseconds as i64,
                personal_model: is_viewer_actor,
                weapon_passes,
                total_passes: passes.len(),
            });
            let opacity = character.opacity.unwrap_or(1.0);
            let object = self.fresh_object();
            for _ in 0..passes.len() {
                let content = request
                    .character_appearance_content
                    .clone()
                    .unwrap_or_default();
                plan.submissions.push(SceneSubmission::basic(
                    model_group_key(&content, None),
                    content,
                    "character".to_string(),
                    "character",
                    is_viewer_actor,
                    false,
                    opacity,
                    object,
                    character.view.origin,
                    character.view.angles,
                ));
            }
        }
        Ok(())
    }

    /// Attach QVM held weapons (`heldWeapons` loop in `prepare`).
    fn present_held_weapons<H: HeldWeaponDeclHost>(
        &mut self,
        declarations: &mut ForeignDeclarationCache,
        decl_host: &mut H,
        request: &ScenePrepareRequest,
        plan: &mut ScenePreparePlan,
    ) -> Result<(), String> {
        for held in &request.held_weapons {
            let equipped = request.rows.iter().find(|candidate| {
                candidate.view_weapon && candidate.actor.equals(&held.parent_actor)
            });
            let Some(equipped) = equipped else {
                continue;
            };
            let declaration = declarations.declaration(decl_host, equipped)?;
            if declaration_suppresses(&declaration) {
                continue;
            }
            // Missing torso `tag_weapon` attachment is an error, not
            // a silent skip.
            require_weapon_tag(held.weapon_tag_present)?;
            if use_selected_weapon(equipped.q3_weapon, &declaration) {
                let _ = self.weapon_key(&equipped.content, &equipped.actor);
            }
            require_held_passes(&equipped.path, held.resolved_passes)?;
            for index in 0..held.resolved_passes {
                if index != 0 {
                    let mut submission = self.row_submission(
                        request,
                        equipped,
                        &equipped.path,
                        "held-weapon",
                        false,
                        equipped.angles,
                    );
                    submission.origin = held.parent_origin;
                    plan.submissions.push(submission);
                    continue;
                }
                // The first weapon pass expands over the QVM source
                // passes: a null shader keeps the weapon color, a
                // named shader recolors and retargets the shader
                // content to the QVM client's.
                for source_pass in &held.passes {
                    let shader = source_pass.shader.clone();
                    let mut submission = self.row_submission(
                        request,
                        equipped,
                        &equipped.path,
                        "held-weapon",
                        false,
                        equipped.angles,
                    );
                    submission.origin = held.parent_origin;
                    submission.custom_shader = shader.clone();
                    submission.shader_time_seconds = Some(source_pass.shader_time);
                    if shader.is_some() {
                        submission.color = shader_color_unit(source_pass.color);
                        submission.shader_content = Some(held.content.clone());
                        submission.group_key =
                            model_group_key(&submission.content.clone(), Some(&held.content));
                    }
                    plan.submissions.push(submission);
                }
            }
        }
        Ok(())
    }

    /// Build one submission for a row (`append`): the own-body
    /// personal flag is set when the viewer holds the actor and the
    /// pass is not a view model (portal/mirror only). Every append
    /// joins a fresh presentation object unless the caller rewrites
    /// `object_id` to share one.
    #[allow(clippy::too_many_arguments)]
    fn row_submission(
        &mut self,
        request: &ScenePrepareRequest,
        row: &ScenePresentationRow,
        path: &str,
        kind: &'static str,
        view_model: bool,
        angles: [f64; 3],
    ) -> SceneSubmission {
        let opacity = row.opacity();
        let personal = personal_model(&request.viewer, &row.actor) && !view_model;
        let object = self.fresh_object();
        let mut submission = SceneSubmission::basic(
            model_group_key(&row.content, None),
            row.content.clone(),
            path.to_string(),
            kind,
            personal,
            view_model,
            opacity,
            object,
            weapon_view_origin(row.view_weapon, &row.family, row.origin),
            angles,
        );
        submission.previous_origin = row.previous_origin.unwrap_or(row.origin);
        submission.attachments = row.model_attachments.clone();
        submission
    }

    /// Supplemental operation sequence (`ApplicationWorldScene.
    /// supplemental`): inline models first, then the model
    /// operations with view-rotation anchoring.
    pub fn supplemental_operations(
        &self,
        inline_submissions: &[SceneSubmission],
        model_submissions: &[SceneSubmission],
    ) -> Vec<SceneSubmission> {
        let mut ordered = inline_submissions.to_vec();
        ordered.extend(model_submissions.iter().cloned());
        ordered
    }

    /// View operation sequence (`ApplicationWorldScene.view`):
    /// polygon world operations first, then model operations, then
    /// the remaining operations (the `effectFrame` stable
    /// partition over the effect operations; the world admission
    /// itself stays with `WorldSurfaceAdmissionHost`).
    pub fn view_operations(
        &self,
        effect_operations: Vec<SceneAdmissionOp>,
        model_submissions: &[SceneSubmission],
    ) -> (Vec<SceneAdmissionOp>, Vec<SceneSubmission>) {
        (
            order_effect_operations(effect_operations),
            model_submissions.to_vec(),
        )
    }

    /// Model operations of the last prepare
    /// (`ApplicationWorldScene.modelOperations`).
    pub fn model_operations(
        &self,
        clip_kind: &str,
        infrared: bool,
        no_world_model: bool,
        planar_shadows: bool,
        anchor_view_rotation: bool,
    ) -> Vec<ModelOperation> {
        sequence_model_operations(
            &self.ordered,
            &self.flares,
            &self.beams,
            &self.brush_models,
            clip_kind,
            infrared,
            no_world_model,
            planar_shadows,
            anchor_view_rotation,
        )
    }

    /// Supplemental operations (`ApplicationWorldScene.supplemental`):
    /// inline models first, then model operations with view-rotation
    /// anchoring.
    pub fn supplemental_plan(
        &self,
        clip_kind: &str,
        infrared: bool,
        no_world_model: bool,
        planar_shadows: bool,
    ) -> Vec<ModelOperation> {
        let mut operations: Vec<ModelOperation> = self
            .inline_models
            .iter()
            .cloned()
            .map(ModelOperation::Inline)
            .collect();
        operations.extend(self.model_operations(
            clip_kind,
            infrared,
            no_world_model,
            planar_shadows,
            true,
        ));
        operations
    }

    /// View operation sequence (`ApplicationWorldScene.view`):
    /// polygon world operations, then model operations, then the
    /// remaining operations.
    pub fn view_plan(
        &self,
        operations: Vec<SceneAdmissionOp>,
        clip_kind: &str,
        infrared: bool,
        no_world_model: bool,
        planar_shadows: bool,
    ) -> Vec<ViewOperation> {
        view_operation_order(
            operations,
            self.model_operations(clip_kind, infrared, no_world_model, planar_shadows, false),
        )
    }
}

/// One prepared model pass (`prepare` closure in `modelOperations`:
/// clip gating, weapon-camera routing and render options resolved;
/// batch emission stays with the model renderer).
#[derive(Clone, Debug, PartialEq)]
pub struct PreparedPass {
    /// The submission being drawn.
    pub submission: SceneSubmission,
    /// Drawn through the weapon camera (`viewModel` passes).
    pub weapon_camera: bool,
    /// View-rotation anchoring applies (supplemental views).
    pub anchor_view_rotation: bool,
    /// Infrared rendering (`options.infrared`).
    pub infrared: bool,
    /// World model suppressed (`options.noWorldModel`).
    pub no_world_model: bool,
    /// Planar shadows (`!noWorldModel && planarShadows()`).
    pub planar_shadow: bool,
}

/// Prepare one pass (`prepare` in `modelOperations`): unresolved,
/// portal view-model and non-portal personal passes drop out.
pub fn prepare_pass(
    submission: &SceneSubmission,
    clip_kind: &str,
    infrared: bool,
    no_world_model: bool,
    planar_shadows: bool,
    anchor_view_rotation: bool,
) -> Option<PreparedPass> {
    if !submission.resolved {
        return None;
    }
    if view_model_clipped(submission.view_model, clip_kind) {
        return None;
    }
    if personal_clipped(submission.personal, clip_kind) {
        return None;
    }
    Some(PreparedPass {
        submission: submission.clone(),
        weapon_camera: submission.view_model,
        anchor_view_rotation: anchor_view_rotation && submission.view_axis && submission.view_model,
        infrared,
        no_world_model,
        planar_shadow: !no_world_model && planar_shadows,
    })
}

/// One sequenced model operation (`modelOperations` output).
#[derive(Clone, Debug, PartialEq)]
pub enum ModelOperation {
    /// Detached brush, emitted before every model pass.
    Brush {
        /// The brush model.
        brush: BrushModelPlan,
        /// Alternate animation (`q1 scene && frame !== 0`).
        alternate_animation: bool,
        /// Entity alpha byte (`alpha * 255`).
        alpha_byte: f64,
    },
    /// Inline brush (supplemental views only).
    Inline(InlineModelPlan),
    /// One direct (opaque-object) pass.
    Direct(PreparedPass),
    /// One translucent object (`object-opacity` sequence group).
    TranslucentObject {
        /// Object opacity.
        opacity: f64,
        /// Prepared passes of the object, in append order.
        passes: Vec<PreparedPass>,
    },
    /// All flares as one translucent group.
    Flares(Vec<FlarePlan>),
    /// One shader beam as a translucent group.
    Beam(BeamPlan),
}

/// Sequence model operations (`modelOperations` in TS): brushes
/// first, then ordered passes (opaque objects direct, translucent
/// objects once at their first pass, invisible objects dropped),
/// then the flare group and each beam.
#[allow(clippy::too_many_arguments)]
pub fn sequence_model_operations(
    ordered: &[SceneSubmission],
    flares: &[FlarePlan],
    beams: &[BeamPlan],
    brushes: &[BrushModelPlan],
    clip_kind: &str,
    infrared: bool,
    no_world_model: bool,
    planar_shadows: bool,
    anchor_view_rotation: bool,
) -> Vec<ModelOperation> {
    let mut operations: Vec<ModelOperation> = brushes
        .iter()
        .map(|brush| ModelOperation::Brush {
            brush: brush.clone(),
            alternate_animation: brush_alternate_animation(brush.scene_q1, brush.frame),
            alpha_byte: brush_alpha_byte(brush.alpha),
        })
        .collect();
    let prepare = |pass: &SceneSubmission| {
        prepare_pass(
            pass,
            clip_kind,
            infrared,
            no_world_model,
            planar_shadows,
            anchor_view_rotation,
        )
    };
    let mut emitted: HashSet<u64> = HashSet::new();
    for pass in ordered {
        let object_opacity = ordered
            .iter()
            .find(|candidate| candidate.object_id == pass.object_id)
            .map(|candidate| candidate.opacity)
            .unwrap_or(pass.opacity);
        if object_opacity == 1.0 {
            if let Some(prepared) = prepare(pass) {
                operations.push(ModelOperation::Direct(prepared));
            }
            continue;
        }
        if !emitted.insert(pass.object_id) {
            continue;
        }
        if object_opacity != 0.0 {
            operations.push(ModelOperation::TranslucentObject {
                opacity: object_opacity,
                passes: ordered
                    .iter()
                    .filter(|candidate| candidate.object_id == pass.object_id)
                    .filter_map(prepare)
                    .collect(),
            });
        }
    }
    if !flares.is_empty() {
        operations.push(ModelOperation::Flares(flares.to_vec()));
    }
    for beam in beams {
        operations.push(ModelOperation::Beam(beam.clone()));
    }
    operations
}

/// One sequenced view operation (`view` in TS).
#[derive(Clone, Debug, PartialEq)]
pub enum ViewOperation {
    /// Polygon world operation (drawn before models).
    WorldPolygon(SceneAdmissionOp),
    /// Model operation (drawn between the partitions).
    Model(ModelOperation),
    /// Remaining effect operation (drawn after models).
    Effect(SceneAdmissionOp),
}

/// Order one view (`view`: `[...polygon, ...models, ...rest]`,
/// stable within each partition).
pub fn view_operation_order(
    operations: Vec<SceneAdmissionOp>,
    models: Vec<ModelOperation>,
) -> Vec<ViewOperation> {
    let mut ordered: Vec<ViewOperation> = operations
        .iter()
        .filter(|operation| operation.is_world_polygon)
        .cloned()
        .map(ViewOperation::WorldPolygon)
        .collect();
    ordered.extend(models.into_iter().map(ViewOperation::Model));
    ordered.extend(
        operations
            .into_iter()
            .filter(|operation| !operation.is_world_polygon)
            .map(ViewOperation::Effect),
    );
    ordered
}

/// Whether shadow preparation runs (`shadowLights.length > 0 &&
/// input.noWorldModel !== true` in `view`).
pub fn shadows_prepared(shadow_light_count: usize, no_world_model: bool) -> bool {
    shadow_light_count > 0 && !no_world_model
}

/// Shadow-caster eligibility (`view`: opaque objects only, and
/// personal passes only through a portal).
pub fn shadow_caster_eligible(opacity: f64, personal: bool, clip_kind: &str) -> bool {
    opacity == 1.0 && (!personal || clip_kind == CLIP_PORTAL)
}

/// Shadow casters of one prepare (`view` caster collection;
/// unresolved shadow resolves drop out).
pub fn shadow_casters(ordered: &[SceneSubmission], clip_kind: &str) -> Vec<SceneSubmission> {
    ordered
        .iter()
        .filter(|pass| {
            pass.resolved && shadow_caster_eligible(pass.opacity, pass.personal, clip_kind)
        })
        .cloned()
        .collect()
}

/// One shadow-map filler light (`view`: input lights re-emitted as
/// additive Q2-profile lights with no shadow of their own).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShadowFillerLight {
    /// Light origin.
    pub origin: [f64; 3],
    /// Light radius.
    pub radius: f64,
    /// Light color.
    pub color: [f64; 4],
    /// Additive blending (always `true`).
    pub additive: bool,
    /// Q2 profile scale (always `1`).
    pub scale: f64,
}

/// Map one input light to its shadow filler (`view` in TS).
pub fn shadow_filler_light(origin: [f64; 3], radius: f64, color: [f64; 4]) -> ShadowFillerLight {
    ShadowFillerLight {
        origin,
        radius,
        color,
        additive: true,
        scale: 1.0,
    }
}

/// Whether a presenter entry survives one prune (`prepares - last <=
/// 256` keeps in TS).
fn presenter_kept(last: u64, prepares: u64) -> bool {
    prepares.saturating_sub(last) <= 256
}

// ---------------------------------------------------------------------------
// Finale gating (`SourceFinale` effects on the seat frame).
// ---------------------------------------------------------------------------

/// Finale-gated frame inputs (`WorldSeatPresentation` over
/// `SourceFinale.active` in `finale.ts`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FinaleFrameGate {
    /// Chase camera is suppressed while the finale is active
    /// (`chaseSettings` requires `!finale.active`).
    pub chase_active: bool,
    /// Intermission view carve (`q1ViewRectangle` intermission flag).
    pub intermission: bool,
    /// Weapon occlusion is drawn only while the finale is inactive.
    pub weapon_occlusion: bool,
    /// Weapon HUD is drawn only while the finale is inactive and the
    /// viewsize is below 120.
    pub weapon_hud: bool,
}

/// Compute the finale gate (`chaseSettings`, `q1ViewRectangle`,
/// `ui.weaponOcclusion(..., !finale.active)`, weapon-HUD size gate).
pub fn finale_gate(finale_active: bool, chase_setting: bool, viewsize: f64) -> FinaleFrameGate {
    FinaleFrameGate {
        chase_active: chase_setting && !finale_active,
        intermission: finale_active,
        weapon_occlusion: !finale_active,
        weapon_hud: !finale_active && viewsize < WEAPON_HUD_VIEWSIZE,
    }
}

/// Finale text reveal budget (`max(0, trunc(8 * (s - started))) + 1`
/// in `finale.ts`, over the `scores` kernel).
pub fn finale_reveal_budget(seconds: f64, started: f64) -> i64 {
    scores::finale_reveal_remaining(seconds, started)
}

/// Finale start line (`score::finale_start_y`).
pub fn finale_start_line(line_count: usize, height: f64) -> f64 {
    scores::finale_start_y(line_count, height)
}

/// One presentation owner (`PresentationOwner` identity as the
/// finale compares it).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FinaleOwner {
    /// Owning provider.
    pub provider: String,
    /// Owner generation.
    pub generation: u64,
}

/// Owner equality (`samePresentationOwner` in
/// `contracts/presentation.ts`: an absent owner never matches).
pub fn same_finale_owner(left: Option<&FinaleOwner>, right: &FinaleOwner) -> bool {
    left.is_some_and(|left| left.provider == right.provider && left.generation == right.generation)
}

/// Finale stage acceptance (`stage <= 4` in `finale.ts`).
pub fn finale_stage_accepted(stage: i64) -> bool {
    stage <= 4
}

/// Finale banner by stage (`stage >= 4`; level finales always).
pub fn finale_banner_for_stage(stage: i64) -> bool {
    stage >= 4
}

/// One finale event (`SourceFinale.receive` inputs).
#[derive(Clone, Debug, PartialEq)]
pub enum FinaleEvent {
    /// Owner lifecycle (`presentation-owner`).
    Owner {
        /// The owner.
        owner: FinaleOwner,
        /// Retired (`true`) or refreshed (`false`).
        retired: bool,
    },
    /// Level finale (`q1-level` `finale`; banner always).
    LevelFinale {
        /// Owning provider, when component-owned.
        owner: Option<FinaleOwner>,
        /// Source content.
        content: String,
        /// Source text.
        text: String,
        /// Event seconds (`started`).
        seconds: f64,
    },
    /// Q1 finale (`q1` `finale`; `stage <= 4`, banner from 4).
    Q1Finale {
        /// Owning provider, when component-owned.
        owner: Option<FinaleOwner>,
        /// Source content.
        content: String,
        /// Source text.
        text: String,
        /// Event seconds (`started`).
        seconds: f64,
        /// Finale stage.
        stage: i64,
    },
}

/// Finale state (`FinaleState` in `finale.ts`).
#[derive(Clone, Debug, PartialEq)]
pub struct FinaleState {
    /// Owning provider, when component-owned.
    pub owner: Option<FinaleOwner>,
    /// Source content.
    pub content: String,
    /// Unlocalized source text.
    pub source_text: String,
    /// Start seconds.
    pub started: f64,
    /// Banner shown.
    pub banner: bool,
}

/// Prepared finale banner (`FinaleAssets` in `finale.ts`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FinaleBanner {
    /// Picture width.
    pub width: f64,
    /// Picture height.
    pub height: f64,
}

/// One in-flight finale prepare (`prepare` locals in TS).
#[derive(Clone, Debug, PartialEq)]
pub struct FinalePrepareToken {
    /// State generation captured at start.
    pub state_seq: u64,
    /// Revision captured at start.
    pub revision: u64,
    /// Content to load.
    pub content: String,
    /// Text to localize.
    pub source_text: String,
}

/// Finale banner load failure (`load` in `finale.ts`).
pub fn finale_load_error(
    family: &str,
    palette_present: bool,
    picture_present: bool,
) -> Option<&'static str> {
    if family != "q1" || !palette_present {
        Some("Quake finale requires its source palette")
    } else if !picture_present {
        Some("Quake finale picture is absent from selected content")
    } else {
        None
    }
}

/// Finale warning (`warnOnce` in `prepare`).
pub fn finale_warning(content: &str, error: &str) -> (String, String) {
    (
        format!("finale:{content}"),
        format!("Finale unavailable: {error}\n"),
    )
}

/// Live finale (`SourceFinale` in `finale.ts`): per-seat state,
/// banner cache and reveal; picture decode and text layout stay
/// host-bound.
#[derive(Clone, Debug, Default)]
pub struct FinaleLive {
    /// Current finale, when active.
    state: Option<FinaleState>,
    /// State generation (object-identity seam).
    state_seq: u64,
    /// Prepared banner.
    prepared: Option<FinaleBanner>,
    /// Localized message.
    message: String,
    /// Owner revision (stale-prepare guard).
    revision: u64,
    /// Loaded banner contents (`loaded` cache keys).
    loaded: Vec<String>,
    /// Warning messages (`warnOnce` output).
    warnings: Vec<String>,
}

impl FinaleLive {
    /// Open an idle finale.
    pub fn new() -> Self {
        Self::default()
    }

    /// Whether a finale is active (`active` getter).
    pub fn active(&self) -> bool {
        self.state.is_some()
    }

    /// Current state.
    pub fn state(&self) -> Option<&FinaleState> {
        self.state.as_ref()
    }

    /// Localized message.
    pub fn message(&self) -> &str {
        &self.message
    }

    /// Owner revision.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Warning messages so far.
    pub fn warnings(&self) -> &[String] {
        &self.warnings
    }

    /// Whether a banner load is cached (`loaded.get` in TS;
    /// rejections evict, so failures never enter the cache).
    pub fn banner_cached(&self, content: &str) -> bool {
        self.loaded.iter().any(|known| known == content)
    }

    fn set_state(&mut self, state: Option<FinaleState>) {
        self.state = state;
        self.state_seq += 1;
    }

    /// Admit finale events (`receive` in TS). A matching owner
    /// event always bumps the revision; retirement also clears
    /// the state, banner and message.
    pub fn receive(&mut self, events: &[FinaleEvent]) {
        for event in events {
            match event {
                FinaleEvent::Owner { owner, retired } => {
                    if same_finale_owner(
                        self.state.as_ref().and_then(|state| state.owner.as_ref()),
                        owner,
                    ) {
                        self.revision += 1;
                        if *retired {
                            self.set_state(None);
                            self.prepared = None;
                            self.message = String::new();
                        }
                    }
                }
                FinaleEvent::LevelFinale {
                    owner,
                    content,
                    text,
                    seconds,
                } => {
                    self.set_state(Some(FinaleState {
                        owner: owner.clone(),
                        content: content.clone(),
                        source_text: text.clone(),
                        started: *seconds,
                        banner: true,
                    }));
                }
                FinaleEvent::Q1Finale {
                    owner,
                    content,
                    text,
                    seconds,
                    stage,
                } => {
                    if finale_stage_accepted(*stage) {
                        self.set_state(Some(FinaleState {
                            owner: owner.clone(),
                            content: content.clone(),
                            source_text: text.clone(),
                            started: *seconds,
                            banner: finale_banner_for_stage(*stage),
                        }));
                    }
                }
            }
        }
    }

    /// Begin one prepare (`prepare` head in TS); `None` when idle.
    pub fn begin_prepare(&self) -> Option<FinalePrepareToken> {
        self.state.as_ref().map(|state| FinalePrepareToken {
            state_seq: self.state_seq,
            revision: self.revision,
            content: state.content.clone(),
            source_text: state.source_text.clone(),
        })
    }

    /// Fail one prepare (`load` rejection in TS): the banner is
    /// decoration, so the finale hides but the game continues.
    /// Only the state clears; a stale banner/message remain,
    /// exactly as in TS. Returns the warning message.
    pub fn fail_prepare(&mut self, token: &FinalePrepareToken, error: &str) -> String {
        let (_, message) = finale_warning(&token.content, error);
        self.warnings.push(message.clone());
        if self.state_seq == token.state_seq {
            self.set_state(None);
        }
        message
    }

    /// Complete one prepare (`prepare` tail in TS): a changed
    /// state or revision silently drops the result.
    pub fn complete_prepare(
        &mut self,
        token: &FinalePrepareToken,
        banner: FinaleBanner,
        message: String,
    ) {
        if !self.banner_cached(&token.content) {
            self.loaded.push(token.content.clone());
        }
        if self.state_seq != token.state_seq || self.revision != token.revision {
            return;
        }
        self.prepared = Some(banner);
        self.message = message;
    }

    /// Draw layout (`draw` in TS); `None` when idle or unprepared.
    /// Line centering needs text widths and stays host-bound.
    pub fn draw_plan(&self, width: f64, height: f64, seconds: f64) -> Option<FinaleDrawPlan> {
        let state = self.state.as_ref()?;
        let banner = self.prepared?;
        let scale = (width / 320.0).min(height / 200.0);
        let logical_height = height / scale;
        let banner_rect = if state.banner {
            Some(FinaleRect {
                x: (width - banner.width * scale) / 2.0,
                y: FINALE_BANNER_Y * scale,
                width: banner.width * scale,
                height: banner.height * scale,
            })
        } else {
            None
        };
        let source_lines: Vec<&str> = self.message.split('\n').collect();
        let mut y = finale_start_line(source_lines.len(), logical_height) * scale;
        let mut remaining = finale_reveal_budget(seconds, state.started);
        let mut lines = Vec::new();
        for source_line in source_lines {
            let line: String = source_line.chars().take(FINALE_LINE_CHARS).collect();
            let length = line.chars().count() as i64;
            lines.push(FinaleLinePlan {
                text: line,
                max_glyphs: remaining,
                y,
            });
            remaining -= length;
            if remaining <= 0 {
                break;
            }
            y += 8.0 * scale;
        }
        Some(FinaleDrawPlan {
            scale,
            banner: banner_rect,
            lines,
        })
    }
}

/// Finale draw rectangle (`drawPic` rect in `draw`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FinaleRect {
    /// Left edge.
    pub x: f64,
    /// Top edge.
    pub y: f64,
    /// Width.
    pub width: f64,
    /// Height.
    pub height: f64,
}

/// One finale line to draw (`text.draw` per line in `draw`).
#[derive(Clone, Debug, PartialEq)]
pub struct FinaleLinePlan {
    /// Line text (40-char cap applied).
    pub text: String,
    /// Reveal budget for this line (`maxGlyphs`).
    pub max_glyphs: i64,
    /// Line top (centered `x` stays host-bound).
    pub y: f64,
}

/// Finale draw plan (`draw` in TS).
#[derive(Clone, Debug, PartialEq)]
pub struct FinaleDrawPlan {
    /// Text scale (`min(width / 320, height / 200)`).
    pub scale: f64,
    /// Banner rect, when the banner shows.
    pub banner: Option<FinaleRect>,
    /// Revealed lines in order.
    pub lines: Vec<FinaleLinePlan>,
}

// ---------------------------------------------------------------------------
// Seat kernels (`WorldSeatPresentation` helpers in `presentation.ts`).
// ---------------------------------------------------------------------------

/// Snapshot seconds (`time.kind === "seconds" ? value : value /
/// 1000`, in both `prepare`s).
pub fn snapshot_seconds(is_seconds: bool, value: f64) -> f64 {
    if is_seconds {
        value
    } else {
        value / 1000.0
    }
}

/// Vertical field of view (`sourceCamera`/`clientCamera` in TS).
pub fn vertical_fov(fov_x: f64, width: f64, height: f64) -> f64 {
    ((height / width) * (fov_x * std::f64::consts::PI / 360.0).tan()).atan() * 360.0
        / std::f64::consts::PI
}

/// Source-branch scene FOV (`atan(1 / projection[0]) * 360 / PI`
/// in `prepare`).
pub fn fov_from_projection(projection_0: f64) -> f64 {
    (1.0 / projection_0).atan() * 360.0 / std::f64::consts::PI
}

/// One component client row (`ComponentClientFrame` summary).
#[derive(Clone, Debug, PartialEq)]
pub struct ComponentClientRow {
    /// Frame kind (`native`/`quakec`/`qvm`).
    pub kind: String,
    /// Controlling view present (`frame.view !== null`).
    pub has_view: bool,
    /// HUD frame present (`frame.hud !== null`).
    pub hud_present: bool,
    /// HUD replaces the status bar (`hud.mode === "replace-status"`).
    pub hud_replace_status: bool,
    /// Native weapon visibility (`view.native.weaponVisible`).
    pub weapon_visible: bool,
}

/// Controlling component view (`componentView`: first client with
/// a view).
pub fn component_view_index(clients: &[ComponentClientRow]) -> Option<usize> {
    clients.iter().position(|client| client.has_view)
}

/// Native view (`nativeView`: the controlling view, native only).
pub fn native_view_index(clients: &[ComponentClientRow]) -> Option<usize> {
    component_view_index(clients).filter(|index| clients[*index].kind == "native")
}

/// Component weapon visibility (`componentWeaponVisible`).
pub fn component_weapon_visible_from(clients: &[ComponentClientRow]) -> bool {
    match component_view_index(clients) {
        Some(index) => clients[index].kind != "native" || clients[index].weapon_visible,
        None => true,
    }
}

/// Q3 status bar (`prepare`: hidden by a QuakeC HUD or any
/// replace-status HUD).
pub fn q3_status_bar_visible(clients: &[ComponentClientRow]) -> bool {
    !clients
        .iter()
        .any(|client| client.hud_present && (client.kind == "quakec" || client.hud_replace_status))
}

/// Native status replacement (`frame`: a non-QuakeC replace HUD).
pub fn native_replacement(clients: &[ComponentClientRow]) -> bool {
    clients
        .iter()
        .any(|client| client.kind != "quakec" && client.hud_present && client.hud_replace_status)
}

/// QuakeC status source (`frame`: first QuakeC client with a HUD).
pub fn qc_status_index(clients: &[ComponentClientRow]) -> Option<usize> {
    clients
        .iter()
        .position(|client| client.kind == "quakec" && client.hud_present)
}

/// Standalone native Q2 HUD gate (`frame`: drawn only with no
/// replacement and no QuakeC status).
pub fn standalone_native_q2_drawn(frame_present: bool, clients: &[ComponentClientRow]) -> bool {
    frame_present && !native_replacement(clients) && qc_status_index(clients).is_none()
}

/// Seat-visible presentation (`prepare` filter: never the source
/// client's own rows, never rerelease-hidden items).
pub fn visible_presentation(
    render_owner_source_client: bool,
    rerelease_visible: Option<bool>,
) -> bool {
    !render_owner_source_client && rerelease_visible != Some(false)
}

/// Recipient filter (`sourceEvents`: broadcast or own events).
pub fn source_event_visible(recipient: Option<&LiveActor>, local: &LiveActor) -> bool {
    recipient.is_none_or(|recipient| recipient.equals(local))
}

/// UI event filter (`sourceEvents`: Q1 messages and Q2 text route
/// through localization first, everything else passes).
pub fn ui_receives_event(kind: &str, event_kind: &str) -> bool {
    !(kind == "q1" && event_kind == "message")
        && !(kind == "q2" && ["help", "pickup", "print", "centerprint"].contains(&event_kind))
        && !(kind == "q2-player" && event_kind == "print")
}

/// Pending-Q2 admission (`sourceEvents` in TS).
pub fn q2_pending_admitted(kind: &str, event_kind: &str) -> bool {
    (kind == "q2" && ["help", "pickup", "print", "centerprint"].contains(&event_kind))
        || (kind == "q2-player" && event_kind == "print")
}

/// View-angle reset (`sourceEvents`: own view-reset or teleport).
pub fn view_angle_reset(kind: &str, event_kind: &str, owns: bool) -> bool {
    owns && (kind == "view-reset" || (kind == "q1" && event_kind == "teleport-player"))
}

/// Q3 server-command console print (`sourceEvents`: broadcast or
/// own `print`/`chat`/`tchat` with text).
pub fn q3_server_command_prints(
    client: i64,
    seat_slot: u32,
    command: &str,
    has_text: bool,
) -> bool {
    (client < 0 || client == seat_slot as i64)
        && ["print", "chat", "tchat"].contains(&command)
        && has_text
}

/// Mirrored message sequences (`prepare`: Q1 messages plus Q2
/// help and own centerprints suppress the generic mirror).
pub fn mirrored_sequences(q1: &[u64], q2_mirrored: &[u64]) -> HashSet<u64> {
    q1.iter().chain(q2_mirrored.iter()).copied().collect()
}

/// Generic message print (`prepare`: unsequenced or unmirrored
/// messages print with a trailing newline).
pub fn pending_message_printed(sequence: Option<u64>, mirrored: &HashSet<u64>) -> bool {
    sequence.is_none_or(|sequence| !mirrored.contains(&sequence))
}

/// Q1 message console print (`prepare`: non-center only; the UI
/// always receives the localized text).
pub fn q1_message_console_printed(center: bool) -> bool {
    !center
}

/// Q2 pickup print (`prepare`: own pickups print the item name).
pub fn q2_pickup_printed(owns: bool) -> bool {
    owns
}

/// Q2 text routing (`prepare`: help always, print for broadcast
/// or own, centerprint for own).
pub fn q2_text_routed(event_kind: &str, actor_absent: bool, owns: bool) -> bool {
    event_kind == "help"
        || (event_kind == "print" && (actor_absent || owns))
        || (event_kind == "centerprint" && owns)
}

/// Q2 console print shape (`prepare`: help adds a newline, print
/// is raw, centerprint never reaches the console).
pub fn q2_console_print(event_kind: &str) -> (bool, bool) {
    match event_kind {
        "help" => (true, true),
        "print" => (true, false),
        _ => (false, false),
    }
}

/// One effect-frame part (`ApplicationEffectFrame` summary).
#[derive(Clone, Debug, PartialEq)]
pub struct EffectFramePart<A, L, Q> {
    /// Q3 admissions.
    pub admissions: Vec<A>,
    /// Scene operations.
    pub operations: Vec<SceneAdmissionOp>,
    /// Dynamic lights.
    pub lights: Vec<L>,
    /// Q3 dynamic lights (capped on merge).
    pub q3_lights: Vec<Q>,
}

/// Merge effect frames (`effectFrame` in TS): with no component
/// effects the base frame passes through untouched; otherwise
/// admissions/lights concatenate, operations partition polygons
/// first, and Q3 lights cap at 32.
pub fn merge_effect_frames<A, L, Q>(
    base: EffectFramePart<A, L, Q>,
    extra: Vec<EffectFramePart<A, L, Q>>,
) -> EffectFramePart<A, L, Q> {
    if extra.is_empty() {
        return base;
    }
    let mut merged = base;
    for frame in extra {
        merged.admissions.extend(frame.admissions);
        merged.operations.extend(frame.operations);
        merged.lights.extend(frame.lights);
        merged.q3_lights.extend(frame.q3_lights);
    }
    merged.operations = order_effect_operations(merged.operations);
    merged.q3_lights.truncate(Q3_LIGHT_BUDGET);
    merged
}

/// Blend gate (`frame`: component view or no Q3 client).
pub fn blend_gate(component_view: bool, q3_client: bool) -> bool {
    component_view || !q3_client
}

/// Full weapon-HUD gate (`ui.draw` call in `frame`).
pub fn weapon_hud_visible(
    finale_active: bool,
    viewsize: Option<f64>,
    q3_visible: Option<bool>,
) -> bool {
    !finale_active
        && viewsize.unwrap_or(DEFAULT_VIEWSIZE) < WEAPON_HUD_VIEWSIZE
        && q3_visible.unwrap_or(true)
}

/// Story overlay scale (`drawStory(..., max(1, height / 480))`).
pub fn story_scale(viewport_height: f64) -> f64 {
    (viewport_height / 480.0).max(1.0)
}

/// Console height (`trunc(viewport.height * 0.5)` in `frame`).
pub fn console_height(viewport_height: f64) -> f64 {
    (viewport_height * 0.5).trunc()
}

/// Graph overlay rect (`frame`: camera viewport relative to the
/// seat area), as `[x, y, width, height]`.
pub fn graph_overlay_rect(camera: [f64; 4], area: [f64; 2]) -> [f64; 4] {
    [
        camera[0] - area[0],
        camera[1] - area[1],
        camera[2],
        camera[3],
    ]
}

/// Split-screen (`layoutCount > 1`).
pub fn split_screen(layout_count: i64) -> bool {
    layout_count > 1
}

/// Chase settings (`chaseSettings`: source seats outside the
/// finale only).
pub fn chase_settings_active(q3_client: bool, finale_active: bool, has_chase: bool) -> bool {
    !q3_client && !finale_active && has_chase
}

/// Swap-buffers guard (`frame`: cgame/text may not present).
pub fn require_not_swap_buffers(is_swap_buffers: bool, from_cgame: bool) -> Result<(), String> {
    if is_swap_buffers {
        Err(if from_cgame {
            "Cgame cannot present the shared framebuffer".to_string()
        } else {
            "Text cannot present a frame".to_string()
        })
    } else {
        Ok(())
    }
}

/// Shared-effects guard (`frame` in TS).
pub fn require_shared_effects(native_frame: bool, effects_present: bool) -> Result<(), String> {
    if !native_frame && !effects_present {
        Err("Shared view lost its prepared effects".to_string())
    } else {
        Ok(())
    }
}

/// Renderer guard (`render` in TS).
pub fn require_seat_backend(same_backend: bool) -> Result<(), String> {
    if same_backend {
        Ok(())
    } else {
        Err("Seat presentation uses another renderer".to_string())
    }
}

/// Q3-client replacement guard (`replaceQ3Client` in TS).
pub fn require_replacement_seat(same_seat: bool, same_actor: bool) -> Result<(), String> {
    if same_seat && same_actor {
        Ok(())
    } else {
        Err("Replacement presentation belongs to another local player".to_string())
    }
}

/// Seat close aggregation (`close`: every dispose runs, then one
/// `AggregateError` if any failed).
pub fn close_seat_result(errors: &[String]) -> Result<(), String> {
    if errors.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "Failed to close seat presentation ({} error(s)): {}",
            errors.len(),
            errors.join("; ")
        ))
    }
}

// ---------------------------------------------------------------------------
// Seat frame sequencing (`WorldSeatPresentation.prepare`/`frame`).
// ---------------------------------------------------------------------------

/// Prepare branch (`prepare` in `presentation.ts`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PrepareBranch {
    /// Q3 client present (`q3Client.prepare` + scene with held
    /// weapons).
    Q3Client,
    /// Source fallback (`finale.prepare` + scene with characters).
    Source,
}

/// Seat prepare inputs.
#[derive(Clone, Debug)]
pub struct SeatPrepareRequest {
    /// Q3 client present.
    pub q3_client: bool,
    /// Native mod view present.
    pub native_view: bool,
    /// Finale active.
    pub finale_active: bool,
    /// Chase setting present.
    pub chase_setting: bool,
    /// `cg_thirdPerson` value.
    pub cg_third_person: i64,
    /// `cg_fov` value.
    pub cg_fov: Option<i64>,
    /// `cg_drawGun` value.
    pub cg_draw_gun: Option<i64>,
    /// Shared equipment view visibility (overrides `cg_drawGun`).
    pub shared_equipment_visible: Option<bool>,
    /// Component weapon visibility.
    pub component_weapon_visible: bool,
    /// Camera projection `[0]` (source-branch FOV seam).
    pub projection_0: Option<f64>,
    /// Seat actor.
    pub actor: LiveActor,
}

/// Seat prepare plan.
#[derive(Clone, Debug)]
pub struct SeatPreparePlan {
    /// Branch taken.
    pub branch: PrepareBranch,
    /// Scene viewer (`None` only in chase mode).
    pub viewer: Option<LiveActor>,
    /// Scene field of view.
    pub field_of_view: f64,
    /// Whether the finale prepares first (source branch only).
    pub finale_prepare_first: bool,
    /// Third-person scene mode (Q3 branch).
    pub third_person: bool,
    /// Weapon draw gate (Q3 branch).
    pub draw_weapon: bool,
    /// Character pass-through (source branch).
    pub characters_pass_through: bool,
    /// Finale gate for the frame.
    pub gate: FinaleFrameGate,
}

/// Plan one seat prepare (`presentation.prepare`).
pub fn plan_seat_prepare(request: &SeatPrepareRequest, viewsize: f64) -> SeatPreparePlan {
    let gate = finale_gate(request.finale_active, request.chase_setting, viewsize);
    let chase = gate.chase_active && !request.q3_client && !request.native_view;
    let viewer = frame_viewer(request.native_view, chase, &request.actor);
    if request.q3_client {
        let third = third_person(request.native_view, request.cg_third_person);
        SeatPreparePlan {
            branch: PrepareBranch::Q3Client,
            viewer: if third { None } else { viewer },
            field_of_view: request.cg_fov.unwrap_or(CG_FOV_DEFAULT) as f64,
            finale_prepare_first: false,
            third_person: third,
            draw_weapon: draw_weapon_visible(
                request.component_weapon_visible,
                request.shared_equipment_visible,
                request.cg_draw_gun,
            ),
            characters_pass_through: false,
            gate,
        }
    } else {
        SeatPreparePlan {
            branch: PrepareBranch::Source,
            viewer,
            field_of_view: request
                .projection_0
                .map(fov_from_projection)
                .unwrap_or(DEFAULT_FIELD_OF_VIEW),
            finale_prepare_first: true,
            third_person: false,
            draw_weapon: request.component_weapon_visible,
            characters_pass_through: true,
            gate,
        }
    }
}

/// Frame draw steps in emission order (`presentation.frame`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DrawStep {
    /// Seat-area pre-clear (camera viewport differs from the seat
    /// area).
    PreClear,
    /// World view (`scene.view` or the native frame).
    WorldView,
    /// Debug shapes.
    DebugShapes,
    /// World text (requires prepared fonts).
    WorldText,
    /// Material text.
    MaterialText,
    /// Full-screen blend.
    Blend,
    /// Q2 damage blend.
    DamageBlend,
    /// Finale banner and text.
    Finale,
    /// Rerelease story overlay.
    Story,
    /// Seat UI.
    SeatUi,
    /// Native Q2 HUD.
    NativeQ2Hud,
    /// Component HUD.
    ComponentHud,
    /// QVM component overlay.
    QvmOverlay,
    /// Debug graph overlay.
    GraphOverlay,
    /// Interactive console.
    Console,
}

/// Seat frame inputs.
#[derive(Clone, Debug)]
pub struct SeatFrameRequest {
    /// Q3 client present (no source view order, native frame).
    pub q3_client: bool,
    /// Native mod view present.
    pub native_view: bool,
    /// Native render flags.
    pub native_render_flags: Option<i64>,
    /// Player infrared state.
    pub player_infrared: bool,
    /// Q1 fog active.
    pub q1_fog_active: bool,
    /// Blend present.
    pub blend_present: bool,
    /// Component view present.
    pub component_view_present: bool,
    /// Debug lines present.
    pub debug_lines: bool,
    /// World text present.
    pub world_text: bool,
    /// World-text fonts prepared.
    pub world_fonts_prepared: bool,
    /// Damage blend present.
    pub damage_blend: bool,
    /// Finale active and prepared.
    pub finale_drawn: bool,
    /// Story overlay active.
    pub story_active: bool,
    /// Native Q2 HUD frame present.
    pub native_q2_hud: bool,
    /// Component HUD present.
    pub component_hud: bool,
    /// QVM overlay present.
    pub qvm_overlay: bool,
    /// Graph overlay present.
    pub graph_overlay: bool,
    /// Console focus active.
    pub console_focus: bool,
    /// Camera viewport differs from the seat area (pre-clear).
    pub viewport_mismatch: bool,
    /// Native frame present (`nativeFrame !== undefined`).
    pub native_frame: bool,
    /// Prepared effects present (`effects !== null`).
    pub effects_present: bool,
    /// Cgame attempted swap-buffers (always an error).
    pub cgame_swap_buffers: bool,
    /// Native status replacement active (standalone Q2 HUD off).
    pub native_replacement: bool,
    /// QuakeC status present (standalone Q2 HUD off).
    pub qc_status_present: bool,
}

/// Seat frame plan.
#[derive(Clone, Debug)]
pub struct SeatFramePlan {
    /// Whether the source view order is assembled.
    pub source_view_order: bool,
    /// Whether fog is included.
    pub fog: bool,
    /// Whether the world model is suppressed.
    pub no_world_model: bool,
    /// Infrared mode.
    pub infrared: bool,
    /// Clear color.
    pub clear: [f64; 4],
    /// Draw steps in emission order.
    pub steps: Vec<DrawStep>,
}

/// Plan one seat frame (`presentation.frame`).
///
/// Errors when world text is present without prepared fonts
/// (`throw new Error("World text font was not prepared")`).
pub fn plan_seat_frame(request: &SeatFrameRequest) -> Result<SeatFramePlan, String> {
    require_not_swap_buffers(request.cgame_swap_buffers, true)?;
    require_shared_effects(request.native_frame, request.effects_present)?;
    if request.world_text && !request.world_fonts_prepared {
        return Err("World text font was not prepared".to_string());
    }
    let no_model = no_world_model(request.native_render_flags);
    let mut steps = Vec::new();
    if request.viewport_mismatch {
        steps.push(DrawStep::PreClear);
    }
    steps.push(DrawStep::WorldView);
    if request.debug_lines {
        steps.push(DrawStep::DebugShapes);
    }
    if request.world_text {
        steps.push(DrawStep::WorldText);
    }
    steps.push(DrawStep::MaterialText);
    if (request.component_view_present || !request.q3_client) && request.blend_present {
        steps.push(DrawStep::Blend);
    }
    if (request.component_view_present || !request.q3_client) && request.damage_blend {
        steps.push(DrawStep::DamageBlend);
    }
    if request.finale_drawn {
        steps.push(DrawStep::Finale);
    }
    if request.story_active {
        steps.push(DrawStep::Story);
    }
    steps.push(DrawStep::SeatUi);
    if request.native_q2_hud && !request.native_replacement && !request.qc_status_present {
        steps.push(DrawStep::NativeQ2Hud);
    }
    if request.component_hud {
        steps.push(DrawStep::ComponentHud);
    }
    if request.qvm_overlay {
        steps.push(DrawStep::QvmOverlay);
    }
    if request.graph_overlay {
        steps.push(DrawStep::GraphOverlay);
    }
    if request.console_focus {
        steps.push(DrawStep::Console);
    }
    Ok(SeatFramePlan {
        source_view_order: source_view_order_active(request.q3_client),
        fog: fog_active(request.q1_fog_active),
        no_world_model: no_model,
        infrared: infrared(request.native_render_flags, request.player_infrared),
        clear: clear_color(no_model),
        steps,
    })
}
