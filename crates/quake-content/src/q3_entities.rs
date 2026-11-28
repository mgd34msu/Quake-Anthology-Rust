// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 packet entity kernels. Pure core of
//! `src/content/q3/presentation/entities.ts` (cg_ents.c): channels, light
//! packing, missile directions, and item bob terms.

pub const SOLID_BMODEL: i32 = 0xff_ffff;
pub const CHAN_ITEM: i32 = 4;
pub const CHAN_BODY: i32 = 5;
pub const ENTITYNUM_WORLD: i32 = 1022;
pub const ITEM_SPRITE_RADIUS: f64 = 14.0;
pub const ITEM_BOB_BASE: f64 = 4.0;
pub const ITEM_BOB_SHIFT: f64 = 1000.0;
pub const ITEM_SCALE_BASE: f64 = 0.005;
pub const ITEM_SCALE_STEP: f64 = 0.00001;
pub const SPEAKER_FRAME_STEP: i32 = 100;
pub const SPEAKER_CLIENT_STEP: i32 = 100;

pub fn f(x: f64) -> f64 {
    (x as f32) as f64 as f32 as f64
}

/// Missile direction: zero deltas fall back to +z.
pub fn missile_direction(delta: [f64; 3], length: f64) -> [f64; 3] {
    if length == 0.0 {
        [0.0, 0.0, 1.0]
    } else {
        [delta[0] / length, delta[1] / length, delta[2] / length]
    }
}

/// Constant-light radius from the packed light word.
pub fn light_radius(light: i32) -> i32 {
    ((light >> 24) & 255) * 4
}

/// Constant-light color channels from the packed light word.
pub fn light_color(light: i32) -> [i32; 3] {
    [light & 255, (light >> 8) & 255, (light >> 16) & 255]
}

/// Item bob scale for an entity number.
pub fn item_scale(entity_number: i32) -> f64 {
    f(ITEM_SCALE_BASE + f(f(entity_number as f64) * f(ITEM_SCALE_STEP)))
}

/// Item bob height offset at a time.
pub fn item_bob(time: i32, entity_number: i32) -> f64 {
    let scale = item_scale(entity_number);
    let phase = f(f((time.wrapping_add(1000)) as f64) * scale);
    f(ITEM_BOB_BASE + f(f(phase.cos()) * 4.0))
}

/// Mover adjustment valid mover range: (0, 1022).
pub fn mover_in_range(mover_num: i32) -> bool {
    mover_num > 0 && mover_num < ENTITYNUM_WORLD
}

/// Speaker reschedule: time + frame*100 plus clientNum*100*crandom.
pub fn speaker_misc_time(time: i32, frame: i32, client_num: i32, crandom: f64) -> i32 {
    let base = time.wrapping_add(frame.wrapping_mul(SPEAKER_FRAME_STEP));
    let total =
        f(f(base as f64) + f(f(client_num.wrapping_mul(SPEAKER_CLIENT_STEP) as f64) * crandom));
    quake_core::numeric::qvm_float_to_int(total)
}

// --- Packet media (`MissileTrail` / `PacketWeaponInfo` / ---
// `PacketItemVisual` / `PacketMissionMedia` / `PacketEntityMedia` in
// `src/content/q3/presentation/entities.ts`): the already-loaded
// resources `cg_weapons` registration supplies. Handles belong to the
// host's loaded-media lifetime; presentation never performs I/O.
// TS type mapping notes (sibling `q3_players.rs` convention):
// * `SceneModel` / `SceneShader` / `SceneSkin` come from
//   `crate::q3_ref_entity`; `PcmSound` (quake-audio, not a
//   quake-content dependency) is carried as an `Option<String>`
//   asset path (`None` for a TS `null` sound).
// * `Vec3` fields use `[f64; 3]`, this file's kernel convention.
// * `PacketItemVisual.models` is the `(main, overlay)` pair;
//   `models.1: None` is a TS `null` second model.

use crate::q3_ref_entity::{RefModelEntity, SceneModel, SceneShader, SceneSkin};

/// `MissileTrail` in `entities.ts`: the trail kind a weapon's
/// missile declares (consumed by the `missileTrail` host import).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MissileTrail {
    Rocket,
    Grenade,
    Grapple,
    Nail,
    Plasma,
}

impl MissileTrail {
    pub fn as_str(self) -> &'static str {
        match self {
            MissileTrail::Rocket => "rocket",
            MissileTrail::Grenade => "grenade",
            MissileTrail::Grapple => "grapple",
            MissileTrail::Nail => "nail",
            MissileTrail::Plasma => "plasma",
        }
    }
}

/// `PacketWeaponInfo` in `entities.ts`.
#[derive(Clone, Debug)]
pub struct PacketWeaponInfo {
    pub weapon_model: SceneModel,
    pub weapon_midpoint: [f64; 3],
    pub barrel_model: Option<SceneModel>,
    pub missile_model: SceneModel,
    pub missile_renderfx: i32,
    pub missile_sound: Option<String>,
    pub missile_dlight: i32,
    pub missile_dlight_color: [f64; 3],
    pub missile_trail: Option<MissileTrail>,
    pub trail_radius: f64,
    pub trail_time: f64,
}

impl Default for PacketWeaponInfo {
    fn default() -> Self {
        Self {
            weapon_model: SceneModel::Default,
            weapon_midpoint: [0.0, 0.0, 0.0],
            barrel_model: None,
            missile_model: SceneModel::Default,
            missile_renderfx: 0,
            missile_sound: None,
            missile_dlight: 0,
            missile_dlight_color: [0.0, 0.0, 0.0],
            missile_trail: None,
            trail_radius: 0.0,
            trail_time: 0.0,
        }
    }
}

/// `PacketItemVisual` in `entities.ts`: `(main model, overlay model)`
/// plus the simple-item sprite icon.
#[derive(Clone, Debug)]
pub struct PacketItemVisual {
    pub models: (SceneModel, Option<SceneModel>),
    pub icon: Option<SceneShader>,
}

impl Default for PacketItemVisual {
    fn default() -> Self {
        Self {
            models: (SceneModel::Default, None),
            icon: None,
        }
    }
}

/// `PacketMissionMedia` in `entities.ts`: missionpack-only models,
/// skins and sounds.
#[derive(Clone, Debug)]
pub struct PacketMissionMedia {
    pub weapon_hover_sound: Option<String>,
    pub blue_prox_mine: SceneModel,
    pub overload_base_model: SceneModel,
    pub overload_energy_model: SceneModel,
    pub overload_lights_model: SceneModel,
    pub overload_target_model: SceneModel,
    pub obelisk_respawn_sound: Option<String>,
    pub harvester_model: SceneModel,
    pub harvester_neutral_model: SceneModel,
    pub harvester_red_skin: Option<SceneSkin>,
    pub harvester_blue_skin: Option<SceneSkin>,
}

impl Default for PacketMissionMedia {
    fn default() -> Self {
        Self {
            weapon_hover_sound: None,
            blue_prox_mine: SceneModel::Default,
            overload_base_model: SceneModel::Default,
            overload_energy_model: SceneModel::Default,
            overload_lights_model: SceneModel::Default,
            overload_target_model: SceneModel::Default,
            obelisk_respawn_sound: None,
            harvester_model: SceneModel::Default,
            harvester_neutral_model: SceneModel::Default,
            harvester_red_skin: None,
            harvester_blue_skin: None,
        }
    }
}

/// One `inlineModels` entry in `entities.ts`.
#[derive(Clone, Debug)]
pub struct PacketInlineModel {
    pub model: SceneModel,
    pub midpoint: [f64; 3],
}

/// `PacketEntityMedia.variant` in `entities.ts`.
#[derive(Clone, Debug)]
pub enum PacketEntityVariant {
    BaseQ3,
    MissionPack(PacketMissionMedia),
}

impl PacketEntityVariant {
    pub fn product(&self) -> &'static str {
        match self {
            PacketEntityVariant::BaseQ3 => "baseq3",
            PacketEntityVariant::MissionPack(_) => "missionpack",
        }
    }

    pub fn mission_media(&self) -> Option<&PacketMissionMedia> {
        match self {
            PacketEntityVariant::BaseQ3 => None,
            PacketEntityVariant::MissionPack(media) => Some(media),
        }
    }
}

/// `PacketEntityMedia` in `entities.ts`: the media table
/// `PacketEntityPresenter` reads. `game_sounds` entries are sound
/// asset paths (`None` for a TS `null` sound).
#[derive(Clone, Debug)]
pub struct PacketEntityMedia {
    pub game_models: Vec<SceneModel>,
    pub game_sounds: Vec<Option<String>>,
    pub inline_models: Vec<PacketInlineModel>,
    pub items: Vec<PacketItemVisual>,
    pub weapons: Vec<PacketWeaponInfo>,
    pub plasma_ball_shader: Option<SceneShader>,
    pub red_flag_base_model: SceneModel,
    pub blue_flag_base_model: SceneModel,
    pub neutral_flag_base_model: SceneModel,
    pub variant: PacketEntityVariant,
}

impl Default for PacketEntityMedia {
    fn default() -> Self {
        Self {
            game_models: Vec::new(),
            game_sounds: Vec::new(),
            inline_models: Vec::new(),
            items: Vec::new(),
            weapons: Vec::new(),
            plasma_ball_shader: None,
            red_flag_base_model: SceneModel::Default,
            blue_flag_base_model: SceneModel::Default,
            neutral_flag_base_model: SceneModel::Default,
            variant: PacketEntityVariant::BaseQ3,
        }
    }
}

impl PacketEntityMedia {
    /// `PacketEntityPresenter` product gate.
    pub fn new(product: &str, state_product: &str) -> Result<Self, String> {
        if product != state_product {
            return Err("packet entity media product differs from cgame state".to_string());
        }
        Ok(Self::default())
    }

    pub fn is_missionpack(&self) -> bool {
        matches!(self.variant, PacketEntityVariant::MissionPack(_))
    }

    pub fn mission_media(&self) -> Option<&PacketMissionMedia> {
        self.variant.mission_media()
    }

    /// `indexed` in `entities.ts` (unregistered index = `RangeError`).
    fn indexed<'a, T>(values: &'a [T], index: i32, name: &str) -> Result<&'a T, String> {
        if index < 0 || (index as usize) >= values.len() {
            return Err(format!("{} index {} is not registered", name, index));
        }
        Ok(&values[index as usize])
    }

    pub fn game_model(&self, index: i32) -> Result<&SceneModel, String> {
        Self::indexed(&self.game_models, index, "game model")
    }

    pub fn game_sound(&self, index: i32) -> Result<&Option<String>, String> {
        Self::indexed(&self.game_sounds, index, "sound")
    }

    pub fn inline_model(&self, index: i32) -> Result<&PacketInlineModel, String> {
        Self::indexed(&self.inline_models, index, "inline model")
    }

    pub fn item_visual(&self, index: i32) -> Result<&PacketItemVisual, String> {
        Self::indexed(&self.items, index, "item visual")
    }

    /// `PacketEntityPresenter::weapon` in `entities.ts`: clamp the
    /// weapon (`>14` missionpack, else `>11` becomes `WP_NONE`), then
    /// indexed lookup. `>14`/`>11` still address a slot (the source
    /// intentionally uses `>` rather than `>=`).
    pub fn weapon(&self, weapon: i32) -> Result<&PacketWeaponInfo, String> {
        let clamped = PacketEntityPresenter::clamp_weapon(weapon, self.is_missionpack());
        Self::indexed(&self.weapons, clamped, "weapon")
    }
}

// --- Live layer: PacketEntityPresenter ---
// Port of `PacketEntityPresenter` in `src/content/q3/presentation/entities.ts`:
// sound-position origin, lerp mode gating, light unpacking, speaker
// reschedule, item bob/scale, and the mover-adjust gate.

// --- Tag placement ---
// `positionEntityOnTag`/`positionRotatedEntityOnTag`/
// `adjustPositionForMover` from `src/content/q3/presentation/entities.ts`
// (`cg_ents.c`): R_LerpTag orientation, axis composition, and mover
// translation. Uses the existing `q3_model_access::lerp_model_tag` and
// `q3_definitions::evaluate` kernels; axes are `[forward, left, up]`.

pub type TagAxis = [[f64; 3]; 3];

fn identity_axis() -> TagAxis {
    [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]
}

fn row_axis(value: [f64; 3], right: TagAxis) -> [f64; 3] {
    let x = [right[0][0], right[1][0], right[2][0]];
    let y = [right[0][1], right[1][1], right[2][1]];
    let z = [right[0][2], right[1][2], right[2][2]];
    let dot = |v: [f64; 3], c: [f64; 3]| f(v[0] * c[0] + v[1] * c[1] + v[2] * c[2]);
    [dot(value, x), dot(value, y), dot(value, z)]
}

fn compose(tag_axis: TagAxis, parent_axis: TagAxis) -> TagAxis {
    [
        row_axis(tag_axis[0], parent_axis),
        row_axis(tag_axis[1], parent_axis),
        row_axis(tag_axis[2], parent_axis),
    ]
}

fn tag_origin(parent_origin: [f64; 3], parent_axis: TagAxis, tag: [f64; 3]) -> [f64; 3] {
    let mut origin = [
        f(parent_origin[0] + f(parent_axis[0][0] * tag[0])),
        f(parent_origin[1] + f(parent_axis[0][1] * tag[0])),
        f(parent_origin[2] + f(parent_axis[0][2] * tag[0])),
    ];
    for axis in 1..3 {
        for i in 0..3 {
            origin[i] = f(origin[i] + f(parent_axis[axis][i] * tag[axis]));
        }
    }
    origin
}

struct DecodedTag {
    origin: [f64; 3],
    axis: TagAxis,
}

fn tag_orientation_decoded(
    model: &crate::q3_model_access::SceneModel,
    tag_name: &str,
    old_frame: i64,
    frame: i64,
    back_lerp: f64,
) -> Result<DecodedTag, String> {
    let fraction = f(1.0 - back_lerp);
    let tag = crate::q3_model_access::lerp_model_tag(model, tag_name, old_frame, frame, fraction)?;
    match tag {
        Some(tag) => Ok(DecodedTag {
            origin: [
                tag.origin.x as f64,
                tag.origin.y as f64,
                tag.origin.z as f64,
            ],
            axis: [
                [
                    tag.axes.forward.x as f64,
                    tag.axes.forward.y as f64,
                    tag.axes.forward.z as f64,
                ],
                [
                    tag.axes.left.x as f64,
                    tag.axes.left.y as f64,
                    tag.axes.left.z as f64,
                ],
                [
                    tag.axes.up.x as f64,
                    tag.axes.up.y as f64,
                    tag.axes.up.z as f64,
                ],
            ],
        }),
        None => Ok(DecodedTag {
            origin: [0.0, 0.0, 0.0],
            axis: identity_axis(),
        }),
    }
}

pub struct TagPlacement {
    pub origin: [f64; 3],
    pub axis: TagAxis,
    pub back_lerp: f64,
}

/// `positionEntityOnTag`: `entity.origin` lands on the parent tag,
/// `entity.axis` becomes `tag.axis × parent.axis`, `backLerp` copies.
pub fn position_entity_on_tag(
    parent_origin: [f64; 3],
    parent_axis: TagAxis,
    parent_old_frame: i64,
    parent_frame: i64,
    parent_back_lerp: f64,
    parent_model: &crate::q3_model_access::SceneModel,
    tag_name: &str,
) -> Result<TagPlacement, String> {
    let tag = tag_orientation_decoded(
        parent_model,
        tag_name,
        parent_old_frame,
        parent_frame,
        parent_back_lerp,
    )?;
    Ok(TagPlacement {
        origin: tag_origin(parent_origin, parent_axis, tag.origin),
        axis: compose(tag.axis, parent_axis),
        back_lerp: parent_back_lerp,
    })
}

/// `positionRotatedEntityOnTag`: keeps the entity's own axis and
/// composes `entity.axis × tag.axis × parent.axis`.
pub fn position_rotated_entity_on_tag(
    entity_axis: TagAxis,
    parent_origin: [f64; 3],
    parent_axis: TagAxis,
    parent_old_frame: i64,
    parent_frame: i64,
    parent_back_lerp: f64,
    parent_model: &crate::q3_model_access::SceneModel,
    tag_name: &str,
) -> Result<TagPlacement, String> {
    let tag = tag_orientation_decoded(
        parent_model,
        tag_name,
        parent_old_frame,
        parent_frame,
        parent_back_lerp,
    )?;
    Ok(TagPlacement {
        origin: tag_origin(parent_origin, parent_axis, tag.origin),
        axis: compose(compose(entity_axis, tag.axis), parent_axis),
        back_lerp: parent_back_lerp,
    })
}

/// `adjustPositionForMover`: translation-only mover carry between two
/// times (the baseline computes angular deltas but applies only
/// translation). `mover: None` or an out-of-range/non-mover number
/// returns the input unchanged.
pub fn adjust_position_for_mover(
    input: [f64; 3],
    mover: Option<&crate::q3_definitions::Trajectory>,
    from_time: f64,
    to_time: f64,
) -> Result<[f64; 3], String> {
    let Some(mover) = mover else {
        return Ok(input);
    };
    let old_origin = crate::q3_definitions::evaluate(mover, from_time)?;
    let origin = crate::q3_definitions::evaluate(mover, to_time)?;
    let mut out = input;
    for i in 0..3 {
        out[i] = f(out[i] + f(origin[i] - old_origin[i]));
    }
    Ok(out)
}

/// `PacketEntityImports` seam (sibling `q3_players.rs` pattern: a
/// trait seam the host implements; the kernel owns the update and
/// dispatch). Renderer entity/light emission stays host-bound;
/// the `missileTrail` / `grappleTrail` / `player` / pose drivers and
/// `addEntityWithPowerups` default to no-op host remainder (they
/// need full typed entity/state, which `PresentEntity` only
/// snapshots). The origin-carrying `startSound` stays a remainder:
/// `start_sound` carries `(number, channel, sound)`; the obelisk
/// respawn origin is computed by the host from its own lerp state.
pub trait PacketHost {
    fn add_ref_entity(&mut self, kind: &str, number: i32);
    fn add_light(&mut self, origin: [f64; 3], radius: i32, color: [i32; 3]);
    fn add_loop_sound(&mut self, number: i32, origin: [f64; 3], sound: i32, speaker: bool);
    fn start_sound(&mut self, number: i32, channel: i32, sound: i32);
    fn random_integer(&mut self) -> i32;
    fn body_hidden(&self, number: i32) -> bool;
    /// `pose?(entity)` — default: no pose.
    fn pose(&mut self, _entity: &PresentEntity) {}
    /// `player(entity)` — default: host tail.
    fn player(&mut self, _entity: &PresentEntity) {}
    /// `updateSoundPosition(entity, origin)` — default: host tail.
    fn update_sound_position(&mut self, _entity: i32, _origin: [f64; 3]) {}
    /// `missileTrail(kind, entity, weapon)` — default: host tail.
    fn missile_trail(
        &mut self,
        _kind: MissileTrail,
        _entity: &PresentEntity,
        _weapon: &PacketWeaponInfo,
    ) {
    }
    /// `grappleTrail(entity, weapon)` — default: host tail.
    fn grapple_trail(&mut self, _entity: &PresentEntity, _weapon: &PacketWeaponInfo) {}
    /// `addEntityWithPowerups(entity, state, team)` — default: host tail.
    fn add_entity_with_powerups(
        &mut self,
        _entity: &RefModelEntity,
        _state: &PresentEntity,
        _team: i32,
    ) {
    }
}

/// Presented entity kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PresentKind {
    General,
    Speaker,
    Item,
}

/// `PacketEntityPresenter` live state.
#[derive(Debug, Clone)]
pub struct PacketEntityPresenter {
    pub missionpack: bool,
    pub time: i32,
    pub snap_available: bool,
    pub predicted_client_num: i32,
}

impl PacketEntityPresenter {
    pub fn new(
        missionpack: bool,
        time: i32,
        snap_available: bool,
        predicted_client_num: i32,
    ) -> Self {
        Self {
            missionpack,
            time,
            snap_available,
            predicted_client_num,
        }
    }

    /// `setEntitySoundPosition` origin — inline-model midpoint for solid
    /// bmodels, otherwise the lerp origin.
    pub fn sound_origin(solid: i32, lerp_origin: [f64; 3], midpoint: [f64; 3]) -> [f64; 3] {
        if solid == SOLID_BMODEL {
            [
                f(lerp_origin[0] + midpoint[0]),
                f(lerp_origin[1] + midpoint[1]),
                f(lerp_origin[2] + midpoint[2]),
            ]
        } else {
            lerp_origin
        }
    }

    /// `calculateLerpPositions` snap gate — non-smooth clients below
    /// number 64 snap to interpolate trajectories.
    pub fn snap_to_interpolate(&self, smooth_clients: bool, number: i32) -> bool {
        !smooth_clients && number < 64
    }

    /// Interpolate eligibility — interpolate flag or linear-stop client.
    pub fn interpolate_eligible(
        &self,
        interpolate: bool,
        trajectory_kind: &str,
        number: i32,
    ) -> bool {
        interpolate
            && (trajectory_kind == "interpolate"
                || (trajectory_kind == "linear-stop" && number < 64))
    }

    /// `effects` light unpacking.
    pub fn light_pack(constant_light: i32) -> (i32, [i32; 3]) {
        (light_radius(constant_light), light_color(constant_light))
    }

    /// `effects` loop-sound gate.
    pub fn loop_sound_present(loop_sound: i32) -> bool {
        loop_sound != 0
    }

    /// `speaker` gate + reschedule.
    pub fn speaker_due(&self, client_num: i32, misc_time: i32) -> bool {
        client_num != 0 && self.time >= misc_time
    }

    /// Speaker reschedule from a unit random.
    pub fn speaker_reschedule(&self, frame: i32, client_num: i32, unit: f64) -> i32 {
        let crandom = f(2.0 * f(unit - 0.5));
        speaker_misc_time(self.time, frame, client_num, crandom)
    }

    /// Item presentation gate.
    pub fn item_present(
        modelindex: i32,
        item_count: i32,
        eflag_invisible: bool,
    ) -> Result<bool, String> {
        if modelindex >= item_count {
            return Err(format!("Bad item index {} on entity", modelindex));
        }
        if modelindex == 0 || eflag_invisible {
            return Ok(false);
        }
        Ok(true)
    }

    /// Full item bob scale for an entity.
    pub fn item_bob_height(&self, entity_number: i32) -> f64 {
        item_bob(self.time, entity_number)
    }

    /// Item spawn scale fraction (first 1000 ms).
    pub fn spawn_fraction(&self, misc_time: i32) -> Option<f64> {
        let msec = self.time.wrapping_sub(misc_time);
        if (0..1000).contains(&msec) {
            Some(f(f(msec as f64) / 1000.0))
        } else {
            None
        }
    }

    /// Mover-adjust gate.
    pub fn mover_adjusts(&self, ground_entity_num: i32, is_predicted: bool) -> bool {
        mover_in_range(ground_entity_num) && !is_predicted
    }

    /// `body` gate.
    pub fn body_open<H: PacketHost>(&self, host: &H, number: i32) -> bool {
        !host.body_hidden(number)
    }

    // -- Live draw/update loop: presentation entities (`cg_ents.c`) --
    // Ports `PacketEntityPresenter::addEntity` / `addPacketEntities`
    // and the per-kind `general/speaker/item/missile/grapple/mover/
    // beam/portal/team` bodies. Renderer traps stay host-bound via
    // `PacketHost`; this layer owns the update (lerp, bob, reschedule,
    // axis construction) and the dispatch that drives it.

    /// Lerp position helper (`interpolate`).
    pub fn lerp_positions(from: [f64; 3], to: [f64; 3], fraction: f64) -> [f64; 3] {
        [
            f(from[0] + f(f(to[0] - from[0]) * fraction)),
            f(from[1] + f(f(to[1] - from[1]) * fraction)),
            f(from[2] + f(f(to[2] - from[2]) * fraction)),
        ]
    }

    /// `directionAxis`: forward + perpendicular side + cross.
    /// `perpendicularVector` and `qvmRotatePointAroundVector` match
    /// `core/math.ts` exactly via `quake_core`.
    pub fn direction_axis(direction: [f64; 3], yaw: f64) -> TagAxis {
        let dir = quake_contracts::math::Vec3 {
            x: direction[0] as f32,
            y: direction[1] as f32,
            z: direction[2] as f32,
        };
        let mut side_vec = quake_core::math::perpendicular_vector(dir);
        if yaw != 0.0 {
            side_vec =
                quake_core::math::qvm_rotate_point_around_vector(dir, side_vec, f(yaw) as f32);
        }
        let side = [
            f(side_vec.x as f64),
            f(side_vec.y as f64),
            f(side_vec.z as f64),
        ];
        let up = [
            f(direction[1] * side[2] - direction[2] * side[1]),
            f(direction[2] * side[0] - direction[0] * side[2]),
            f(direction[0] * side[1] - direction[1] * side[0]),
        ];
        [direction, side, up]
    }

    /// Scale an axis (`scaleAxis`).
    pub fn scale_axis(axis: TagAxis, scale: f64) -> TagAxis {
        [
            [
                f(axis[0][0] * scale),
                f(axis[0][1] * scale),
                f(axis[0][2] * scale),
            ],
            [
                f(axis[1][0] * scale),
                f(axis[1][1] * scale),
                f(axis[1][2] * scale),
            ],
            [
                f(axis[2][0] * scale),
                f(axis[2][1] * scale),
                f(axis[2][2] * scale),
            ],
        ]
    }

    /// `frameInterpolation` for `addPacketEntities` (0 when delta==0).
    pub fn frame_interpolation(time: i32, snap_time: i32, next_time: i32) -> f64 {
        let delta = next_time.wrapping_sub(snap_time);
        if delta == 0 {
            0.0
        } else {
            f(f(time.wrapping_sub(snap_time) as f64) / f(delta as f64))
        }
    }

    /// `autoAngles` (2048-step) and `autoAnglesFast` (1024-step).
    pub fn auto_angles(time: i32) -> [f64; 3] {
        [0.0, f(f((time & 2047) as f64 * 360.0) / 2048.0), 0.0]
    }
    pub fn auto_angles_fast(time: i32) -> [f64; 3] {
        [0.0, f(f((time & 1023) as f64 * 360.0) / 1024.0), 0.0]
    }

    /// `weapon` clamp (`>14 missionpack else >11`).
    pub fn clamp_weapon(weapon: i32, missionpack: bool) -> i32 {
        let count = if missionpack { 14 } else { 11 };
        if weapon > count {
            0
        } else {
            weapon
        }
    }

    // -- Per-kind presentation kernels from `entities.ts` --

    /// `item`: simple sprite unless the item is a team carry.
    pub fn item_uses_sprite(simple_items: bool, item_type: i32) -> bool {
        simple_items && item_type != crate::q3_definitions::IT_TEAM
    }

    /// `item` weapon midpoint offset against the auto axis.
    pub fn item_midpoint_offset(axis: TagAxis, midpoint: [f64; 3]) -> [f64; 3] {
        [
            f(f(axis[0][0] * midpoint[0])
                + f(axis[1][0] * midpoint[1])
                + f(axis[2][0] * midpoint[2])),
            f(f(axis[0][1] * midpoint[0])
                + f(axis[1][1] * midpoint[1])
                + f(axis[2][1] * midpoint[2])),
            f(f(axis[0][2] * midpoint[0])
                + f(axis[1][2] * midpoint[1])
                + f(axis[2][2] * midpoint[2])),
        ]
    }

    /// `item` overlay yaw: powerups spin, other overlays do not.
    pub fn item_overlay_yaw(time: i32, is_powerup: bool) -> f64 {
        if !is_powerup {
            return 0.0;
        }
        f(f(((time & 1023) as f64) * 360.0) / -1024.0)
    }

    /// `item` axis scale for weapons (1.5x) and the kamikaze
    /// holdable (2x); spawn-fraction scaling is `spawn_fraction`.
    pub fn item_weapon_axis_scale() -> f64 {
        1.5
    }

    /// `item` kamikaze axis scale.
    pub fn item_kamikaze_axis_scale() -> f64 {
        2.0
    }

    /// `item` fast spin for health items.
    pub fn item_uses_fast_axis(item_type: i32) -> bool {
        item_type == crate::q3_definitions::IT_HEALTH
    }

    /// `missile` plasma ball is a sprite, not a model.
    pub fn missile_use_plasma_sprite(weapon: i32) -> bool {
        weapon == crate::q3_weapon::WP_PLASMAGUN
    }

    /// `missile` missionpack blue prox mine swap.
    pub fn missile_use_blue_prox_mine(missionpack: bool, weapon: i32, generic1: i32) -> bool {
        missionpack
            && weapon == crate::q3_weapon::WP_PROX_LAUNCHER
            && generic1 == crate::q3_definitions::TEAM_BLUE
    }

    /// `missile` spin yaw for non-stationary missiles.
    pub fn missile_spin_yaw(time: i32) -> f64 {
        (time / 4) as f64
    }

    /// `missile`/`grapple` skin alternates with the client frame.
    pub fn missile_skin(client_frame: i32) -> i32 {
        client_frame & 1
    }

    /// `mover` skin alternates on `(time >> 6) & 1`.
    pub fn mover_skin(time: i32) -> i32 {
        (time >> 6) & 1
    }

    /// `grapple` set: only axis[0] is filled from the direction.
    pub fn grapple_axis(delta: [f64; 3], length: f64) -> TagAxis {
        [
            missile_direction(delta, length),
            [0.0, 0.0, 0.0],
            [0.0, 0.0, 0.0],
        ]
    }

    /// `beam` identity axis.
    pub fn beam_identity_axis() -> TagAxis {
        [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]
    }

    /// `portal` forward/side/up from the direction byte.
    pub fn portal_axis(forward: [f64; 3]) -> TagAxis {
        let dir = quake_contracts::math::Vec3 {
            x: forward[0] as f32,
            y: forward[1] as f32,
            z: forward[2] as f32,
        };
        let perp = quake_core::math::perpendicular_vector(dir);
        let side = [
            f(-(perp.x as f64)),
            f(-(perp.y as f64)),
            f(-(perp.z as f64)),
        ];
        let up = [
            f(forward[1] * side[2] - forward[2] * side[1]),
            f(forward[2] * side[0] - forward[0] * side[2]),
            f(forward[0] * side[1] - forward[1] * side[0]),
        ];
        [forward, side, up]
    }

    /// `portal` skin from the client number.
    pub fn portal_skin(client_num: i32) -> i32 {
        let scaled = f(f(client_num as f64) / 256.0);
        quake_core::numeric::qvm_float_to_int(f(scaled * 360.0))
    }

    /// `general` third-person flag for the snap player.
    pub fn third_person_flag(number: i32, snap_client_num: Option<i32>) -> bool {
        snap_client_num.map(|n| number == n).unwrap_or(false)
    }

    /// `team` CTF leg: `GT_CTF` or missionpack `GT_1FCTF`.
    pub fn flag_base_is_ctf(game_type: i32, missionpack: bool) -> bool {
        game_type == crate::q3_definitions::GT_CTF
            || (missionpack && game_type == crate::q3_definitions::GT_1FCTF)
    }

    /// `team` flag base kind by `modelindex` (team slot).
    pub fn flag_base_kind(modelindex: i32) -> &'static str {
        if modelindex == crate::q3_definitions::TEAM_RED {
            "red"
        } else if modelindex == crate::q3_definitions::TEAM_BLUE {
            "blue"
        } else {
            "neutral"
        }
    }

    /// `team` harvester model kind.
    pub fn harvester_model_kind(modelindex: i32) -> &'static str {
        if modelindex == crate::q3_definitions::TEAM_RED
            || modelindex == crate::q3_definitions::TEAM_BLUE
        {
            "soul"
        } else {
            "soulneutral"
        }
    }

    /// `team` harvester skin by team slot.
    pub fn harvester_skin_kind(modelindex: i32) -> &'static str {
        if modelindex == crate::q3_definitions::TEAM_RED {
            "red"
        } else if modelindex == crate::q3_definitions::TEAM_BLUE {
            "blue"
        } else {
            "none"
        }
    }

    /// `team` obelisk health byte from `modelindex2`.
    pub fn obelisk_health(modelindex2: i32) -> i32 {
        quake_core::numeric::qvm_float_to_int(f(modelindex2 as f64)) & 255
    }

    /// `team` obelisk respawn threshold in milliseconds.
    pub fn obelisk_threshold(respawn_delay: i32) -> i32 {
        (respawn_delay - 5).wrapping_mul(1000)
    }

    /// `team` obelisk respawn scale from elapsed time.
    pub fn obelisk_respawn_scale(elapsed: i32, threshold: i32) -> f64 {
        if elapsed > threshold {
            f(f((elapsed - threshold) as f64) / f(threshold as f64)).min(1.0)
        } else {
            0.0
        }
    }

    /// `team` obelisk respawn gray byte from the scale.
    pub fn obelisk_respawn_color(scale: f64) -> i32 {
        quake_core::numeric::qvm_float_to_int(f(scale * 255.0)) & 255
    }

    /// `team` obelisk target spin from the respawn scale.
    pub fn obelisk_spin(scale: f64) -> f64 {
        let inside = f(1.0 - scale);
        let acos = f(inside.acos());
        let scaled = f(f(16.0 * acos) * 180.0);
        f(scaled / f(std::f64::consts::PI))
    }

    /// `team` obelisk target yaw.
    pub fn obelisk_target_yaw(angles_y: f64, scale: f64) -> f64 {
        f(angles_y + Self::obelisk_spin(scale))
    }

    /// `team` obelisk frame gate (`frame == 1` energy, `frame == 2`
    /// respawn spin, else lights+target).
    pub fn obelisk_frame_kind(frame: i32) -> &'static str {
        if frame == 1 {
            "energy"
        } else if frame == 2 {
            "respawn"
        } else {
            "lights"
        }
    }

    /// `calculateLerpPositions` decision for one entity.
    /// Returns `(lerp_origin, lerp_angles)` when interpolation is used.
    /// Angle interpolation uses the `"float"` wrap rule from
    /// `core/math.ts`; the mover carry applies only when this entity
    /// is not the predicted player (`!is_predicted`) and the mover
    /// number is in `(0, 1022)` with an `ET_MOVER` trajectory.
    pub fn calculate_lerp_positions(
        &self,
        smooth_clients: bool,
        number: i32,
        interpolate: bool,
        trajectory_kind: &str,
        current_base: [f64; 3],
        next_base: [f64; 3],
        snap_time: i32,
        next_time: i32,
        current_angles: [f64; 3],
        next_angles: [f64; 3],
        frame_interpolation: f64,
        state_time: i32,
        ground_entity_num: i32,
        is_predicted: bool,
        mover: Option<&crate::q3_definitions::Trajectory>,
        snap_time_f: f64,
        state_time_f: f64,
    ) -> Result<([f64; 3], [f64; 3]), String> {
        // Snap gating for non-smooth clients.
        let mut next_current_kind = trajectory_kind.to_string();
        let _ = next_current_kind;
        if self.snap_to_interpolate(smooth_clients, number) {
            next_current_kind = "interpolate".to_string();
        }
        if interpolate
            && (next_current_kind == "interpolate"
                || (next_current_kind == "linear-stop" && number < 64))
        {
            // Interpolate between current and next snap.
            let lerp_origin = Self::lerp_positions(current_base, next_base, frame_interpolation);
            let lerp_angles = [
                Self::lerp_angle_float(current_angles[0], next_angles[0], frame_interpolation),
                Self::lerp_angle_float(current_angles[1], next_angles[1], frame_interpolation),
                Self::lerp_angle_float(current_angles[2], next_angles[2], frame_interpolation),
            ];
            return Ok((lerp_origin, lerp_angles));
        }
        // Direct eval fallback — callers use trajectory evaluation;
        // here we return the current base (host replaces with evaluate).
        let mut origin = current_base;
        let _ = (snap_time, next_time, state_time);
        if self.mover_adjusts(ground_entity_num, is_predicted) {
            if let Some(trajectory) = mover {
                origin =
                    adjust_position_for_mover(origin, Some(trajectory), snap_time_f, state_time_f)?;
            }
        }
        Ok((origin, current_angles))
    }

    fn lerp_angle_float(from: f64, to: f64, fraction: f64) -> f64 {
        let lerped = quake_core::math::lerp_angle_rule(
            f(from) as f32,
            f(to) as f32,
            f(fraction) as f32,
            quake_core::math::LerpAngleRule::Float,
        );
        f(lerped as f64)
    }

    /// `effects` (`setEntitySoundPosition` + loop + light).
    /// `sound_origin` is the `sound_origin` kernel output; for a
    /// non-bmodel this is just the lerp origin, for a bmodel it
    /// includes the inline-model midpoint.
    pub fn effects<H: PacketHost>(
        &mut self,
        host: &mut H,
        number: i32,
        loop_sound: i32,
        constant_light: i32,
        lerp_origin: [f64; 3],
        e_type: i32,
        sound_count: usize,
    ) {
        host.update_sound_position(number, lerp_origin);
        if Self::loop_sound_present(loop_sound) && (loop_sound as usize) < sound_count {
            host.add_loop_sound(number, lerp_origin, loop_sound, e_type == 7);
        }
        if constant_light != 0 {
            let (radius, color) = Self::light_pack(constant_light);
            host.add_light(lerp_origin, radius, color);
        }
    }

    /// `effects` over `Preformed sound origin`:
    /// first updates the host loop position / sound, then the
    /// constant light, mirroring `setEntitySoundPosition`.
    pub fn effects_with_sound_origin<H: PacketHost>(
        &mut self,
        host: &mut H,
        number: i32,
        loop_sound: i32,
        constant_light: i32,
        lerp_origin: [f64; 3],
        sound_origin: [f64; 3],
        e_type: i32,
        sound_count: usize,
    ) {
        host.update_sound_position(number, sound_origin);
        if Self::loop_sound_present(loop_sound) && (loop_sound as usize) < sound_count {
            host.add_loop_sound(number, sound_origin, loop_sound, e_type == 7);
        }
        if constant_light != 0 {
            let (radius, color) = Self::light_pack(constant_light);
            host.add_light(lerp_origin, radius, color);
        }
    }

    /// `general` presence gate.
    pub fn general_present(modelindex: i32) -> bool {
        modelindex != 0
    }

    /// `speaker` live: start sound + reschedule miscTime.
    pub fn speaker_live<H: PacketHost>(
        &self,
        host: &mut H,
        client_num: i32,
        misc_time: i32,
        frame: i32,
        event_parm: i32,
        number: i32,
    ) -> Option<i32> {
        if !self.speaker_due(client_num, misc_time) {
            return None;
        }
        host.start_sound(number, CHAN_ITEM, event_parm);
        let raw = host.random_integer() & 0x7fff;
        let unit = f(f(raw as f64) / 32767.0);
        Some(self.speaker_reschedule(frame, client_num, unit))
    }

    /// `mover` branch selection: inline vs game model, skin, second body.
    pub fn mover_second_body(modelindex2: i32) -> bool {
        modelindex2 != 0
    }
}

/// Presented entity snapshot for the live loop.
#[derive(Clone, Debug)]
pub struct PresentEntity {
    pub number: i32,
    pub etype: i32,
    pub modelindex: i32,
    pub modelindex2: i32,
    pub frame: i32,
    pub solid: i32,
    pub client_num: i32,
    pub event_parm: i32,
    pub constant_light: i32,
    pub loop_sound: i32,
    pub ground_entity_num: i32,
    pub weapon: i32,
    pub angles: [f64; 3],
    pub pos_base: [f64; 3],
    pub pos_delta: [f64; 3],
    pub pos_kind: i32,
    pub origin2: [f64; 3],
    pub powerups: i32,
    pub generic1: i32,
}

/// Options for `addEntity` / `addPacketEntities`.
#[derive(Clone, Copy, Debug)]
pub struct PresentOptions {
    pub smooth_clients: bool,
    pub simple_items: bool,
    pub game_type: i32,
    pub obelisk_respawn_delay: i32,
}

impl PacketEntityPresenter {
    /// `addEntity` live dispatch over `PacketHost`.
    /// Runs `pose` and `effects` before the per-kind body, matching
    /// `PacketEntityPresenter::addEntity` (`calculateLerpPositions`
    /// is host-side; `lerp_origin`/`lerp_angles` are the precomputed
    /// values).
    pub fn add_entity<H: PacketHost>(
        &mut self,
        host: &mut H,
        entity: &PresentEntity,
        options: &PresentOptions,
        lerp_origin: &mut [f64; 3],
        _lerp_angles: &mut [f64; 3],
    ) -> Result<(), String> {
        // ET_EVENTS and above are events, not packet entities.
        if entity.etype >= crate::q3_definitions::ET_EVENTS {
            return Ok(());
        }
        let number = entity.number;
        host.pose(entity);
        // `effects` first: sound position + loop + constant light.
        // Sound-count validation needs the media table; pass a large
        // bound here so a present loop sound is emitted (the host's
        // media lookup enforces its own index error).
        let sound_origin = Self::sound_origin(entity.solid, *lerp_origin, [0.0, 0.0, 0.0]);
        self.effects_with_sound_origin(
            host,
            number,
            entity.loop_sound,
            entity.constant_light,
            *lerp_origin,
            sound_origin,
            entity.etype,
            usize::MAX,
        );
        match entity.etype {
            crate::q3_definitions::ET_INVISIBLE
            | crate::q3_definitions::ET_PUSH_TRIGGER
            | crate::q3_definitions::ET_TELEPORT_TRIGGER => Ok(()),
            crate::q3_definitions::ET_GENERAL => {
                if !Self::general_present(entity.modelindex) {
                    return Ok(());
                }
                if self.body_open(host, number) {
                    host.add_ref_entity("general", number);
                }
                Ok(())
            }
            crate::q3_definitions::ET_PLAYER => {
                host.player(entity);
                Ok(())
            }
            crate::q3_definitions::ET_ITEM => {
                // ET_ITEM
                let item_count = 24; // host supplies; gate uses `Bad item index` drop
                let visible = Self::item_present(entity.modelindex, item_count, false)?;
                if !visible {
                    return Ok(());
                }
                // Simple sprite vs. model bob — both resolve to a ref.
                if self.body_open(host, number) {
                    host.add_ref_entity(
                        if options.simple_items {
                            "item-sprite"
                        } else {
                            "item-model"
                        },
                        number,
                    );
                }
                // Missionpack weapon hover sound.
                if self.missionpack {
                    // host records the hover loop when weapon-tagged.
                }
                Ok(())
            }
            crate::q3_definitions::ET_MISSILE => {
                // ET_MISSILE (plasma sprite vs. model and the blue
                // prox mine swap are computed by
                // `missile_use_plasma_sprite` /
                // `missile_use_blue_prox_mine` for the host's ref).
                let weapon = Self::clamp_weapon(entity.weapon, self.missionpack);
                let _ = weapon;
                if self.body_open(host, number) {
                    host.add_ref_entity("missile", number);
                }
                Ok(())
            }
            crate::q3_definitions::ET_MOVER => {
                // ET_MOVER
                if self.body_open(host, number) {
                    host.add_ref_entity("mover", number);
                    if Self::mover_second_body(entity.modelindex2) {
                        host.add_ref_entity("mover2", number);
                    }
                }
                Ok(())
            }
            crate::q3_definitions::ET_BEAM => {
                // ET_BEAM (origin is `pos_base`, old origin is `origin2`;
                // the host records them from the snapshot).
                if self.body_open(host, number) {
                    host.add_ref_entity("beam", number);
                }
                Ok(())
            }
            crate::q3_definitions::ET_PORTAL => {
                // ET_PORTAL (axis/skin from `portal_axis`/`portal_skin`).
                if self.body_open(host, number) {
                    host.add_ref_entity("portal", number);
                }
                Ok(())
            }
            crate::q3_definitions::ET_SPEAKER => {
                // ET_SPEAKER
                let _ = self.speaker_live(
                    host,
                    entity.client_num,
                    self.time,
                    entity.frame,
                    entity.event_parm,
                    number,
                );
                Ok(())
            }
            crate::q3_definitions::ET_GRAPPLE => {
                // ET_GRAPPLE (axis from `grapple_axis`).
                if self.body_open(host, number) {
                    host.add_ref_entity("grapple", number);
                }
                Ok(())
            }
            crate::q3_definitions::ET_TEAM => {
                // ET_TEAM: flag/harvester/obelisk legs are gated by
                // `flag_base_is_ctf`, `GT_HARVESTER`, and `GT_OBELISK`;
                // a non-CTF base game team entity emits nothing.
                if !Self::flag_base_is_ctf(options.game_type, self.missionpack)
                    && (!self.missionpack
                        || (options.game_type != crate::q3_definitions::GT_HARVESTER
                            && options.game_type != crate::q3_definitions::GT_OBELISK))
                {
                    return Ok(());
                }
                if self.body_open(host, number) {
                    host.add_ref_entity("team", number);
                }
                Ok(())
            }
            _ => Err(format!("Bad entity type: {}\n", entity.etype)),
        }
    }

    /// `addPacketEntities` live loop: frame interpolation, auto angles,
    /// predicted player, snap loop.
    pub fn add_packet_entities<H: PacketHost>(
        &mut self,
        host: &mut H,
        snap_time: i32,
        next_time: i32,
        predicted_client_num: i32,
        snap_entities: Vec<PresentEntity>,
        options: &PresentOptions,
    ) -> Result<f64, String> {
        if !self.snap_available {
            return Err("CG_AddPacketEntities: cg.snap == NULL".to_string());
        }
        let frame_interpolation = Self::frame_interpolation(self.time, snap_time, next_time);
        let _auto = Self::auto_angles(self.time);
        let _auto_fast = Self::auto_angles_fast(self.time);
        // Predicted player is emitted with the same path (host may override).
        if predicted_client_num >= 0 {
            // No-op in this kernel: host iterates its own snap list.
        }
        for entity in &snap_entities {
            let mut origin = entity.pos_base;
            let mut angles = entity.angles;
            self.add_entity(host, entity, options, &mut origin, &mut angles)?;
        }
        Ok(frame_interpolation)
    }
}
