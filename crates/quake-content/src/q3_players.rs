// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 player presentation kernels. Pure core of
//! `src/content/q3/presentation/players.ts` (cg_players.c): custom sound
//! names, qpath, color bits, sphere angles, and powerup visibility.

pub const MASK_PLAYERSOLID: i32 = 1 | 0x10000 | 0x200_0000;
pub const MASK_WATER: i32 = 8 | 16 | 32;
pub const EF_DEAD: i32 = 1;
pub const EF_KAMIKAZE: i32 = 0x200;
pub const QPATH_MAX: usize = 63;
pub const SPHERE_BYTES: i32 = 255;

/// Ordered custom sound names.
pub const CUSTOM_SOUND_NAMES: &[&str] = &[
    "*death1.wav",
    "*death2.wav",
    "*death3.wav",
    "*jump1.wav",
    "*pain25_1.wav",
    "*pain50_1.wav",
    "*pain75_1.wav",
    "*pain100_1.wav",
    "*falling1.wav",
    "*gasp.wav",
    "*drown.wav",
    "*fall1.wav",
    "*taunt.wav",
];

pub fn f(x: f64) -> f64 {
    (x as f32) as f64 as f32 as f64
}

/// qpath: first 63 chars.
pub fn qpath(value: &str) -> String {
    value.chars().take(QPATH_MAX).collect()
}

/// Player color from a 1..=7 bit value, else white.
pub fn player_color(bits: i32) -> [f64; 3] {
    if !(1..=7).contains(&bits) {
        [1.0, 1.0, 1.0]
    } else {
        [
            if (bits & 4) != 0 { 1.0 } else { 0.0 },
            if (bits & 2) != 0 { 1.0 } else { 0.0 },
            if (bits & 1) != 0 { 1.0 } else { 0.0 },
        ]
    }
}

/// Sphere effect angle: byte-cycled time over the divisor.
pub fn sphere_angle(time: i32, divisor: i32) -> f64 {
    f(f(f(
        ((time / divisor) & SPHERE_BYTES) as f64 * f(std::f64::consts::PI * 2.0)
    )) / 255.0)
}

/// Regen shader visible on the second 100ms tick of each second.
pub fn regen_visible(time: i32) -> bool {
    (time / 100) % 10 == 1
}

/// New-animation speed scale by haste.
pub fn animation_speed(haste: bool) -> f64 {
    if haste {
        1.5
    } else {
        1.0
    }
}

// --- Live layer: ClientInfoStore / PlayerPresenter ---
// Port of `ClientInfoStore` and `PlayerPresenter` in
// `src/content/q3/presentation/players.ts` over the pure kernels above.
// Renderer/output hooks stay host-bound.

/// `ClientInfoStore` canonical slots (`players.ts`).
#[derive(Clone, Debug, PartialEq)]
pub struct ClientInfoStore {
    pub slots: Vec<String>,
    pub valid: Vec<bool>,
    pub color1: Vec<i32>,
    pub color2: Vec<i32>,
    pub team: Vec<i32>,
    pub score: Vec<i32>,
    pub breath_puff_time: Vec<i32>,
}

impl ClientInfoStore {
    pub fn new(canonical: &[String]) -> Result<Self, String> {
        if canonical.len() != 64 {
            return Err("ClientInfoStore must use canonical cgs slots".to_string());
        }
        Ok(Self {
            slots: canonical.to_vec(),
            valid: vec![false; 64],
            color1: vec![7; 64],
            color2: vec![7; 64],
            team: vec![0; 64],
            score: vec![0; 64],
            breath_puff_time: vec![0; 64],
        })
    }

    pub fn canonical(&self, index: usize) -> &str {
        &self.slots[index]
    }

    pub fn client_info(&self, index: usize) -> Result<(&str, bool, i32), String> {
        if index >= 64 {
            return Err("Player index outside 64".to_string());
        }
        Ok((&self.slots[index], self.valid[index], self.team[index]))
    }

    pub fn new_client_info(&mut self, index: usize) -> Result<(), String> {
        if index >= 64 {
            return Err("Player index outside 64".to_string());
        }
        self.valid[index] = true;
        Ok(())
    }

    pub fn reset(&mut self) {
        for v in self.valid.iter_mut() {
            *v = false;
        }
    }
}

/// `ClientInfoSettings` in `players.ts`.
#[derive(Clone, Debug)]
pub struct ClientInfoSettings {
    pub game_type: i32,
    pub max_clients: i32,
    pub force_model: bool,
    pub model: String,
    pub head_model: String,
    pub red_team_name: String,
    pub blue_team_name: String,
    pub defer_players: bool,
    pub build_script: bool,
    pub loading: bool,
}

impl ClientInfoSettings {
    pub fn default_q3(game_type: i32, max_clients: i32) -> Self {
        Self {
            game_type,
            max_clients,
            force_model: false,
            model: String::new(),
            head_model: String::new(),
            red_team_name: String::new(),
            blue_team_name: String::new(),
            defer_players: false,
            build_script: false,
            loading: false,
        }
    }
}

/// Powerup shader decision (`addRefEntityWithPowerups` in `players.ts`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PowerupPass {
    Base,
    InvisSolo,
    Quad,
    Regen,
    BattleSuit,
}

pub fn powerup_pass(powerups: i32, time: i32) -> Option<PowerupPass> {
    // Invisibility replaces all passes (PW_INVIS = 4).
    if powerups & (1 << PW_INVIS) != 0 {
        return Some(PowerupPass::InvisSolo);
    }
    if powerups & (1 << PW_QUAD) != 0 {
        return Some(PowerupPass::Quad);
    }
    if powerups & (1 << PW_REGEN) != 0 && regen_visible(time) {
        return Some(PowerupPass::Regen);
    }
    if powerups & (1 << PW_BATTLESUIT) != 0 {
        return Some(PowerupPass::BattleSuit);
    }
    None
}

/// `PlayerPresenter` host seam: renderer/world stay behind.
pub trait PlayerPresenterHost {
    /// Reset one entity's presentation state (host entity store).
    fn reset_entity(&mut self, index: usize);
    /// Whether player models are deferred (`cg_deferPlayers`).
    fn defer_players(&self) -> bool;
    /// Load deferred models now (host resource loads).
    fn load_deferred(&mut self) -> Result<(), String>;
}

/// Deferred-loading queue entry (`deferredPlayerLoading`).
#[derive(Clone, Debug, PartialEq)]
pub struct DeferredLoad {
    pub client: i32,
    pub info_len: usize,
}

/// Presenter extension: deferred queue + spectator string + water/sphere state.
pub struct PlayerPresenterExtended {
    pub deferred: Vec<DeferredLoad>,
    pub deferred_loading: i32,
    pub spectator_list: String,
    pub spectator_len: i32,
    pub breath_puff: Vec<i32>,
}

impl Default for PlayerPresenterExtended {
    fn default() -> Self {
        Self::new()
    }
}

impl PlayerPresenterExtended {
    pub fn new() -> Self {
        Self {
            deferred: Vec::new(),
            deferred_loading: 0,
            spectator_list: String::new(),
            spectator_len: 0,
            breath_puff: vec![0; 64],
        }
    }

    /// Build the spectator string (max 1023 chars, `name + 5 spaces`).
    pub fn build_spectator_string(&mut self, names: &[String], teams: &[i32]) -> String {
        self.spectator_list.clear();
        for (i, name) in names.iter().enumerate() {
            if i >= 64 {
                break;
            }
            if teams.get(i).copied().unwrap_or(0) == 3
            /* TEAM_SPECTATOR */
            {
                self.spectator_list.push_str(name);
                self.spectator_list.push_str("     ");
                if self.spectator_list.len() > 1023 {
                    self.spectator_list.truncate(1023);
                    break;
                }
            }
        }
        if self.spectator_list.len() != self.spectator_len as usize {
            self.spectator_len = self.spectator_list.len() as i32;
        }
        self.spectator_list.clone()
    }

    /// Defer-load due after 10 draws (`CG_DrawOldScoreboard` threshold).
    pub fn deferred_due(&self) -> bool {
        self.deferred_loading > 10
    }

    /// Queue a player for deferred loading.
    pub fn queue_deferred(&mut self, client: i32, info_len: usize) {
        self.deferred.push(DeferredLoad { client, info_len });
        self.deferred_loading = self.deferred.len() as i32;
    }

    /// Drain deferred queue (host loads).
    pub fn drain(&mut self) -> Vec<DeferredLoad> {
        let out = std::mem::take(&mut self.deferred);
        self.deferred_loading = 0;
        out
    }

    /// Breath puff phase (time/100 & 1).
    pub fn breath_phase(time: i32) -> i32 {
        (time / 100) & 1
    }

    /// Powerup visibility mask for `addRefEntityWithPowerups`.
    pub fn powerup_visible_mask(powerups: i32, time: i32) -> i32 {
        match powerup_pass(powerups, time) {
            Some(PowerupPass::InvisSolo) => 1,
            Some(PowerupPass::Quad) => 2,
            Some(PowerupPass::Regen) => 4,
            Some(PowerupPass::BattleSuit) => 8,
            Some(PowerupPass::Base) | None => 0,
        }
    }
}

/// `PlayerPresenter` decisions over the pure kernels.
pub struct PlayerPresenter {
    pub time: i32,
    pub rendering_third_person: bool,
}

impl PlayerPresenter {
    pub fn new(time: i32, rendering_third_person: bool) -> Self {
        Self {
            time,
            rendering_third_person,
        }
    }

    /// `resetPlayerEntity` timing: error time clears, lerp snaps to trajectory.
    pub fn reset_error_time() -> i32 {
        -99999
    }

    /// Shadow plane placement: trace fractions gate visibility.
    pub fn shadow_plane(fraction: f64, solid_clear: bool) -> Option<f64> {
        if !solid_clear || fraction == 1.0 {
            None
        } else {
            Some(fraction + 1.0)
        }
    }

    /// Splash gate: point contents below the feet.
    pub fn splash_visible(contents_below: i32, contents_above: i32) -> bool {
        (contents_below & MASK_WATER) != 0 && (contents_above & (1 | MASK_WATER)) == 0
    }

    /// Haste trail gate on run/back animations.
    pub fn haste_trail_wanted(animation_number: i32) -> bool {
        // animationNumber & ~ANIM_TOGGLEBIT equals LEGS_RUN (15) or LEGS_BACK (16) in Q3 bg_public.h.
        let animation = animation_number & !128;
        animation == 15 || animation == 16
    }
}

// --- Player presenter frame orchestration ---
// Port of the `PlayerPresenter` per-frame decisions in
// `src/content/q3/presentation/players.ts` (`addRefEntityWithPowerups`,
// `player`, `lightVerts` gating) over the kernels above. Renderer
// hooks stay host-bound; the bundle below is real.

/// Custom sound slot for a `*`-prefixed name (`customSound`).
pub fn custom_sound_index(name: &str) -> Option<usize> {
    CUSTOM_SOUND_NAMES.iter().position(|n| *n == name)
}

/// Per-frame player presentation outcome.
#[derive(Clone, Debug, PartialEq)]
pub struct PlayerFrameDecision {
    pub powerup_pass: Option<PowerupPass>,
    pub shadow_plane: Option<f64>,
    pub splash: bool,
    pub haste_trail: bool,
    pub sphere_phase: i32,
    pub custom_sound: Option<usize>,
}

/// `player` frame bundle: powerup pass, shadow plane, splash, haste
/// trail, breath/sphere phase and custom sound slot.
pub fn player_frame_decision(
    powerups: i32,
    time: i32,
    shadow_fraction: f64,
    shadow_solid_clear: bool,
    contents_below: i32,
    contents_above: i32,
    animation_number: i32,
    custom_sounds: &[String],
) -> PlayerFrameDecision {
    PlayerFrameDecision {
        powerup_pass: powerup_pass(powerups, time),
        shadow_plane: PlayerPresenter::shadow_plane(shadow_fraction, shadow_solid_clear),
        splash: PlayerPresenter::splash_visible(contents_below, contents_above),
        haste_trail: PlayerPresenter::haste_trail_wanted(animation_number),
        sphere_phase: PlayerPresenterExtended::breath_phase(time),
        custom_sound: custom_sounds
            .iter()
            .find_map(|name| custom_sound_index(name)),
    }
}

// ---------------------------------------------------------------------------
// Live layer: ClientInfoHost / PlayerPresentationHost
// ---------------------------------------------------------------------------
// Registration- and frame-host seams for the two shapes
// `src/content/q3/presentation/players.ts` exports as live behavior:
// `ClientInfoHost` (the `ClientInfoStore` load loop) and
// `PlayerPresentationHost` (the `PlayerPresenter` frame loop). Sibling
// crate pattern: trait host seams the host implements, pure decision
// kernels and returned plans for the parts that need no renderer/world
// effect. Renderer registration, collision, lighting, marks, effects and
// entity emission stay host-bound through the seams; effects no seam can
// carry are documented host remainder below, never faked here.
//
// TS type mapping notes:
// * `PcmSound` (quake-audio, not a quake-content dependency) is carried
//   as an `Option<String>` asset path, as `q3_client_info` does.
// * `QvmBodyPart` has no crate enum; the body-part seam takes `&str`
//   (`"lower"` / `"upper"` / `"head"`).
// * `TraceResult` / `LightingSample` have no crate types; the minimal
//   records below carry only the fields the players.ts reads require.
//
// Host remainder (no seam carries them; never faked here):
// * `newClientInfo` / `loadDeferredPlayers` async drivers (superseded
//   request/lifecycle guards, `resetEntities` over 1024 entities,
//   animation.cfg parse): the host drives them through
//   `client_load_route` / `client_info_load_paths` /
//   `load_custom_sounds` and the `new_client_info_decision` /
//   `deferred_load_plan` dispatch below.
// * The `player()` frame orchestration and legs/torso/head model
//   submission (pose, tag attachment, sprite/shadow/splash polys):
//   the crate `ClientInfo` carries model paths as strings, not
//   `SceneModel` handles, so entity emission stays host-side behind
//   the `PlayerPresentationHost` seams.

use crate::q3_animation::{
    clear_lerp_frame, run_lerp_frame, Animation, RunLerpFrameInput, ANIMATION_TOGGLE_BIT,
};
use crate::q3_client_info::ClientInfo;
use crate::q3_config::game_atoi;
use crate::q3_def::{GT_HARVESTER, GT_TEAM, TEAM_BLUE, TEAM_RED};
use crate::q3_entity_shared::EntityTrajectory;
use crate::q3_pose::swing_angles;
use crate::q3_presentation_media::custom_sound_fallback;
use crate::q3_presentation_runtime::{
    ClientEntity, ClientGameState, ClientPlayerEntity, PoseLerpFrame, SkullTrail,
};
use crate::q3_presentation_server_commands::info_value_for_key;
use crate::q3_ref_entity::{
    create_model_entity, create_sprite_entity, RefEntity, RefModelEntity, RefPoly, RefPolyVertex,
    RefSpriteEntity, SceneModel, SceneShader, SceneSkin, RF_LIGHTING_ORIGIN, RF_SHADOW_PLANE,
    RF_THIRD_PERSON,
};
use crate::q3_scene::DynamicLight;
use crate::q3_team_scoring::{PW_BLUEFLAG, PW_NEUTRALFLAG, PW_REDFLAG};
use crate::supply_q2q3_pickup::{
    PW_AMMOREGEN, PW_BATTLESUIT, PW_DOUBLER, PW_FLIGHT, PW_GUARD, PW_HASTE, PW_INVIS, PW_QUAD,
    PW_REGEN, PW_SCOUT,
};
use quake_contracts::math::{Axis, Vec2, Vec3, Vec4};
use quake_core::math::qvm_angles_to_axis;

/// Product (`PlayerPresentationHost.product` union).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlayerProduct {
    BaseQ3,
    MissionPack,
}

impl PlayerProduct {
    pub fn as_str(self) -> &'static str {
        match self {
            PlayerProduct::BaseQ3 => "baseq3",
            PlayerProduct::MissionPack => "missionpack",
        }
    }
}

/// `PlayerPresentationSettings` in `players.ts`.
#[derive(Clone, Debug)]
pub struct PlayerPresentationSettings {
    pub game_type: i32,
    pub camera_mode: bool,
    pub no_player_animations: bool,
    pub animation_speed: f64,
    pub swing_speed: f64,
    pub draw_friend: bool,
    pub shadows: i32,
    pub enable_breath: bool,
    pub enable_dust: bool,
    pub debug_position: bool,
    pub debug_animation: bool,
}

impl Default for PlayerPresentationSettings {
    fn default() -> Self {
        Self {
            game_type: 0,
            camera_mode: false,
            no_player_animations: false,
            animation_speed: 1.0,
            swing_speed: 0.0,
            draw_friend: false,
            shadows: 0,
            enable_breath: false,
            enable_dust: false,
            debug_position: false,
            debug_animation: false,
        }
    }
}

/// `PlayerMedia` in `players.ts`. Media handles belong to the host's
/// loaded-media lifetime; frame presentation never performs I/O.
#[derive(Clone, Debug)]
pub struct PlayerMedia {
    pub connection_shader: Option<SceneShader>,
    pub balloon_shader: Option<SceneShader>,
    pub medal_impressive: Option<SceneShader>,
    pub medal_excellent: Option<SceneShader>,
    pub medal_gauntlet: Option<SceneShader>,
    pub medal_defend: Option<SceneShader>,
    pub medal_assist: Option<SceneShader>,
    pub medal_capture: Option<SceneShader>,
    pub friend_shader: Option<SceneShader>,
    pub shadow_mark_shader: Option<SceneShader>,
    pub wake_mark_shader: Option<SceneShader>,
    pub invis_shader: Option<SceneShader>,
    pub quad_shader: Option<SceneShader>,
    pub red_quad_shader: Option<SceneShader>,
    pub regen_shader: Option<SceneShader>,
    pub battle_suit_shader: Option<SceneShader>,
    pub haste_puff_shader: Option<SceneShader>,
    pub flight_sound: Option<String>,
    pub red_flag_model: SceneModel,
    pub blue_flag_model: SceneModel,
    pub neutral_flag_model: SceneModel,
    pub flag_pole_model: SceneModel,
    pub flag_flap_model: SceneModel,
    pub red_flag_flap_skin: Option<SceneSkin>,
    pub blue_flag_flap_skin: Option<SceneSkin>,
    pub neutral_flag_flap_skin: Option<SceneSkin>,
}

impl Default for PlayerMedia {
    fn default() -> Self {
        Self {
            connection_shader: None,
            balloon_shader: None,
            medal_impressive: None,
            medal_excellent: None,
            medal_gauntlet: None,
            medal_defend: None,
            medal_assist: None,
            medal_capture: None,
            friend_shader: None,
            shadow_mark_shader: None,
            wake_mark_shader: None,
            invis_shader: None,
            quad_shader: None,
            red_quad_shader: None,
            regen_shader: None,
            battle_suit_shader: None,
            haste_puff_shader: None,
            flight_sound: None,
            red_flag_model: SceneModel::Default,
            blue_flag_model: SceneModel::Default,
            neutral_flag_model: SceneModel::Default,
            flag_pole_model: SceneModel::Default,
            flag_flap_model: SceneModel::Default,
            red_flag_flap_skin: None,
            blue_flag_flap_skin: None,
            neutral_flag_flap_skin: None,
        }
    }
}

/// `MissionPlayerMedia` in `players.ts`.
#[derive(Clone, Debug)]
pub struct MissionPlayerMedia {
    pub red_cube_model: SceneModel,
    pub blue_cube_model: SceneModel,
    pub kamikaze_head_model: SceneModel,
    pub kamikaze_head_trail: SceneModel,
    pub guard_powerup_model: SceneModel,
    pub scout_powerup_model: SceneModel,
    pub doubler_powerup_model: SceneModel,
    pub ammo_regen_powerup_model: SceneModel,
    pub invulnerability_powerup_model: SceneModel,
    pub medkit_usage_model: SceneModel,
    pub shotgun_smoke_puff_shader: Option<SceneShader>,
    pub dust_puff_shader: Option<SceneShader>,
}

impl Default for MissionPlayerMedia {
    fn default() -> Self {
        Self {
            red_cube_model: SceneModel::Default,
            blue_cube_model: SceneModel::Default,
            kamikaze_head_model: SceneModel::Default,
            kamikaze_head_trail: SceneModel::Default,
            guard_powerup_model: SceneModel::Default,
            scout_powerup_model: SceneModel::Default,
            doubler_powerup_model: SceneModel::Default,
            ammo_regen_powerup_model: SceneModel::Default,
            invulnerability_powerup_model: SceneModel::Default,
            medkit_usage_model: SceneModel::Default,
            shotgun_smoke_puff_shader: None,
            dust_puff_shader: None,
        }
    }
}

/// Minimal `TraceResult` (`collision-host.ts` / `scene-host.ts`): only
/// the reads players.ts performs. `has_plane` mirrors
/// `contact.kind === "plane"` (the shadow path errors without it).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlayerTraceResult {
    pub fraction: f64,
    pub end: Vec3,
    pub solid_clear: bool,
    pub has_plane: bool,
    pub plane_normal: Vec3,
    pub surface_flags: i32,
}

/// Minimal `LightingSample`: the ambient/directed terms and direction
/// `lightVerts` reads.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlayerLightingSample {
    pub ambient_light: Vec4,
    pub directed_light: Vec4,
    pub light_dir: Vec3,
}

/// Returned-plan input for `ImpactMarkSystem.impactMark` (shadow marks).
/// The host executes the mark system and returns the polys the frame loop
/// emits via [`PlayerPresentationHost::add_poly`].
#[derive(Clone, Debug)]
pub struct ImpactMarkRequest {
    pub shader: Option<SceneShader>,
    pub origin: Vec3,
    pub direction: Vec3,
    pub orientation: f64,
    pub color: Vec4,
    pub alpha_fade: bool,
    pub radius: f64,
    pub temporary: bool,
}

/// Returned-plan input for `ClientEffects.smokePuff` (haste trail, breath,
/// dust). The host executes the effect system; delayed per-effect entry
/// mutations (`leType`) stay host-side.
#[derive(Clone, Debug)]
pub struct SmokePuffPlan {
    pub origin: Vec3,
    pub velocity: Vec3,
    pub radius: f64,
    pub color: Vec4,
    pub duration_ms: i32,
    pub start_ms: i32,
    pub fade_in_ms: i32,
    pub flags: i32,
    pub shader: Option<SceneShader>,
}

/// `ClientInfoHost` in `players.ts`: the `ClientInfoStore` registration
/// loop seam. Model/skin/shader/sound loads are host-bound through the
/// registration methods; the store-level dispatch below drives them.
pub trait ClientInfoHost {
    /// Canonical cgame state product (`baseq3` / `missionpack`).
    fn host_product(&self) -> &str;
    fn settings(&self) -> ClientInfoSettings;
    fn memory_remaining(&self) -> i64;
    /// `assets.has(path)` / `readFileLength(path)`. `None` means the
    /// reader cannot report a length: existence then falls back to
    /// `has_asset` (a byte read is host remainder).
    fn has_asset(&self, path: &str) -> bool;
    fn asset_length(&self, path: &str) -> Option<usize>;
    fn register_model(&mut self, path: &str) -> SceneModel;
    fn register_skin(&mut self, path: &str) -> Option<SceneSkin>;
    fn register_shader_no_mip(&mut self, name: &str) -> Option<SceneShader>;
    fn register_sound(&mut self, name: &str) -> Option<String>;
    /// Synchronous registration trap backed by the preloaded sound cache.
    fn sound(&self, name: &str) -> Option<String>;
    fn print(&mut self, message: &str);
}

/// `PlayerPresentationHost` in `players.ts` (`PlayerServices` plus the
/// product union). Rendered output, collision, lighting, marks and
/// effects stay host-bound through these seams.
pub trait PlayerPresentationHost {
    fn host_state(&self) -> &ClientGameState;
    fn host_media(&self) -> &PlayerMedia;
    fn host_product(&self) -> PlayerProduct;
    fn host_mission_media(&self) -> Option<&MissionPlayerMedia>;
    fn settings(&self) -> PlayerPresentationSettings;
    /// `bodyHidden?.(entity) === true` (default: false).
    fn body_hidden(&self, _entity: i32) -> bool {
        false
    }
    /// `bodySubmission?.(entity, part, source, base) === true`
    /// (default: false, i.e. submit via `add_entity`).
    fn body_submission(
        &self,
        _entity: i32,
        _part: &str,
        _source: &RefModelEntity,
        _base: bool,
    ) -> bool {
        false
    }
    fn client_info(&self, index: usize) -> Option<&ClientInfo>;
    fn collision_trace(
        &self,
        start: Vec3,
        end: Vec3,
        mins: Vec3,
        maxs: Vec3,
        mask: i32,
    ) -> PlayerTraceResult;
    fn point_contents(&self, point: Vec3) -> i32;
    fn smoke_puff(&mut self, plan: &SmokePuffPlan);
    fn rand(&mut self) -> i32;
    fn trace_for_actor(
        &self,
        start: Vec3,
        end: Vec3,
        mins: Vec3,
        maxs: Vec3,
        skip_number: i32,
        mask: i32,
    ) -> PlayerTraceResult;
    fn add_entity(&mut self, entity: RefEntity);
    fn add_light(&mut self, light: DynamicLight);
    fn add_poly(&mut self, poly: RefPoly);
    fn light_for_point(&self, point: Vec3) -> PlayerLightingSample;
    fn impact_mark(&mut self, request: &ImpactMarkRequest) -> Vec<RefPoly>;
    fn add_looping_sound(
        &mut self,
        entity_num: i32,
        origin: Vec3,
        velocity: Vec3,
        sound: Option<String>,
    );
    fn add_player_weapon(&mut self, parent: RefModelEntity, entity_num: i32, team: i32);
    fn print(&mut self, message: &str);
}

/// `PlayerPresenter` product gate (`CG_Player` media product).
pub fn check_player_media_product(media_product: &str, state_product: &str) -> Result<(), String> {
    if media_product != state_product {
        return Err("Player media product differs from cgame product".to_string());
    }
    Ok(())
}

/// Low-memory threshold for forced deferred loads (bytes).
pub const LOW_MEMORY_THRESHOLD: i64 = 4_000_000;

/// `modelSkin` in `players.ts`: qpath split at the first `/`.
pub fn model_skin_pair(value: &str) -> (String, String) {
    let path = qpath(value);
    match path.find('/') {
        Some(index) => (path[..index].to_string(), path[index + 1..].to_string()),
        None => (path, "default".to_string()),
    }
}

/// `ClientInfoStore.team` in `players.ts`.
pub fn client_team_name(game_type: i32, team: i32) -> &'static str {
    if game_type >= GT_TEAM {
        if team == TEAM_BLUE {
            "blue"
        } else {
            "red"
        }
    } else {
        "default"
    }
}

/// `same` in `players.ts`: case-insensitive name compare.
pub fn same_name(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

/// Default team model fallback (`load` in `players.ts`).
pub fn default_team_model(missionpack: bool) -> &'static str {
    if missionpack {
        "james"
    } else {
        "sarge"
    }
}

/// Default team head fallback (`load` in `players.ts`).
pub fn default_team_head(missionpack: bool) -> &'static str {
    if missionpack {
        "*james"
    } else {
        "sarge"
    }
}

/// `ClientInfoStore.customSound` in `players.ts`: non-`*` names hit the
/// host sound cache, `*` names hit the client's custom sound slots.
pub fn client_custom_sound<H: ClientInfoHost>(
    host: &H,
    slot: &ClientInfo,
    name: &str,
) -> Result<Option<String>, String> {
    if !name.starts_with('*') {
        return Ok(host.sound(name));
    }
    let index =
        custom_sound_index(name).ok_or_else(|| format!("Unknown custom sound: {}", name))?;
    Ok(slot.sounds.get(index).cloned().unwrap_or(None))
}

/// `load` custom sound loop in `players.ts`: 13 `CUSTOM_SOUND_NAMES`
/// slots registered as `sound/player/{model}/{name}`, falling back to
/// the product sound (`q3CustomSoundFallback`). 32 slots like TS.
pub fn load_custom_sounds<H: ClientInfoHost>(
    host: &mut H,
    missionpack: bool,
    game_type: i32,
    model_name: &str,
    loaded: bool,
) -> Vec<Option<String>> {
    let fallback = custom_sound_fallback(missionpack, game_type >= GT_TEAM);
    let mut sounds: Vec<Option<String>> = vec![None; 32];
    for (index, custom) in CUSTOM_SOUND_NAMES.iter().enumerate() {
        let name = custom.strip_prefix('*').unwrap_or(custom);
        if loaded {
            sounds[index] = host.register_sound(&format!("sound/player/{model_name}/{name}"));
        }
        if sounds[index].is_none() {
            sounds[index] = host.register_sound(&format!("sound/player/{fallback}/{name}"));
        }
    }
    sounds
}

/// Whether `newClientInfo` takes the deferred route
/// (`forceDefer || (deferPlayers && !buildScript && !loading)`).
pub fn needs_deferred_route(settings: &ClientInfoSettings, memory_remaining: i64) -> bool {
    memory_remaining < LOW_MEMORY_THRESHOLD
        || (settings.defer_players && !settings.build_script && !settings.loading)
}

/// Route the store takes for a pending client info.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ClientLoadRoute {
    Reuse { index: usize },
    Defer { index: usize },
    DirectLoad,
}

/// `reuse` in `players.ts`: a valid, non-deferred slot with matching
/// model/skin/head and team names.
pub fn find_reuse_slot(
    candidates: &[ClientInfo],
    client: &ClientInfo,
    settings: &ClientInfoSettings,
) -> Option<usize> {
    candidates
        .iter()
        .enumerate()
        .take(settings.max_clients.max(0) as usize)
        .find_map(|(index, match_)| {
            if match_.info_valid
                && !match_.deferred
                && same_name(&client.model_name, &match_.model_name)
                && same_name(&client.skin_name, &match_.skin_name)
                && same_name(&client.head_model_name, &match_.head_model_name)
                && same_name(&client.head_skin_name, &match_.head_skin_name)
                && same_name(&client.blue_team, &match_.blue_team)
                && same_name(&client.red_team, &match_.red_team)
                && (settings.game_type < GT_TEAM || client.team == match_.team)
            {
                Some(index)
            } else {
                None
            }
        })
}

/// `defer` in `players.ts`: the first valid slot sharing skin (and team
/// in team games) whose model may be copied, or none.
pub fn find_defer_slot(
    candidates: &[ClientInfo],
    client: &ClientInfo,
    settings: &ClientInfoSettings,
) -> Option<usize> {
    candidates
        .iter()
        .enumerate()
        .take(settings.max_clients.max(0) as usize)
        .find_map(|(index, candidate)| {
            if candidate.info_valid
                && (settings.game_type < GT_TEAM
                    || (!candidate.deferred
                        && same_name(&client.skin_name, &candidate.skin_name)
                        && client.team == candidate.team))
            {
                Some(index)
            } else {
                None
            }
        })
}

/// Combined `newClientInfo` route: reuse first, then the deferred-route
/// decision (`defer` loads directly when a valid slot shares skin and
/// model), else a direct load.
pub fn client_load_route(
    candidates: &[ClientInfo],
    client: &ClientInfo,
    settings: &ClientInfoSettings,
    memory_remaining: i64,
) -> ClientLoadRoute {
    if let Some(index) = find_reuse_slot(candidates, client, settings) {
        return ClientLoadRoute::Reuse { index };
    }
    if needs_deferred_route(settings, memory_remaining) {
        let same_model_load = candidates
            .iter()
            .take(settings.max_clients.max(0) as usize)
            .any(|match_| {
                match_.info_valid
                    && !match_.deferred
                    && same_name(&client.skin_name, &match_.skin_name)
                    && same_name(&client.model_name, &match_.model_name)
                    && (settings.game_type < GT_TEAM || client.team == match_.team)
            });
        if !same_model_load {
            if let Some(index) = find_defer_slot(candidates, client, settings) {
                return ClientLoadRoute::Defer { index };
            }
        }
    }
    ClientLoadRoute::DirectLoad
}

/// `copyModel` in `players.ts`: model fields only; fixed legs/torso stay.
pub fn copy_client_model(source: &ClientInfo, target: &mut ClientInfo) -> Result<(), String> {
    target.head_offset = source.head_offset;
    target.footsteps = source.footsteps;
    target.gender = source.gender;
    target.legs_model = source.legs_model.clone();
    target.legs_skin = source.legs_skin.clone();
    target.torso_model = source.torso_model.clone();
    target.torso_skin = source.torso_skin.clone();
    target.head_model = source.head_model.clone();
    target.head_skin = source.head_skin.clone();
    target.model_icon = source.model_icon.clone();
    target.new_anims = source.new_anims;
    let animations: Vec<Option<crate::q3_animation::Animation>> =
        source.animations.iter().map(|cell| Some(*cell)).collect();
    target.set_animations(&animations)?;
    target.sounds = source.sounds.clone();
    Ok(())
}

/// `exists` in `players.ts`: the assets listing plus a positive length.
pub fn asset_exists<H: ClientInfoHost>(host: &H, path: &str) -> bool {
    if !host.has_asset(path) {
        return false;
    }
    match host.asset_length(path) {
        Some(length) => length > 0,
        None => true,
    }
}

/// `Com_sprintf` truncation shared by the path helpers below: the full
/// name is cut to `length - 1` chars; the overflow diagnostic print
/// stays host-side (the host prints via its `print` seam).
pub fn truncate_path(name: &str, length: usize) -> String {
    name.chars().take(length.saturating_sub(1)).collect()
}

/// `findModel` in `players.ts` (lower/upper skins): first existing path,
/// or `None` (the last candidate diagnostic path is host remainder).
pub fn find_model_path<H: ClientInfoHost>(
    host: &H,
    team: &str,
    team_name: &str,
    model: &str,
    skin: &str,
    base: &str,
    ext: &str,
    team_game: bool,
) -> Option<String> {
    find_model_candidates(team, team_name, model, skin, base, ext, team_game)
        .into_iter()
        .find(|path| asset_exists(host, path))
}

/// `findHead` in `players.ts` (heads, icons): first existing path, or
/// `None` (the last candidate diagnostic path is host remainder).
pub fn find_head_path<H: ClientInfoHost>(
    host: &H,
    team: &str,
    team_name: &str,
    model: &str,
    skin: &str,
    base: &str,
    ext: &str,
    length: usize,
    team_game: bool,
) -> Option<String> {
    find_head_candidates(team, team_name, model, skin, base, ext, length, team_game)
        .into_iter()
        .find(|path| asset_exists(host, path))
}

/// `ClientInfoLoadPlan` in `players.ts` (`model` + `load`): the pure
/// path record the host executes via its registration seam. Registration
/// itself (registerModel/registerSkin/animation parse) is host remainder;
/// the candidate order below is the exact `model`/`findModel`/`findHead`
/// attempt order, primary paths first.
#[derive(Clone, Debug)]
pub struct ClientInfoLoadPlan {
    /// Legs model: primary `models/players/%s/lower.md3`, then the
    /// `characters/` fallback (`model` in `players.ts`).
    pub legs_model_paths: Vec<String>,
    /// Torso model: primary `upper.md3`, then `characters/` fallback.
    pub torso_model_paths: Vec<String>,
    /// Head model: `heads/%s/%s.md3` for `*` heads, else
    /// `models/players/%s/head.md3` then `heads/` fallback.
    pub head_model_paths: Vec<String>,
    /// Lower/upper skin candidates (`findModel`, 64-char truncations).
    pub legs_skin_candidates: Vec<String>,
    pub torso_skin_candidates: Vec<String>,
    /// Head skin candidates (`findHead`, 64-char truncations).
    pub head_skin_candidates: Vec<String>,
    /// Icon candidates (`findHead` with `.skin`, then `.tga`).
    pub icon_candidates: Vec<String>,
    /// Animation config: primary, then `characters/` fallback.
    pub animation_paths: Vec<String>,
    /// Team fallback for failed team loads (`load` in `players.ts`).
    pub fallback_team: String,
}

/// Candidate list for `findModel` in `players.ts`
/// (`models/players/%s%s/%s%s_%s_%s.%s` then the short form).
pub fn find_model_candidates(
    team: &str,
    team_prefix: &str,
    model: &str,
    skin: &str,
    base: &str,
    ext: &str,
    team_game: bool,
) -> Vec<String> {
    let mut out = Vec::new();
    for folder in ["", "characters/"] {
        let prefixes: Vec<&str> = if team_prefix.is_empty() {
            vec![""]
        } else {
            vec![team_prefix, ""]
        };
        for prefix in prefixes {
            out.push(truncate_path(
                &format!("models/players/{folder}{model}/{prefix}{base}_{skin}_{team}.{ext}"),
                64,
            ));
            out.push(truncate_path(
                &format!(
                    "models/players/{folder}{model}/{prefix}{base}_{variant}.{ext}",
                    variant = if team_game { team } else { skin }
                ),
                64,
            ));
        }
    }
    out
}

/// Candidate list for `findHead` in `players.ts`
/// (`models/players/%s%s/%s/%s%s_%s.%s` then the short form).
pub fn find_head_candidates(
    team: &str,
    team_prefix: &str,
    model: &str,
    skin: &str,
    base: &str,
    ext: &str,
    length: usize,
    team_game: bool,
) -> Vec<String> {
    let name = model.strip_prefix('*').unwrap_or(model);
    let mut out = Vec::new();
    let folders: Vec<&str> = if model.starts_with('*') {
        vec!["heads/"]
    } else {
        vec!["", "heads/"]
    };
    for folder in folders {
        let prefixes: Vec<&str> = if team_prefix.is_empty() {
            vec![""]
        } else {
            vec![team_prefix, ""]
        };
        for prefix in prefixes {
            out.push(truncate_path(
                &format!("models/players/{folder}{name}/{skin}/{prefix}{base}_{team}.{ext}"),
                length,
            ));
            out.push(truncate_path(
                &format!(
                    "models/players/{folder}{name}/{prefix}{base}_{variant}.{ext}",
                    variant = if team_game { team } else { skin }
                ),
                length,
            ));
        }
    }
    out
}

/// Team directory prefix for the model load (`load` in `players.ts`).
pub fn team_dir(
    missionpack: bool,
    game_type: i32,
    team: i32,
    red_team_name: &str,
    blue_team_name: &str,
) -> String {
    if missionpack && game_type >= GT_TEAM {
        let name = if team == TEAM_BLUE {
            blue_team_name
        } else {
            red_team_name
        };
        format!("{}/", qpath(name))
    } else {
        String::new()
    }
}

/// Team fallback for failed team loads (`load` in `players.ts`).
pub fn fallback_team(team: i32) -> &'static str {
    if team == TEAM_BLUE {
        "Pagans"
    } else {
        "Stroggs"
    }
}

/// Pure path record for `model` (`model` + `load` in `players.ts`).
/// `team_prefix` is the `team_dir` output (`""` or `"name/"`).
pub fn client_info_load_paths(
    game_type: i32,
    team: i32,
    team_prefix: &str,
    model: &str,
    skin: &str,
    head_model: &str,
    head_skin: &str,
) -> ClientInfoLoadPlan {
    let team_name = client_team_name(game_type, team);
    let team_game = game_type >= GT_TEAM;
    let head = if head_model.is_empty() {
        model
    } else {
        head_model
    };
    let legs_model_paths = vec![
        truncate_path(&format!("models/players/{model}/lower.md3"), 128),
        truncate_path(&format!("models/players/characters/{model}/lower.md3"), 128),
    ];
    let torso_model_paths = vec![
        truncate_path(&format!("models/players/{model}/upper.md3"), 128),
        truncate_path(&format!("models/players/characters/{model}/upper.md3"), 128),
    ];
    let head_model_paths = if head.starts_with('*') {
        let trimmed = head.strip_prefix('*').unwrap_or(head);
        vec![truncate_path(
            &format!("models/players/heads/{trimmed}/{trimmed}.md3"),
            128,
        )]
    } else {
        vec![
            truncate_path(&format!("models/players/{head}/head.md3"), 128),
            truncate_path(&format!("models/players/heads/{head}/{head}.md3"), 128),
        ]
    };
    let mut icon_candidates = find_head_candidates(
        team_name,
        team_prefix,
        head,
        head_skin,
        "icon",
        "skin",
        128,
        team_game,
    );
    icon_candidates.extend(find_head_candidates(
        team_name,
        team_prefix,
        head,
        head_skin,
        "icon",
        "tga",
        128,
        team_game,
    ));
    ClientInfoLoadPlan {
        legs_model_paths,
        torso_model_paths,
        head_model_paths,
        legs_skin_candidates: find_model_candidates(
            team_name,
            team_prefix,
            model,
            skin,
            "lower",
            "skin",
            team_game,
        ),
        torso_skin_candidates: find_model_candidates(
            team_name,
            team_prefix,
            model,
            skin,
            "upper",
            "skin",
            team_game,
        ),
        head_skin_candidates: find_head_candidates(
            team_name,
            team_prefix,
            head,
            head_skin,
            "head",
            "skin",
            64,
            team_game,
        ),
        icon_candidates,
        animation_paths: vec![
            truncate_path(&format!("models/players/{model}/animation.cfg"), 128),
            truncate_path(
                &format!("models/players/characters/{model}/animation.cfg"),
                128,
            ),
        ],
        fallback_team: fallback_team(team).to_string(),
    }
}

/// Flag kind selected by `powerups` (`PW_REDFLAG`/`PW_BLUEFLAG`/
/// `PW_NEUTRALFLAG` in `players.ts`). Bit indices follow the file's
/// existing `powerup_pass` convention.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FlagKind {
    Red,
    Blue,
    Neutral,
}

/// `powerups` routing plan in `players.ts` (quad light, flight sound,
/// flag models, haste trail). Flight and flag bits have no crate
/// constant and conflict with the file's existing mapping; those two
/// effects stay host remainder (reported, not faked). The quad light and
/// the haste trail follow the existing bits and `PW_HASTE`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PowerupEmissionPlan {
    pub quad_light: bool,
    pub flight_sound: bool,
    pub flag_models: Vec<FlagKind>,
    pub haste_trail: bool,
}

/// Pure effect plan for the baseq3 `powerups` entry; the frame loop emits
/// it through `add_light` / `add_looping_sound` / `smoke_puff`.
pub fn powerup_emission_plan(powerups: i32) -> PowerupEmissionPlan {
    let mut flag_models = Vec::new();
    if (powerups & (1 << PW_REDFLAG)) != 0 {
        flag_models.push(FlagKind::Red);
    }
    if (powerups & (1 << PW_BLUEFLAG)) != 0 {
        flag_models.push(FlagKind::Blue);
    }
    if (powerups & (1 << PW_NEUTRALFLAG)) != 0 {
        flag_models.push(FlagKind::Neutral);
    }
    PowerupEmissionPlan {
        quad_light: (powerups & (1 << PW_QUAD)) != 0,
        flight_sound: (powerups & (1 << PW_FLIGHT)) != 0,
        flag_models,
        haste_trail: (powerups & (1 << PW_HASTE)) != 0,
    }
}

/// Emit one frame's powerup effects through the presentation host
/// (`powerups` in `players.ts`): quad light (radius `200 + rand & 31`),
/// flight looping sound, flag lights/models and the haste trail.
pub fn emit_powerup_plan<H: PlayerPresentationHost>(
    host: &mut H,
    plan: &PowerupEmissionPlan,
    entity_num: i32,
    origin: Vec3,
    team: i32,
) {
    if plan.quad_light {
        let _ = team;
        let radius = 200.0 + ((host.rand() & 31) as f64);
        host.add_light(DynamicLight {
            origin: [origin.x as f64, origin.y as f64, origin.z as f64],
            radius,
            color: [0.2, 0.2, 1.0],
        });
    }
    if plan.flight_sound {
        let flight_sound = host.host_media().flight_sound.clone();
        host.add_looping_sound(
            entity_num,
            origin,
            Vec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            flight_sound,
        );
    }
    for flag in &plan.flag_models {
        let radius = 200.0 + ((host.rand() & 31) as f64);
        let color = match flag {
            FlagKind::Red => [1.0, 0.2, 0.2],
            FlagKind::Blue => [0.2, 0.2, 1.0],
            FlagKind::Neutral => [1.0, 1.0, 1.0],
        };
        host.add_light(DynamicLight {
            origin: [origin.x as f64, origin.y as f64, origin.z as f64],
            radius,
            color,
        });
    }
    if plan.haste_trail {
        let puff = SmokePuffPlan {
            origin: Vec3 {
                x: origin.x,
                y: origin.y,
                z: origin.z - 16.0,
            },
            velocity: Vec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            radius: 8.0,
            color: Vec4 {
                x: 1.0,
                y: 1.0,
                z: 1.0,
                w: 1.0,
            },
            duration_ms: 500,
            start_ms: host.host_state().time,
            fade_in_ms: 0,
            flags: 0,
            shader: host.host_media().haste_puff_shader.clone(),
        };
        host.smoke_puff(&puff);
    }
}

// ---------------------------------------------------------------------------
// Live layer: ClientInfoStore / PlayerPresenter host-loop dispatch
// ---------------------------------------------------------------------------
// Registration- and frame-host loops for the `ClientInfoStore`
// `newClientInfo` / `loadDeferredPlayers` drivers and the
// `PlayerPresenter` bodies (`resetPlayerEntity`,
// `addRefEntityWithPowerups`, `lightVerts`, `animation`, `sprite`,
// `shadow`, `splash`, `hasteTrail`, `breath`, `dust`, `flag`,
// `powerups`, `tokens`, `kamikaze`, `missionPowerups`) in
// `src/content/q3/presentation/players.ts`. Media registration, model
// submission and the `player()` orchestration stay host remainder: the
// crate `ClientInfo` carries model paths as strings, not `SceneModel`
// handles, so legs/torso/head submission and tag attachment cannot be
// faked here.

/// `PlayerAnimation` in `src/movement/q3/constants.ts` (ported from
/// `q_shared.h`): only the legs/flag values players.ts reads.
pub const LEGS_WALKCR: i32 = 13;
pub const LEGS_WALK: i32 = 14;
pub const LEGS_RUN: i32 = 15;
pub const LEGS_BACK: i32 = 16;
pub const LEGS_LAND: i32 = 19;
pub const LEGS_LANDB: i32 = 21;
pub const LEGS_IDLE: i32 = 22;
pub const LEGS_IDLECR: i32 = 23;
pub const LEGS_TURN: i32 = 24;
pub const FLAG_RUN: i32 = 34;
pub const FLAG_STAND: i32 = 35;

/// `surfaceFlags & 0x40000` gate in `dust` (`players.ts`).
pub const DUST_SURFACE_FLAG: i32 = 0x40000;

fn to_f64(value: Vec3) -> [f64; 3] {
    [value.x as f64, value.y as f64, value.z as f64]
}

fn from_f64(value: [f64; 3]) -> Vec3 {
    Vec3 {
        x: value[0] as f32,
        y: value[1] as f32,
        z: value[2] as f32,
    }
}

fn length_f64(value: [f64; 3]) -> f64 {
    (value[0] * value[0] + value[1] * value[1] + value[2] * value[2]).sqrt()
}

fn normalize_f64(value: [f64; 3]) -> [f64; 3] {
    let length = length_f64(value);
    if length == 0.0 {
        return value;
    }
    let scale = f(1.0 / length);
    [
        f(value[0] * scale),
        f(value[1] * scale),
        f(value[2] * scale),
    ]
}

fn cross_f64(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        f(f(a[1] * b[2]) - f(a[2] * b[1])),
        f(f(a[2] * b[0]) - f(a[0] * b[2])),
        f(f(a[0] * b[1]) - f(a[1] * b[0])),
    ]
}

fn dot_f64(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// `newClientInfo` configstring assembly in `players.ts` (pure). Empty
/// configstrings yield `None` (the store resets the slot to a fresh
/// `ClientInfo`); the caller sets `info_valid` only after the load
/// route completes. `missionpack` is the cgame product (forced model
/// `james` vs `sarge` under `forceModel`).
pub fn parse_client_info_configstring(
    configstring: &str,
    settings: &ClientInfoSettings,
    missionpack: bool,
) -> Option<ClientInfo> {
    if configstring.is_empty() || configstring.as_bytes().first() == Some(&0) {
        return None;
    }
    let value = |key: &str| info_value_for_key(configstring, key);
    let integer = |key: &str| game_atoi(&value(key));
    let color1 = player_color(integer("c1"));
    let color2 = player_color(integer("c2"));
    let mut next = ClientInfo {
        name: qpath(&value("n")),
        color1: Vec3 {
            x: color1[0] as f32,
            y: color1[1] as f32,
            z: color1[2] as f32,
        },
        color2: Vec3 {
            x: color2[0] as f32,
            y: color2[1] as f32,
            z: color2[2] as f32,
        },
        bot_skill: integer("skill"),
        handicap: integer("hc"),
        wins: integer("w"),
        losses: integer("l"),
        team: integer("t"),
        team_task: integer("tt"),
        team_leader: integer("tl") != 0,
        red_team: value("g_redteam").chars().take(31).collect(),
        blue_team: value("g_blueteam").chars().take(31).collect(),
        ..Default::default()
    };
    let forced = if missionpack { "james" } else { "sarge" };
    let config_model = value("model");
    let config_head = value("hmodel");
    let model_raw: &str = if settings.force_model {
        if settings.game_type >= GT_TEAM {
            forced
        } else {
            settings.model.as_str()
        }
    } else {
        config_model.as_str()
    };
    let head_raw: &str = if settings.force_model {
        if settings.game_type >= GT_TEAM {
            forced
        } else {
            settings.head_model.as_str()
        }
    } else {
        config_head.as_str()
    };
    (next.model_name, next.skin_name) = model_skin_pair(model_raw);
    (next.head_model_name, next.head_skin_name) = model_skin_pair(head_raw);
    if settings.force_model && settings.game_type >= GT_TEAM {
        if let Some(index) = config_model.find('/') {
            next.skin_name = qpath(&config_model[index + 1..]);
        }
        if let Some(index) = config_head.find('/') {
            next.head_skin_name = qpath(&config_head[index + 1..]);
        }
    }
    Some(next)
}

/// Pure outcome of `newClientInfo` in `players.ts`: the parsed `next`
/// slot, the reuse/defer/load route, and the publication side effects
/// the host applies (low-memory print, entity reset, deferred flag).
/// Request/lifecycle superseded-load guards stay host remainder.
pub struct NewClientInfoDecision {
    pub next: ClientInfo,
    pub route: ClientLoadRoute,
    pub force_defer: bool,
    pub low_memory_print: bool,
    pub reset_entities: bool,
    pub deferred: bool,
}

/// `newClientInfo` dispatch (pure core of the store driver in
/// `players.ts`): parse, route via `client_load_route`, and resolve the
/// `loaded` / low-memory side effects (`resetEntities` runs only on a
/// non-deferred direct load).
pub fn new_client_info_decision(
    candidates: &[ClientInfo],
    configstring: &str,
    settings: &ClientInfoSettings,
    memory_remaining: i64,
    missionpack: bool,
) -> Option<NewClientInfoDecision> {
    let next = parse_client_info_configstring(configstring, settings, missionpack)?;
    let route = client_load_route(candidates, &next, settings, memory_remaining);
    let force_defer = memory_remaining < LOW_MEMORY_THRESHOLD;
    let low_memory_print = force_defer && !matches!(route, ClientLoadRoute::Reuse { .. });
    let reset_entities = matches!(route, ClientLoadRoute::DirectLoad)
        && !needs_deferred_route(settings, memory_remaining);
    let deferred = matches!(route, ClientLoadRoute::Defer { .. }) && !force_defer;
    Some(NewClientInfoDecision {
        next,
        route,
        force_defer,
        low_memory_print,
        reset_entities,
        deferred,
    })
}

/// Selection for `loadDeferredPlayers` in `players.ts` (pure): slots
/// that load now versus slots whose deferred flag clears under memory
/// pressure (the host prints `Memory is low.  Using deferred model.`
/// for the latter).
pub struct DeferredLoadPlan {
    pub to_load: Vec<usize>,
    pub to_undefer: Vec<usize>,
}

/// `loadDeferredPlayers` dispatch (pure selection over `0..maxClients`).
pub fn deferred_load_plan(
    candidates: &[ClientInfo],
    settings: &ClientInfoSettings,
    memory_remaining: i64,
) -> DeferredLoadPlan {
    let low_memory = memory_remaining < LOW_MEMORY_THRESHOLD;
    let max = (settings.max_clients.max(0) as usize).min(candidates.len());
    let mut to_load = Vec::new();
    let mut to_undefer = Vec::new();
    for (index, slot) in candidates.iter().enumerate().take(max) {
        if !slot.info_valid || !slot.deferred {
            continue;
        }
        if low_memory {
            to_undefer.push(index);
        } else {
            to_load.push(index);
        }
    }
    DeferredLoadPlan {
        to_load,
        to_undefer,
    }
}

/// `ClientInfo.animations` cells for the lerp-frame drivers
/// (`q3_animation` takes `Option<Animation>`; crate cells are concrete).
pub fn client_animation_cells(ci: &ClientInfo) -> Vec<Option<Animation>> {
    ci.animations.iter().map(|cell| Some(*cell)).collect()
}

/// `BG_EvaluateTrajectory` over an [`EntityTrajectory`]
/// (`evaluateTrajectory` in `players.ts` `resetPlayerEntity`).
pub fn evaluate_entity_trajectory(
    trajectory: &EntityTrajectory,
    at_time: i32,
) -> Result<Vec3, String> {
    let tr_type = match trajectory.type_ {
        0 => crate::TrajectoryType::Stationary,
        1 => crate::TrajectoryType::Interpolate,
        2 => crate::TrajectoryType::Linear,
        3 => crate::TrajectoryType::LinearStop,
        4 => crate::TrajectoryType::Sine,
        5 => crate::TrajectoryType::Gravity,
        _ => {
            return Err(format!(
                "BG_EvaluateTrajectory: unknown trType: {}",
                trajectory.time
            ))
        }
    };
    let evaluated = crate::Trajectory {
        tr_type,
        time: trajectory.time,
        duration: trajectory.duration,
        base: trajectory.base,
        delta: trajectory.delta,
    };
    Ok(crate::evaluate_trajectory(&evaluated, at_time))
}

/// `resetPlayerEntity` in `players.ts`: error time clears, lerp state
/// snaps to the current trajectories, legs/torso frames reset under
/// the raw yaw/pitch. `animations` enter through `ci`.
pub fn reset_player_entity<H: PlayerPresentationHost>(
    host: &mut H,
    entity: &mut ClientEntity,
    ci: &ClientInfo,
    pos: &EntityTrajectory,
    apos: &EntityTrajectory,
    legs_anim: i32,
    torso_anim: i32,
    entity_number: i32,
    debug_animation: bool,
    debug_position: bool,
) -> Result<(), String> {
    let time = host.host_state().time;
    let animations = client_animation_cells(ci);
    let mut prints = Vec::new();
    entity.error_time = -99999;
    entity.extrapolated = false;
    clear_lerp_frame(
        &animations,
        &mut entity.player.legs.lerp,
        legs_anim as i64,
        time as i64,
        &mut prints,
    )?;
    if debug_animation {
        for message in &prints {
            host.print(message);
        }
    }
    prints.clear();
    clear_lerp_frame(
        &animations,
        &mut entity.player.torso.lerp,
        torso_anim as i64,
        time as i64,
        &mut prints,
    )?;
    if debug_animation {
        for message in &prints {
            host.print(message);
        }
    }
    entity.lerp_origin = evaluate_entity_trajectory(pos, time)?;
    entity.lerp_angles = evaluate_entity_trajectory(apos, time)?;
    entity.raw_origin = entity.lerp_origin;
    entity.raw_angles = entity.lerp_angles;
    entity.player.legs = PoseLerpFrame {
        lerp: entity.player.legs.lerp,
        yaw_angle: entity.raw_angles.y as f64,
        yawing: false,
        pitch_angle: 0.0,
        pitching: false,
    };
    entity.player.torso = PoseLerpFrame {
        lerp: entity.player.torso.lerp,
        yaw_angle: entity.raw_angles.y as f64,
        yawing: false,
        pitch_angle: entity.raw_angles.x as f64,
        pitching: false,
    };
    if debug_position {
        let yaw_bits = (entity.player.torso.yaw_angle as f32).to_bits() as i32;
        host.print(&format!(
            "{} ResetPlayerEntity yaw={}\n",
            entity_number, yaw_bits
        ));
    }
    Ok(())
}

/// `animation` in `players.ts`: legs/torso lerp-frame stepping under
/// the haste speed scale. Frame copies onto the legs/torso ref
/// entities stay host-side (the host reads `player.legs.lerp` /
/// `player.torso.lerp` after this call).
pub fn animate_player_frames<H: PlayerPresentationHost>(
    host: &mut H,
    player: &mut ClientPlayerEntity,
    ci: &ClientInfo,
    legs_anim: i32,
    torso_anim: i32,
    powerups: i32,
    time: i32,
    anim_speed: f64,
    no_player_animations: bool,
    debug_animation: bool,
) -> Result<(), String> {
    if no_player_animations {
        return Ok(());
    }
    let speed_scale = animation_speed(powerups & (1 << PW_HASTE) != 0);
    let legs_new = if player.legs.yawing && (legs_anim & !ANIMATION_TOGGLE_BIT) == LEGS_IDLE {
        LEGS_TURN
    } else {
        legs_anim
    };
    let animations = client_animation_cells(ci);
    let mut prints = Vec::new();
    run_lerp_frame(
        &animations,
        &mut player.legs.lerp,
        &RunLerpFrameInput {
            time_ms: time as i64,
            new_animation: legs_new as i64,
            speed_scale,
            no_player_animations: anim_speed == 0.0,
        },
        &mut prints,
    )?;
    if debug_animation {
        for message in &prints {
            host.print(message);
        }
    }
    prints.clear();
    run_lerp_frame(
        &animations,
        &mut player.torso.lerp,
        &RunLerpFrameInput {
            time_ms: time as i64,
            new_animation: torso_anim as i64,
            speed_scale,
            no_player_animations: anim_speed == 0.0,
        },
        &mut prints,
    )?;
    if debug_animation {
        for message in &prints {
            host.print(message);
        }
    }
    Ok(())
}

/// Shader selection for `addRefEntityWithPowerups` in `players.ts`:
/// invisibility replaces all passes, otherwise the base pass plus quad,
/// regen and battlesuit layers in source order. `Base` leaves the
/// entity's current shader untouched.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PowerupShader {
    Base,
    Invis,
    Quad,
    RedQuad,
    Regen,
    BattleSuit,
}

/// `addRefEntityWithPowerups` pass list in `players.ts` (pure). Bits
/// follow `src/movement/q3/constants.ts` (`PW_QUAD=1`,
/// `PW_BATTLESUIT=2`, `PW_INVIS=4`, `PW_REGEN=5`); the older
/// `powerup_pass` kernel uses a different mapping and is left as-is.
pub fn powerup_passes(powerups: i32, time: i32, team: i32) -> Vec<PowerupShader> {
    if powerups & (1 << PW_INVIS) != 0 {
        return vec![PowerupShader::Invis];
    }
    let mut passes = vec![PowerupShader::Base];
    if powerups & (1 << PW_QUAD) != 0 {
        passes.push(if team == TEAM_RED {
            PowerupShader::RedQuad
        } else {
            PowerupShader::Quad
        });
    }
    if powerups & (1 << PW_REGEN) != 0 && regen_visible(time) {
        passes.push(PowerupShader::Regen);
    }
    if powerups & (1 << PW_BATTLESUIT) != 0 {
        passes.push(PowerupShader::BattleSuit);
    }
    passes
}

/// `addRefEntityWithPowerups` submission in `players.ts`: hidden
/// bodies skip all passes; otherwise each pass re-shades the entity
/// and submits it through the host. `part` is the body-part tag
/// (`"lower"` / `"upper"` / `"head"`); `None` always submits.
pub fn submit_powerup_passes<H: PlayerPresentationHost>(
    host: &mut H,
    entity: &mut RefModelEntity,
    passes: &[PowerupShader],
    entity_number: i32,
    part: Option<&str>,
) {
    if host.body_hidden(entity_number) {
        return;
    }
    let media = host.host_media().clone();
    let initial_shader = entity.shaded.custom_shader.clone();
    for pass in passes {
        match pass {
            PowerupShader::Base => {}
            PowerupShader::Invis => entity.shaded.custom_shader = media.invis_shader.clone(),
            PowerupShader::Quad => entity.shaded.custom_shader = media.quad_shader.clone(),
            PowerupShader::RedQuad => entity.shaded.custom_shader = media.red_quad_shader.clone(),
            PowerupShader::Regen => entity.shaded.custom_shader = media.regen_shader.clone(),
            PowerupShader::BattleSuit => {
                entity.shaded.custom_shader = media.battle_suit_shader.clone()
            }
        }
        let base = entity.shaded.custom_shader == initial_shader;
        if let Some(part) = part {
            if host.body_submission(entity_number, part, entity, base) {
                continue;
            }
        }
        host.add_entity(RefEntity::Model(entity.clone()));
    }
}

/// `PW_FLIGHT` looping-sound gate in `powerups` (`players.ts`).
pub fn powerup_flight_wanted(powerups: i32) -> bool {
    powerups & (1 << PW_FLIGHT) != 0
}

/// `PW_REDFLAG` / `PW_BLUEFLAG` / `PW_NEUTRALFLAG` routing in
/// `powerups` (`players.ts`): flag models (or trail items) per set bit
/// in source order.
pub fn powerup_flag_models(powerups: i32) -> Vec<FlagKind> {
    let mut models = Vec::new();
    if powerups & (1 << PW_REDFLAG) != 0 {
        models.push(FlagKind::Red);
    }
    if powerups & (1 << PW_BLUEFLAG) != 0 {
        models.push(FlagKind::Blue);
    }
    if powerups & (1 << PW_NEUTRALFLAG) != 0 {
        models.push(FlagKind::Neutral);
    }
    models
}

/// Missionpack attachments in `missionPowerups` (`players.ts`):
/// guard, scout, doubler, ammo-regen parts in source order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MissionPowerup {
    Guard,
    Scout,
    Doubler,
    AmmoRegen,
}

/// `missionPowerups` attachment list in `players.ts` (pure).
pub fn mission_powerup_attachments(powerups: i32) -> Vec<MissionPowerup> {
    let mut out = Vec::new();
    if powerups & (1 << PW_GUARD) != 0 {
        out.push(MissionPowerup::Guard);
    }
    if powerups & (1 << PW_SCOUT) != 0 {
        out.push(MissionPowerup::Scout);
    }
    if powerups & (1 << PW_DOUBLER) != 0 {
        out.push(MissionPowerup::Doubler);
    }
    if powerups & (1 << PW_AMMOREGEN) != 0 {
        out.push(MissionPowerup::AmmoRegen);
    }
    out
}

/// `lightVerts` color channel in `players.ts`: the back-facing cap or
/// the ambient plus directed term.
pub fn light_vertex_component(ambient: f64, directed: f64, incoming: f64) -> i32 {
    if incoming <= 0.0 {
        (ambient as i32) & 255
    } else {
        (f(ambient + f(incoming * directed)) as i32).min(255) & 255
    }
}

/// `lightVerts` in `players.ts`: vertex colors from the point light
/// at the first vertex. Empty vertex lists have no light sample.
pub fn light_vertices<H: PlayerPresentationHost>(
    host: &H,
    normal: Vec3,
    vertices: &mut [RefPolyVertex],
) {
    let Some(first) = vertices.first() else {
        return;
    };
    let light = host.light_for_point(first.position);
    let incoming = dot_f64(to_f64(normal), to_f64(light.light_dir));
    for vertex in vertices.iter_mut() {
        vertex.color = Vec4 {
            x: light_vertex_component(
                light.ambient_light.x as f64,
                light.directed_light.x as f64,
                incoming,
            ) as f32,
            y: light_vertex_component(
                light.ambient_light.y as f64,
                light.directed_light.y as f64,
                incoming,
            ) as f32,
            z: light_vertex_component(
                light.ambient_light.z as f64,
                light.directed_light.z as f64,
                incoming,
            ) as f32,
            w: 255.0,
        };
    }
}

/// `shadow` outcome in `players.ts`: plane visibility plus the
/// optional impact-mark poly request.
#[derive(Clone, Debug)]
pub struct PlayerShadowDecision {
    pub visible: bool,
    pub plane: f64,
    pub mark: Option<ImpactMarkRequest>,
}

/// Shadow plane over the down-trace in `shadow` (`players.ts`):
/// `fraction == 1.0` (or a non-clear solidity) is invisible,
/// otherwise the trace end height plus one.
pub fn player_shadow_plane(fraction: f64, end_z: f64, solid_clear: bool) -> Option<f64> {
    if fraction == 1.0 || !solid_clear {
        None
    } else {
        Some(f(end_z + 1.0))
    }
}

/// `shadow` decision in `players.ts` after the host trace: visible
/// plane plus the optional `shadows == 1` impact mark request. The
/// delta/shadows gates run before the trace result is read, as in TS.
pub fn player_shadow_decision(
    shadows: i32,
    invis: bool,
    trace: &PlayerTraceResult,
    legs_yaw: f64,
    shader: Option<SceneShader>,
) -> Result<PlayerShadowDecision, String> {
    if shadows == 0 || invis {
        return Ok(PlayerShadowDecision {
            visible: false,
            plane: 0.0,
            mark: None,
        });
    }
    let Some(plane) = player_shadow_plane(trace.fraction, trace.end.z as f64, trace.solid_clear)
    else {
        return Ok(PlayerShadowDecision {
            visible: false,
            plane: 0.0,
            mark: None,
        });
    };
    if shadows != 1 {
        return Ok(PlayerShadowDecision {
            visible: true,
            plane,
            mark: None,
        });
    }
    if !trace.has_plane {
        return Err("Player shadow hit has no contact plane".to_string());
    }
    let alpha = f(1.0 - trace.fraction);
    let mark = ImpactMarkRequest {
        shader,
        origin: trace.end,
        direction: trace.plane_normal,
        orientation: legs_yaw,
        color: Vec4 {
            x: alpha as f32,
            y: alpha as f32,
            z: alpha as f32,
            w: 1.0,
        },
        alpha_fade: false,
        radius: 24.0,
        temporary: true,
    };
    Ok(PlayerShadowDecision {
        visible: true,
        plane,
        mark: Some(mark),
    })
}

/// Wake quad over the water trace end in `splash` (`players.ts`).
pub fn splash_poly(trace_end: Vec3, shader: Option<SceneShader>) -> RefPoly {
    let vertex = |dx: f32, dy: f32, s: f32, t: f32| RefPolyVertex {
        position: Vec3 {
            x: trace_end.x + dx,
            y: trace_end.y + dy,
            z: trace_end.z,
        },
        tex_coord: Vec2 { x: s, y: t },
        color: Vec4 {
            x: 255.0,
            y: 255.0,
            z: 255.0,
            w: 255.0,
        },
    };
    RefPoly {
        shader,
        vertices: vec![
            vertex(-32.0, -32.0, 0.0, 0.0),
            vertex(-32.0, 32.0, 0.0, 1.0),
            vertex(32.0, 32.0, 1.0, 1.0),
            vertex(32.0, -32.0, 1.0, 0.0),
        ],
    }
}

/// Sprite shader slot in `sprites` (`players.ts`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpriteKind {
    Connection,
    Balloon,
    Impressive,
    Excellent,
    Gauntlet,
    Defend,
    Assist,
    Capture,
    Friend,
}

/// `sprites` choice in `players.ts` (pure): the first matching eFlags
/// medal/connection flag wins, else the team-friend sprite.
pub fn sprite_shader_kind(
    e_flags: i32,
    snap_team: i32,
    ci_team: i32,
    game_type: i32,
    draw_friend: bool,
) -> Option<SpriteKind> {
    for (flag, kind) in [
        (0x2000, SpriteKind::Connection),
        (0x1000, SpriteKind::Balloon),
        (0x8000, SpriteKind::Impressive),
        (8, SpriteKind::Excellent),
        (64, SpriteKind::Gauntlet),
        (0x10000, SpriteKind::Defend),
        (0x20000, SpriteKind::Assist),
        (0x800, SpriteKind::Capture),
    ] {
        if e_flags & flag != 0 {
            return Some(kind);
        }
    }
    if e_flags & EF_DEAD == 0 && snap_team == ci_team && game_type >= GT_TEAM && draw_friend {
        return Some(SpriteKind::Friend);
    }
    None
}

/// `sprite` placement in `players.ts` (pure): 48 above the lerp origin,
/// radius 10, third-person flag for the first-person snapshot entity.
#[derive(Clone, Debug)]
pub struct SpritePlan {
    pub origin: Vec3,
    pub radius: f64,
    pub render_flags: i32,
    pub kind: SpriteKind,
}

/// `sprites` / `sprite` dispatch (pure): `None` when no sprite emits.
pub fn sprite_plan(
    e_flags: i32,
    entity_number: i32,
    snap_client_num: i32,
    snap_team: i32,
    ci_team: i32,
    game_type: i32,
    draw_friend: bool,
    rendering_third_person: bool,
    lerp_origin: Vec3,
) -> Option<SpritePlan> {
    let kind = sprite_shader_kind(e_flags, snap_team, ci_team, game_type, draw_friend)?;
    Some(SpritePlan {
        origin: Vec3 {
            x: lerp_origin.x,
            y: lerp_origin.y,
            z: lerp_origin.z + 48.0,
        },
        radius: 10.0,
        render_flags: if entity_number == snap_client_num && !rendering_third_person {
            RF_THIRD_PERSON
        } else {
            0
        },
        kind,
    })
}

/// `hasteTrail` clock step in `players.ts`: `None` when the trail
/// clock is ahead of the frame time; otherwise the advanced (and
/// clamped) trail time. The run/back animation gate runs first in TS
/// as well; the pure gate is this step's `None` plus the
/// `LEGS_RUN` / `LEGS_BACK` animation check the host performs.
pub fn haste_trail_next(trail_time: i32, time: i32) -> Option<i32> {
    if trail_time > time {
        return None;
    }
    let mut next = trail_time.wrapping_add(100);
    if next < time {
        next = time;
    }
    Some(next)
}

/// `dust` animation gate in `players.ts`: `LEGS_LANDB` / `LEGS_LAND`.
pub fn dust_trail_wanted(animation_number: i32) -> bool {
    let animation = animation_number & !ANIMATION_TOGGLE_BIT;
    animation == LEGS_LANDB || animation == LEGS_LAND
}

/// `dust` clock step in `players.ts`: `None` when the dust clock is
/// ahead of the frame time; otherwise the advanced (and clamped) time.
pub fn dust_trail_next(dust_trail_time: i32, time: i32) -> Option<i32> {
    if dust_trail_time > time {
        return None;
    }
    let mut next = dust_trail_time.wrapping_add(40);
    if next < time {
        next = time;
    }
    Some(next)
}

/// `breath` gate in `players.ts` (pure): enabled, not the
/// first-person snapshot entity, not dead, head out of water, and the
/// puff clock has elapsed.
pub fn breath_wanted(
    enable_breath: bool,
    is_snapshot_entity: bool,
    rendering_third_person: bool,
    e_flags: i32,
    contents_at_head: i32,
    breath_puff_time: i32,
    time: i32,
) -> bool {
    enable_breath
        && !(is_snapshot_entity && !rendering_third_person)
        && e_flags & EF_DEAD == 0
        && contents_at_head & MASK_WATER == 0
        && breath_puff_time <= time
}

/// `breath` smoke-puff plan in `players.ts`: 8 ahead and 4 below the
/// head along its forward/up axes, rising 8 units over 1500 ms.
pub fn breath_smoke_plan(
    head_origin: Vec3,
    axis_forward: Vec3,
    axis_up: Vec3,
    time: i32,
    shader: Option<SceneShader>,
) -> SmokePuffPlan {
    let origin = from_f64([
        head_origin.x as f64 + axis_forward.x as f64 * 8.0 + axis_up.x as f64 * -4.0,
        head_origin.y as f64 + axis_forward.y as f64 * 8.0 + axis_up.y as f64 * -4.0,
        head_origin.z as f64 + axis_forward.z as f64 * 8.0 + axis_up.z as f64 * -4.0,
    ]);
    SmokePuffPlan {
        origin,
        velocity: Vec3 {
            x: 0.0,
            y: 0.0,
            z: 8.0,
        },
        radius: 16.0,
        color: Vec4 {
            x: 1.0,
            y: 1.0,
            z: 1.0,
            w: 0.66,
        },
        duration_ms: 1500,
        start_ms: time,
        fade_in_ms: time.wrapping_add(400),
        flags: 1,
        shader,
    }
}

/// `dust` smoke-puff plan in `players.ts`: a ground dust puff sinking
/// 30 units over 500 ms at the feet.
pub fn dust_smoke_plan(pos_base: Vec3, time: i32, shader: Option<SceneShader>) -> SmokePuffPlan {
    SmokePuffPlan {
        origin: Vec3 {
            x: pos_base.x,
            y: pos_base.y,
            z: pos_base.z - 16.0,
        },
        velocity: Vec3 {
            x: 0.0,
            y: 0.0,
            z: -30.0,
        },
        radius: 24.0,
        color: Vec4 {
            x: 0.8,
            y: 0.8,
            z: 0.7,
            w: 0.33,
        },
        duration_ms: 500,
        start_ms: time,
        fade_in_ms: 0,
        flags: 0,
        shader,
    }
}

/// `(idle, walk)` legs state in `flag` (`players.ts`).
pub fn flag_legs_state(legs_anim: i32) -> (bool, bool) {
    let legs = legs_anim & !ANIMATION_TOGGLE_BIT;
    (
        legs == LEGS_IDLE || legs == LEGS_IDLECR,
        legs == LEGS_WALK || legs == LEGS_WALKCR,
    )
}

/// Flag lerp animation in `flag` (`players.ts`): `FLAG_STAND` while
/// idle/walking, otherwise `FLAG_RUN`.
pub fn flag_animation(legs_anim: i32) -> i32 {
    let (idle, walk) = flag_legs_state(legs_anim);
    if idle || walk {
        FLAG_STAND
    } else {
        FLAG_RUN
    }
}

/// Flag swing target in `flag` (`players.ts`): `None` when the pole is
/// near-vertical; otherwise the yaw between the pole forward and the
/// travel direction. The swing step itself is [`swing_angles`].
pub fn flag_yaw_target(pole_axis: &Axis, velocity: Vec3) -> Option<f64> {
    let delta = to_f64(velocity);
    let direction = normalize_f64([delta[0], delta[1], delta[2] + 100.0]);
    let forward = to_f64(pole_axis.forward);
    let left = to_f64(pole_axis.left);
    let up = to_f64(pole_axis.up);
    if dot_f64(up, direction).abs() < f(0.9) {
        let angle = f(dot_f64(forward, direction).clamp(-1.0, 1.0).acos());
        let degrees = f(f(angle * 180.0) / f(std::f64::consts::PI));
        let mut yaw = if dot_f64(left, direction) < 0.0 {
            f(360.0 - degrees)
        } else {
            degrees
        };
        if yaw < 0.0 {
            yaw = f(yaw + 360.0);
        }
        if yaw > 360.0 {
            yaw = f(yaw - 360.0);
        }
        Some(yaw)
    } else {
        None
    }
}

/// Flag-frame update in `flag` (`players.ts`): swing yaw toward the
/// travel direction (skipped while idle), then the flag lerp-frame
/// step (`FLAG_STAND` / `FLAG_RUN`). Flag pole/flag entity emission
/// stays host-side (the host reads `flag.lerp` for the flap frame).
pub fn update_flag_frame<H: PlayerPresentationHost>(
    host: &mut H,
    ci: &ClientInfo,
    flag: &mut PoseLerpFrame,
    legs_anim: i32,
    pole_axis: &Axis,
    velocity: Vec3,
    time: i32,
    frame_time_ms: i32,
    animation_speed_zero: bool,
    debug_animation: bool,
) -> Result<(), String> {
    let (idle, _) = flag_legs_state(legs_anim);
    if !idle {
        if let Some(target) = flag_yaw_target(pole_axis, velocity) {
            let (angle, swinging) = swing_angles(
                target,
                25.0,
                90.0,
                0.15,
                frame_time_ms,
                flag.yaw_angle,
                flag.yawing,
            );
            flag.yaw_angle = angle;
            flag.yawing = swinging;
        }
    }
    let animations = client_animation_cells(ci);
    let mut prints = Vec::new();
    run_lerp_frame(
        &animations,
        &mut flag.lerp,
        &RunLerpFrameInput {
            time_ms: time as i64,
            new_animation: flag_animation(legs_anim) as i64,
            speed_scale: 1.0,
            no_player_animations: animation_speed_zero,
        },
        &mut prints,
    )?;
    if debug_animation {
        for message in &prints {
            host.print(message);
        }
    }
    Ok(())
}

/// Skull-trail slot for an entity number in `tokens` (`players.ts`):
/// `None` when the entity number has no trail (corpses carry
/// non-client entity numbers; the slots are client-indexed).
pub fn skull_trail_index(trails: &[SkullTrail], entity_number: i32) -> Option<usize> {
    if (0..trails.len() as i32).contains(&entity_number) {
        Some(entity_number as usize)
    } else {
        None
    }
}

/// `tokens` trail step in `players.ts`: shift-and-insert the origin
/// then pull each position within 30 units of the previous one.
/// `tokens` is `min(generic1, 10)`.
pub fn step_skull_trail(trail: &mut SkullTrail, lerp_origin: Vec3, generic1: i32) {
    let tokens = generic1.min(10);
    if tokens == 0 {
        trail.num_positions = 0;
        return;
    }
    if trail.num_positions < tokens {
        for _ in 0..(tokens - trail.num_positions) {
            let len = trail.num_positions.clamp(0, trail.positions.len() as i32) as usize;
            for j in (1..len).rev() {
                trail.positions[j] = trail.positions[j - 1];
            }
            trail.positions[0] = lerp_origin;
        }
    }
    trail.num_positions = tokens;
    let mut origin = to_f64(lerp_origin);
    let clamped = trail.num_positions.clamp(0, trail.positions.len() as i32) as usize;
    for index in 0..clamped {
        let position = to_f64(trail.positions[index]);
        let delta = [
            position[0] - origin[0],
            position[1] - origin[1],
            position[2] - origin[2],
        ];
        if length_f64(delta) > 30.0 {
            let pulled = normalize_f64(delta);
            trail.positions[index] = from_f64([
                origin[0] + pulled[0] * 30.0,
                origin[1] + pulled[1] * 30.0,
                origin[2] + pulled[2] * 30.0,
            ]);
        }
        origin = to_f64(trail.positions[index]);
    }
}

/// Skull facing axis in `tokens` (`players.ts`): forward along the
/// horizontal segment, left = cross(forward, up).
pub fn skull_axis(origin: Vec3, position: Vec3) -> Axis {
    let origin = to_f64(origin);
    let position = to_f64(position);
    let forward = normalize_f64([origin[0] - position[0], origin[1] - position[1], 0.0]);
    let up = [0.0, 0.0, 1.0];
    Axis {
        forward: from_f64(forward),
        left: from_f64(cross_f64(forward, up)),
        up: from_f64(up),
    }
}

/// Skull bob offset in `tokens` (`players.ts`): 10 units on the
/// sphere angle advanced 5000 - 500 per slot.
pub fn skull_bob(time: i32, index: i32) -> f64 {
    let angle = sphere_angle(
        time.wrapping_add(5000)
            .wrapping_sub(500i32.wrapping_mul(index)),
        16,
    );
    f(f(angle.sin()) * 10.0)
}

/// One kamikaze head + trail orbit (`kamikaze` in `players.ts`):
/// the host emits the head model, then the trail model (with the
/// left axis negated when `flip_trail`).
#[derive(Clone, Debug)]
pub struct KamikazeOrbit {
    pub origin: Vec3,
    pub axis: Axis,
    pub flip_trail: bool,
}

/// Single-subtraction `2π` clamp in `kamikaze` (`players.ts`).
fn wrap_kamikaze_angle(angle: f64) -> f64 {
    let mut angle = angle;
    if angle > f(std::f64::consts::PI * 2.0) {
        angle = f(angle - f(f(std::f64::consts::PI) * 2.0));
    }
    angle
}

/// Orbit axis from a horizontal direction in `kamikaze` (`players.ts`):
/// `axis = [cross(side, up), side, up]` with `side` normalized.
fn kamikaze_orbit_axis(direction: [f64; 3]) -> Axis {
    let side = normalize_f64([direction[0], direction[1], 0.0]);
    let up = [0.0, 0.0, 1.0];
    Axis {
        forward: from_f64(cross_f64(side, up)),
        left: from_f64(side),
        up: from_f64(up),
    }
}

/// `kamikaze` orbit plan in `players.ts` (pure): one dead orbit or
/// three live orbits around the torso origin.
pub fn kamikaze_orbits(dead: bool, time: i32, torso_origin: Vec3) -> Vec<KamikazeOrbit> {
    let torso = to_f64(torso_origin);
    if dead {
        let angle = wrap_kamikaze_angle(sphere_angle(time, 7));
        let x = f(f(angle.sin()) * 20.0);
        let y = f(f(angle.cos()) * 20.0);
        let angle2 = sphere_angle(time, 4);
        let direction = [x, y, f(15.0 + f(f(angle2.sin()) * 8.0))];
        let origin = from_f64([
            torso[0] + direction[0],
            torso[1] + direction[1],
            torso[2] + direction[2],
        ]);
        return vec![KamikazeOrbit {
            origin,
            axis: kamikaze_orbit_axis(direction),
            flip_trail: false,
        }];
    }
    let mut orbits = Vec::new();
    let angle = sphere_angle(time, 4);
    let direction = [
        f(f(angle.cos()) * 20.0),
        f(f(angle.sin()) * 20.0),
        f(f(angle.cos()) * 20.0),
    ];
    let origin = from_f64([
        torso[0] + direction[0],
        torso[1] + direction[1],
        torso[2] + direction[2],
    ]);
    let mut yaw = f(f(f(angle * 180.0) / f(std::f64::consts::PI)) + 90.0);
    if yaw > 360.0 {
        yaw = f(yaw - 360.0);
    }
    let axis = qvm_angles_to_axis(Vec3 {
        x: f(f(angle.sin()) * 30.0) as f32,
        y: yaw as f32,
        z: 0.0,
    });
    orbits.push(KamikazeOrbit {
        origin,
        axis,
        flip_trail: true,
    });
    let angle = wrap_kamikaze_angle(f(sphere_angle(time, 4) + f(std::f64::consts::PI)));
    let direction = [
        f(f(angle.sin()) * 20.0),
        f(f(angle.cos()) * 20.0),
        f(f(angle.cos()) * 20.0),
    ];
    let origin = from_f64([
        torso[0] + direction[0],
        torso[1] + direction[1],
        torso[2] + direction[2],
    ]);
    let mut yaw = f(360.0 - f(f(angle * 180.0) / f(std::f64::consts::PI)));
    if yaw > 360.0 {
        yaw = f(yaw - 360.0);
    }
    let axis = qvm_angles_to_axis(Vec3 {
        x: f(f((angle - f(0.5 * std::f64::consts::PI)).cos()) * 30.0) as f32,
        y: yaw as f32,
        z: 0.0,
    });
    orbits.push(KamikazeOrbit {
        origin,
        axis,
        flip_trail: false,
    });
    let angle = wrap_kamikaze_angle(f(sphere_angle(time, 3) + f(0.5 * std::f64::consts::PI)));
    let direction = [f(f(angle.sin()) * 20.0), f(f(angle.cos()) * 20.0), 0.0];
    let origin = from_f64([
        torso[0] + direction[0],
        torso[1] + direction[1],
        torso[2] + direction[2],
    ]);
    orbits.push(KamikazeOrbit {
        origin,
        axis: kamikaze_orbit_axis(direction),
        flip_trail: false,
    });
    orbits
}

/// `EF_KAMIKAZE` gate in `missionPowerups` (`players.ts`).
pub fn kamikaze_wanted(e_flags: i32) -> bool {
    e_flags & EF_KAMIKAZE != 0
}

/// Invulnerability shell gate in `missionPowerups` (`players.ts`):
/// active, or within 250 ms of the last stop.
pub fn invulnerability_shell_visible(
    invulnerable: bool,
    invulnerability_stop_time: i32,
    time: i32,
) -> bool {
    invulnerable || time.wrapping_sub(invulnerability_stop_time) < 250
}

/// Invulnerability shell scale in `missionPowerups` (`players.ts`):
/// grows over the first 250 ms, shrinks over the last 250 ms.
pub fn invulnerability_scale(since_start: i32, since_stop: i32) -> f64 {
    if since_start < 250 {
        f(f(since_start as f64) / 250.0)
    } else if since_stop < 250 {
        f(f(250i32.wrapping_sub(since_stop) as f64) / 250.0)
    } else {
        1.0
    }
}

/// Medkit gate in `missionPowerups` (`players.ts`): a usage time
/// within the last 500 ms.
pub fn medkit_visible(medkit_usage_time: i32, time: i32) -> bool {
    medkit_usage_time != 0 && time.wrapping_sub(medkit_usage_time) < 500
}

/// Medkit rise offset in `missionPowerups` (`players.ts`).
pub fn medkit_rise(elapsed: i32) -> f64 {
    f(-24.0 + f(f(f(elapsed as f64) * 80.0) / 500.0))
}

/// Medkit fade channel in `missionPowerups` (`players.ts`).
pub fn medkit_alpha(elapsed: i32) -> i32 {
    if elapsed > 400 {
        (f(255.0 - f(f(f(elapsed.wrapping_sub(1000) as f64) * 255.0) / 100.0)) as i32) & 255
    } else {
        255
    }
}

// ---------------------------------------------------------------------------
// Live layer: legs/torso frame orchestration and `player` body gates
// ---------------------------------------------------------------------------
// Frame-assembly legs for `animation`, `flag`, `trailItem` and `sprite` in
// `src/content/q3/presentation/players.ts`, plus the `player()` body
// orchestration gates (render flags, default-model early returns, weapon
// and powerup placement). Pose (`calculatePlayerPose`), tag attachment
// (`positionEntityOnTag`) and the `addPlayerWeapon` view-model body live
// in sibling crates; the host resolves those through its seams.

/// `animation` frame copy in `players.ts`: after the legs/torso
/// lerp-frame steps, the current frames land on the legs/torso ref
/// entities (`oldFrame`, `frame`, `backLerp`). Call only when
/// `animate_player_frames` ran (not the `noPlayerAnimations` early
/// return, which leaves the entities' create frames alone).
pub fn apply_animation_frames(
    legs: &mut RefModelEntity,
    torso: &mut RefModelEntity,
    player: &ClientPlayerEntity,
) {
    legs.old_frame = player.legs.lerp.old_frame;
    legs.frame = player.legs.lerp.frame;
    legs.back_lerp = player.legs.lerp.back_lerp;
    torso.old_frame = player.torso.lerp.old_frame;
    torso.frame = player.torso.lerp.frame;
    torso.back_lerp = player.torso.lerp.back_lerp;
}

/// `flag` frame copy in `players.ts`: the flag lerp frame lands on the
/// flap entity and the flap axis follows the flag yaw
/// (`qvmAnglesToAxis((0, yawAngle, 0))`). Call after
/// `update_flag_frame`; pole/flap emission stays host-side.
pub fn apply_flag_frame(flag: &mut RefModelEntity, frame: &PoseLerpFrame) {
    flag.old_frame = frame.lerp.old_frame;
    flag.frame = frame.lerp.frame;
    flag.back_lerp = frame.lerp.back_lerp;
    flag.axis = qvm_angles_to_axis(Vec3 {
        x: 0.0,
        y: frame.yaw_angle as f32,
        z: 0.0,
    });
}

/// `trailItem` placement in `players.ts` (legacy flag fallback when
/// `!ci.newAnims`): 16 behind the lerp origin on the yaw forward axis
/// and 16 up, with the item yawed 90 degrees from the player yaw.
#[derive(Clone, Debug, PartialEq)]
pub struct TrailItemPlacement {
    pub origin: Vec3,
    pub axis: Axis,
}

/// `trailItem` geometry in `players.ts`.
pub fn trail_item_placement(lerp_origin: Vec3, lerp_yaw: f32) -> TrailItemPlacement {
    let ahead = qvm_angles_to_axis(Vec3 {
        x: 0.0,
        y: lerp_yaw,
        z: 0.0,
    });
    let back = ahead.forward;
    TrailItemPlacement {
        origin: Vec3 {
            x: lerp_origin.x + back.x * -16.0,
            y: lerp_origin.y + back.y * -16.0,
            z: lerp_origin.z + back.z * -16.0 + 16.0,
        },
        axis: qvm_angles_to_axis(Vec3 {
            x: 0.0,
            y: lerp_yaw + 90.0,
            z: 0.0,
        }),
    }
}

/// `trailItem` model entity in `players.ts`.
pub fn trail_item_entity(model: SceneModel, lerp_origin: Vec3, lerp_yaw: f32) -> RefModelEntity {
    let placement = trail_item_placement(lerp_origin, lerp_yaw);
    let mut item = create_model_entity(model);
    item.origin = placement.origin;
    item.axis = placement.axis;
    item
}

/// `sprite` sprite entity in `players.ts`: the plan origin/radius/flags
/// plus the resolved medal shader and the white byte color.
pub fn sprite_entity(plan: &SpritePlan, shader: Option<SceneShader>) -> RefSpriteEntity {
    let mut sprite = create_sprite_entity();
    sprite.origin = plan.origin;
    sprite.radius = plan.radius;
    sprite.shaded.render_flags = plan.render_flags;
    sprite.shaded.custom_shader = shader;
    sprite.shaded.shader_rgba = Vec4 {
        x: 255.0,
        y: 255.0,
        z: 255.0,
        w: 255.0,
    };
    sprite
}

/// `player` early exit in `players.ts` (the frame stops before the
/// legs/torso/head sections it gates).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlayerEarlyReturn {
    /// `!ci.infoValid`: the frame stops.
    NotInfoValid,
    /// First-person snapshot entity in camera mode: the frame stops.
    CameraMode,
    /// Legs or torso model is `default`: legs submit, then the frame stops.
    LegsOrTorsoDefault,
    /// Head model is `default`: torso and mission powerups submit, then
    /// the frame stops before head/weapon/powerups.
    HeadDefault,
}

/// `player` body orchestration in `players.ts` (pure). The host reads
/// `tokens_wanted` before `early_return` (skull trails run before the
/// default-model returns) and otherwise submits legs, then torso, then
/// head through `submit_powerup_passes`, calling `present_player_weapon`
/// and `emit_powerup_plan` at the planned points.
#[derive(Clone, Debug, PartialEq)]
pub struct PlayerBodyPlan {
    pub early_return: Option<PlayerEarlyReturn>,
    pub render_flags: i32,
    pub body_visible: bool,
    pub tokens_wanted: bool,
    pub submit_torso: bool,
    pub mission_powerups: bool,
    pub submit_head: bool,
    pub breath_dust: bool,
    pub weapon_wanted: bool,
    pub powerups_wanted: bool,
}

/// `player` gates in `players.ts`. `legs_default` / `torso_default` /
/// `head_default` are the hosts' `SceneModel::Default` checks
/// (`Model.default` in `players.ts`); `shadow_visible` is the
/// `shadow()` visibility the host resolved from its trace.
pub fn player_body_plan(
    client_num: i32,
    entity_number: i32,
    snap_client_num: i32,
    info_valid: bool,
    camera_mode: bool,
    rendering_third_person: bool,
    shadows: i32,
    shadow_visible: bool,
    missionpack: bool,
    game_type: i32,
    body_hidden: bool,
    legs_default: bool,
    torso_default: bool,
    head_default: bool,
) -> Result<PlayerBodyPlan, String> {
    if !(0..64).contains(&client_num) {
        return Err("Bad clientNum on player entity".to_string());
    }
    let body_visible = !body_hidden;
    if !info_valid {
        return Ok(PlayerBodyPlan {
            early_return: Some(PlayerEarlyReturn::NotInfoValid),
            render_flags: 0,
            body_visible,
            tokens_wanted: false,
            submit_torso: false,
            mission_powerups: false,
            submit_head: false,
            breath_dust: false,
            weapon_wanted: false,
            powerups_wanted: false,
        });
    }
    let mut render_flags = 0;
    if entity_number == snap_client_num {
        if !rendering_third_person {
            render_flags = RF_THIRD_PERSON;
        } else if camera_mode {
            return Ok(PlayerBodyPlan {
                early_return: Some(PlayerEarlyReturn::CameraMode),
                render_flags: 0,
                body_visible,
                tokens_wanted: false,
                submit_torso: false,
                mission_powerups: false,
                submit_head: false,
                breath_dust: false,
                weapon_wanted: false,
                powerups_wanted: false,
            });
        }
    }
    if shadows == 3 && shadow_visible {
        render_flags |= RF_SHADOW_PLANE;
    }
    render_flags |= RF_LIGHTING_ORIGIN;
    let tokens_wanted = missionpack && game_type == GT_HARVESTER;
    if legs_default || torso_default {
        return Ok(PlayerBodyPlan {
            early_return: Some(PlayerEarlyReturn::LegsOrTorsoDefault),
            render_flags,
            body_visible,
            tokens_wanted,
            submit_torso: false,
            mission_powerups: false,
            submit_head: false,
            breath_dust: false,
            weapon_wanted: false,
            powerups_wanted: false,
        });
    }
    if head_default {
        return Ok(PlayerBodyPlan {
            early_return: Some(PlayerEarlyReturn::HeadDefault),
            render_flags,
            body_visible,
            tokens_wanted,
            submit_torso: true,
            mission_powerups: missionpack,
            submit_head: false,
            breath_dust: false,
            weapon_wanted: false,
            powerups_wanted: false,
        });
    }
    Ok(PlayerBodyPlan {
        early_return: None,
        render_flags,
        body_visible,
        tokens_wanted,
        submit_torso: true,
        mission_powerups: missionpack,
        submit_head: true,
        breath_dust: body_visible && missionpack,
        weapon_wanted: true,
        powerups_wanted: true,
    })
}

/// `player` weapon placement in `players.ts`
/// (`addPlayerWeapon(torso, null, entity, ci.team)`): runs only on the
/// full frame (head model present); the view-model body stays in the
/// weapons layer behind the `add_player_weapon` seam.
pub fn present_player_weapon<H: PlayerPresentationHost>(
    host: &mut H,
    plan: &PlayerBodyPlan,
    torso: &RefModelEntity,
    entity_number: i32,
    team: i32,
) {
    if plan.weapon_wanted {
        host.add_player_weapon(torso.clone(), entity_number, team);
    }
}

#[cfg(test)]
mod parity_tests {
    use super::*;

    #[test]
    fn powerup_emission_plan_uses_canonical_q3_bits() {
        let plan = powerup_emission_plan(
            (1 << PW_QUAD)
                | (1 << PW_HASTE)
                | (1 << PW_FLIGHT)
                | (1 << PW_REDFLAG)
                | (1 << PW_BLUEFLAG)
                | (1 << PW_NEUTRALFLAG),
        );
        assert!(plan.quad_light);
        assert!(plan.flight_sound);
        assert!(plan.haste_trail);
        assert_eq!(
            plan.flag_models,
            vec![FlagKind::Red, FlagKind::Blue, FlagKind::Neutral]
        );
        // PW_INVIS (bit 4) must not trigger quad_light.
        let invis = powerup_emission_plan(1 << PW_INVIS);
        assert!(!invis.quad_light);
        assert!(!invis.flight_sound);
        assert!(!invis.haste_trail);
        assert!(invis.flag_models.is_empty());
    }
}
