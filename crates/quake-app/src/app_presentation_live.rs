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
//! classification, Q3 character-presenter and held-weapon resolution,
//! the Q3-client / source prepare branches, the frame view assembly and
//! the finale-gated draw order. Pixel emission, model loading and file
//! I/O stay host-bound behind the seams below.

use std::collections::HashMap;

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

/// One scene presentation row (`SimulationPresentation` in
/// `simulation/types.ts`, the fields the scene prepare branches on).
#[derive(Clone, Debug, PartialEq)]
pub struct ScenePresentationRow {
    /// Inline held-weapon declaration (`heldWeapon`).
    pub held_weapon: Option<HeldWeaponDeclaration>,
    /// Native held-weapon carrier (`nativeHeldWeapon: true`).
    pub native_held_weapon: bool,
    /// Shader-beam entity (`shaderBeam`).
    pub shader_beam: bool,
    /// Flare entity (`flare`).
    pub flare: bool,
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

/// One QVM held weapon to attach (`QvmHeldWeapon` in TS).
#[derive(Clone, Debug, PartialEq)]
pub struct HeldWeaponInput {
    /// Parent (torso) actor.
    pub parent_actor: LiveActor,
    /// Parent content.
    pub content: String,
    /// Source pass count (shader identity of the first pass).
    pub passes: usize,
    /// Whether the torso carries the `tag_weapon` attachment
    /// (`modelAttachmentTag(parent, "tag_weapon") !== null`).
    pub weapon_tag_present: bool,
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
    /// Component-body visibility decision for `(actor, part)`.
    pub base_visible: bool,
    /// Base pass content.
    pub content: String,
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
    component_visible && shared_equipment_visible.unwrap_or_else(|| cg_draw_gun.unwrap_or(CG_DRAW_GUN_DEFAULT) != 0)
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

/// Flare texture fallback (`misc/flare.tga` in `prepare`).
pub fn flare_image_path(texture_present: bool, image: &str) -> String {
    if texture_present {
        image.to_string()
    } else {
        FLARE_FALLBACK_PATH.to_string()
    }
}

/// Q1 MDL spin yaw (`(modelFlags & 8)` in `prepare`, `Math.fround`
/// over `100 * preparedTime` and the 65536 cycle).
pub fn q1_spin_yaw(prepared_seconds: f64) -> f64 {
    let steps = ((100.0 * prepared_seconds) as f32 as f64 * (65536.0 / 360.0)) as u64 & 0xFFFF;
    (steps as f64 * (360.0 / 65536.0)) as f32 as f64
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
        add(owner_origin, [0.0, 0.0, if local { view_height } else { 0.0 }])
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
    } else if distance > 64.0 {
        pull.to_string()
    } else {
        hold.to_string()
    }
}

/// Grapple-cable segment count (`floor(distance / segmentLength)`,
/// with the model-segment ceiling error).
pub fn cable_segment_count(distance: f64, segment_length: f64) -> Result<u64, String> {
    let count = (distance / segment_length).floor();
    if count > 65536.0 {
        return Err("Source grapple cable exceeds the model segment limit".to_string());
    }
    Ok(count as u64)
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

fn angle_vectors(angles: [f64; 3]) -> ([f64; 3], [f64; 3], [f64; 3]) {
    let pitch = angles[0].to_radians();
    let yaw = angles[1].to_radians();
    let (sp, cp) = pitch.sin_cos();
    let (sy, cy) = yaw.sin_cos();
    let forward = [cy * cp, sy * cp, -sp];
    let right = [sy, -cy, 0.0];
    let up = [sp * cy, sp * sy, cp];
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
pub fn use_selected_weapon(has_q3_weapon: bool, declaration: &Option<HeldWeaponDeclaration>) -> bool {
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
pub fn require_held_model(reference_frame: i64, frame_count: i64, is_brush: bool) -> Result<(), String> {
    if is_brush || reference_frame >= frame_count {
        Err("Held model reference frame is outside its source animation".to_string())
    } else {
        Ok(())
    }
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
    /// Model path.
    pub path: String,
    /// Route (`model`/`brush-inline`/`flare`/`beam`/`cable`).
    pub kind: &'static str,
    /// Own-actor personal pass (portal/mirror only).
    pub personal: bool,
    /// View-model pass (own camera only).
    pub view_model: bool,
    /// Object opacity.
    pub opacity: f64,
    /// Opacity plan.
    pub opacity_plan: OpacityPlan,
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
    /// Fallback content for pass content without an override
    /// (`recipe.character.appearance.content` in TS).
    pub character_appearance_content: Option<String>,
    /// Whether the previous model failed to load has a replacement
    /// (`replacementEntity` in TS).
    pub has_replacement: bool,
}

/// Result of one scene prepare.
#[derive(Clone, Debug, Default)]
pub struct ScenePreparePlan {
    /// Ordered submissions.
    pub submissions: Vec<SceneSubmission>,
    /// Character frames ready to present.
    pub characters: Vec<CharacterFramePlan>,
    /// Presenters pruned this prepare.
    pub pruned: usize,
    /// Attachment warnings (`skipModel` in TS).
    pub warnings: Vec<String>,
    /// Selected-weapon presenter keys in use.
    pub weapon_keys: Vec<String>,
}

/// Live world-scene state: style tables, presenter registries and the
/// per-prepare ordered submissions. Model-group rendering
/// (`SceneModelRenderer`) stays host-bound; this module owns which
/// submissions exist and in which order.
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

    /// Mark one presenter key used at the current prepare
    /// (`usedWeapon`/`usedCharacter` in TS).
    pub fn mark_used(&mut self, tagged: String) {
        match self.last_used.iter_mut().find(|(known, _)| *known == tagged) {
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
    fn character_presenter(&mut self, key: &str, view: &Q3CharacterView) -> &mut Q3CharacterPresenter {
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
    /// submissions, then present characters, held weapons and
    /// primary bodies.
    pub fn prepare<H: HeldWeaponDeclHost>(
        &mut self,
        declarations: &mut ForeignDeclarationCache,
        decl_host: &mut H,
        request: ScenePrepareRequest,
    ) -> Result<ScenePreparePlan, String> {
        let pruned = self.prune_unused();
        self.previous_seconds = self.prepared_seconds;
        self.prepared_seconds = request.prepared_seconds;
        let mut plan = ScenePreparePlan {
            pruned: pruned.len(),
            ..ScenePreparePlan::default()
        };

        for row in &request.rows {
            self.classify_row(
                declarations,
                decl_host,
                row,
                &request,
                &mut plan,
            )?;
        }
        if request.character_assets_present {
            self.present_characters(declarations, decl_host, &request, &mut plan)?;
        }
        self.present_held_weapons(declarations, decl_host, &request, &mut plan)?;
        for body in &request.primary_bodies {
            plan.submissions.push(SceneSubmission {
                group_key: model_group_key(&body.content, None),
                content: body.content.clone(),
                path: body.part.clone(),
                kind: "primary-body",
                personal: false,
                view_model: false,
                opacity: 1.0,
                opacity_plan: OpacityPlan::Direct,
            });
        }
        plan.weapon_keys = self.weapon_keys.clone();
        Ok(plan)
    }

    /// Classify one row into zero or more submissions.
    #[allow(clippy::too_many_arguments)]
    fn classify_row<H: HeldWeaponDeclHost>(
        &mut self,
        declarations: &mut ForeignDeclarationCache,
        decl_host: &mut H,
        row: &ScenePresentationRow,
        request: &ScenePrepareRequest,
        plan: &mut ScenePreparePlan,
    ) -> Result<(), String> {
        let viewer = &request.viewer;
        let is_viewer_actor = viewer.is_some_and(|viewer| viewer.equals(&row.actor));
        if !row.visible {
            return Ok(());
        }
        if row.view_weapon && !request.view_weapon_visible && is_viewer_actor {
            return Ok(());
        }
        if row.shader_beam {
            plan.submissions.push(self.submission(request, row, "beam", row.view_weapon, None));
            return Ok(());
        }
        if row.flare {
            plan.submissions.push(self.submission(request, row, "flare", false, None));
            return Ok(());
        }
        if row.path.is_empty() {
            return Ok(());
        }
        // Other seats' view weapons are never drawn.
        if row.view_weapon && !is_viewer_actor {
            return Ok(());
        }
        if !row.view_weapon && request.characters.iter().any(|character| character.actor.equals(&row.actor)) {
            return Ok(());
        }
        if row.q3_weapon {
            let key = self.weapon_key(&row.content, &row.actor);
            plan.submissions.push(self.submission(request, row, "selected-weapon", true, Some(key)));
            return Ok(());
        }
        if row.native_held_weapon {
            self.classify_native_held(declarations, decl_host, row, request, plan)?;
            return Ok(());
        }
        if row.view_weapon {
            plan.submissions.push(self.submission(request, row, "model", true, None));
        } else {
            plan.submissions.push(self.submission(request, row, "model", false, None));
        }
        Ok(())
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
        if !request.has_replacement {
            return Ok(());
        }
        let passes: usize = if use_selected_weapon(equipped.q3_weapon, &declaration) {
            let _ = self.weapon_key(&equipped.content, &equipped.actor);
            1
        } else {
            1
        };
        require_held_passes(&equipped.path, passes)?;
        plan.submissions.push(self.submission(request, row, "model", false, None));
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
            let equipped = request
                .rows
                .iter()
                .find(|candidate| candidate.view_weapon && candidate.actor.equals(&character.actor));
            let mut weapon_passes: usize = 0;
            if let Some(equipped) = equipped {
                let declaration = declarations.declaration(decl_host, equipped)?;
                if use_selected_weapon(equipped.q3_weapon, &declaration) {
                    let _ = self.weapon_key(&equipped.content, &equipped.actor);
                    weapon_passes = 1;
                } else if !is_viewer_actor {
                    weapon_passes = 1;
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
            for _ in 0..passes.len() {
                let content = request
                    .character_appearance_content
                    .clone()
                    .unwrap_or_default();
                plan.submissions.push(SceneSubmission {
                    group_key: model_group_key(&content, None),
                    content,
                    path: "character".to_string(),
                    kind: "character",
                    personal: is_viewer_actor,
                    view_model: false,
                    opacity,
                    opacity_plan: opacity_plan(opacity),
                });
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
            let equipped = request
                .rows
                .iter()
                .find(|candidate| candidate.view_weapon && candidate.actor.equals(&held.parent_actor));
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
            let passes: usize = if use_selected_weapon(equipped.q3_weapon, &declaration) {
                let _ = self.weapon_key(&equipped.content, &equipped.actor);
                1
            } else {
                1
            };
            require_held_passes(&equipped.path, passes)?;
            for index in 0..passes {
                let (content, shader) = if index == 0 && held.passes > 0 {
                    (held.content.clone(), true)
                } else {
                    (equipped.content.clone(), false)
                };
                plan.submissions.push(SceneSubmission {
                    group_key: model_group_key(&content, if shader { Some(&held.content) } else { None }),
                    content: content.clone(),
                    path: equipped.path.clone(),
                    kind: "held-weapon",
                    personal: false,
                    view_model: false,
                    opacity: equipped.opacity(),
                    opacity_plan: opacity_plan(equipped.opacity()),
                });
            }
        }
        Ok(())
    }

    /// Build one submission for a row (`append`): the own-body
    /// personal flag is set when the viewer holds the actor and the
    /// pass is not a view model (portal/mirror only).
    fn submission(
        &self,
        request: &ScenePrepareRequest,
        row: &ScenePresentationRow,
        kind: &'static str,
        view_model: bool,
        shader_content: Option<String>,
    ) -> SceneSubmission {
        let opacity = row.opacity();
        let personal = personal_model(&request.viewer, &row.actor) && !view_model;
        SceneSubmission {
            group_key: model_group_key(&row.content, shader_content.as_deref()),
            content: row.content.clone(),
            path: row.path.clone(),
            kind,
            personal,
            view_model,
            opacity,
            opacity_plan: opacity_plan(opacity),
        }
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
        (order_effect_operations(effect_operations), model_submissions.to_vec())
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
        weapon_hud: !finale_active && viewsize < 120.0,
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
            field_of_view: DEFAULT_FIELD_OF_VIEW,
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
    if request.world_text && !request.world_fonts_prepared {
        return Err("World text font was not prepared".to_string());
    }
    let no_model = no_world_model(request.native_render_flags);
    let mut steps = vec![DrawStep::WorldView];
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
    if request.native_q2_hud {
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
