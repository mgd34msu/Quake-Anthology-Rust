// NEEDS-LIB-REGISTRATION: pub mod app_selected_weapon; in crates/quake-app/src/lib.rs
// SPDX-License-Identifier: GPL-2.0-or-later
//! Selected Q3 weapon + supplemental presentation live layer.
//! Port of `src/app/bootstrap/q3-selected-weapon.ts`
//! (`SelectedQ3WeaponPresenter`) and
//! `src/app/bootstrap/selected-q3-presentation.ts`
//! (`ApplicationSelectedQ3Presentation`, `ApplicationSelectedQ3Presentations`).
//!
//! The host loads gun/hand/barrel/flash model assets and drives cgame
//! scenes. This module owns shader/flag selection, barrel spin state,
//! view-pose composition, frame/audio admission guards and collection
//! lifecycle over the `q3_weapon_pose`, `q3_ref_entity` and scene-option
//! kernels plus the `scores::weapon_*` stem paths. The live remainder
//! adds the stateful presenter (`SelectedWeaponPresenter`: torso lerp
//! frame, view/world barrels, game random, evicting animation/model
//! caches, `world`/`frame` pass and attachment plans) and the
//! supplemental-presentation initialize/prepare/close sequencing
//! (baseline seeding, audio admission/flush, effect-frame and
//! draw-frame plans, aggregate cleanup failures, seat planning).
//!
//! Divergences: TS loads are `Promise`s cached with
//! `cacheEvictingRejection`; the Rust caches are synchronous and store
//! the settled value (`None` models stay cached, failures are never
//! stored, so a later lookup retries). Scene entities, asset IO, tag
//! sampling and cgame services stay host-bound: plans carry the exact
//! paths, orders, flags and guards the host executes.

use std::collections::HashMap;

use quake_content::q3_animation::{run_lerp_frame, Animation, LerpFrame, RunLerpFrameInput};
use quake_content::q3_animation_config::PlayerAnimationConfig;
use quake_content::q3_presentation_runtime::{parse_hardware, Q3Hardware};
use quake_content::q3_ref_entity::{
    RF_DEPTHHACK, RF_FIRST_PERSON, RF_LIGHTING_ORIGIN, RF_MINLIGHT, RF_THIRD_PERSON,
};
use quake_content::q3_weapon_pose::{
    barrel_step, q3_weapon_view_pose, torso_weapon_frame as kernel_torso_weapon_frame,
    Q3WeaponViewMotion,
};
use quake_core::game_numeric::GameRandom;

use crate::app_mod_presentation::ApplicationModPresentationsOptions;

/// Powerup bit: quad (`1 << Powerup.PW_QUAD`, ordinal 1).
pub const PW_QUAD_BIT: i32 = 1 << 1;
/// Powerup bit: battlesuit (`1 << Powerup.PW_BATTLESUIT`, ordinal 2).
pub const PW_BATTLESUIT_BIT: i32 = 1 << 2;
/// Powerup bit: invisibility (`1 << Powerup.PW_INVIS`, ordinal 4).
pub const PW_INVIS_BIT: i32 = 1 << 4;

/// Fallback hand model (`shotgun_hand.md3` in TS).
pub const SHOTGUN_HAND_PATH: &str = "models/weapons2/shotgun/shotgun_hand.md3";
/// Default weapon tag (`tag_weapon` in TS).
pub const DEFAULT_WEAPON_TAG: &str = "tag_weapon";
/// Barrel attachment tag (`tag_barrel`).
pub const BARREL_TAG: &str = "tag_barrel";
/// Flash attachment tag (`tag_flash`).
pub const FLASH_TAG: &str = "tag_flash";
/// Unit scale for weapon parts (`unit` in TS).
pub const UNIT_SCALE: [f64; 3] = [1.0, 1.0, 1.0];
/// Flash visibility window after the last shot (ms).
pub const FLASH_WINDOW_MS: i64 = 20;

/// Continuous-fire weapons (`weapon === 1 || 6 || 10`).
pub fn is_continuous_weapon(weapon: i64) -> bool {
    matches!(weapon, 1 | 6 | 10)
}

fn f(x: f64) -> f64 {
    (x as f32) as f64
}

/// `qvmAngleMod` (`core/math.ts`): quantize to 360/65536 steps —
/// `f((trunc(f(f(angle) * f(65536 / 360))) & 65535) * f(360 / 65536))`.
/// Out-of-int32-range input truncates to `INT_MIN` first (whose low
/// 16 bits are 0), so it yields 0. The `quake_core` plain `% 360`
/// mod is not the QVM word quantization the barrel snap needs.
fn qvm_angle_mod(angle: f64) -> f64 {
    let scaled = f(f(angle) * f(65536.0 / 360.0));
    let word = if (-2147483648.0..2147483648.0).contains(&scaled) {
        (scaled.trunc() as i32) & 0xffff
    } else {
        0
    };
    f((word as f64) * f(360.0 / 65536.0))
}

/// World-weapon shader plan (`powerups/invisibility`, battle/quad).
#[derive(Clone, Debug, PartialEq)]
pub struct WorldShaderPlan {
    pub gun_shader: Option<&'static str>,
    pub extra_shaders: Vec<&'static str>,
}

/// Shader selection for `world()` (`invisible` suppresses battle/quad).
pub fn world_shader_plan(powerups: i32) -> WorldShaderPlan {
    let invisible = (powerups & PW_INVIS_BIT) != 0;
    let mut extra = Vec::new();
    if !invisible {
        if (powerups & PW_BATTLESUIT_BIT) != 0 {
            extra.push("powerups/battleWeapon");
        }
        if (powerups & PW_QUAD_BIT) != 0 {
            extra.push("powerups/quadWeapon");
        }
    }
    WorldShaderPlan {
        gun_shader: if invisible {
            Some("powerups/invisibility")
        } else {
            None
        },
        extra_shaders: extra,
    }
}

/// World pass visibility (`view undefined || !visible || path === ""`).
pub fn world_weapon_visible(view_present: bool, visible: bool, path_empty: bool) -> bool {
    view_present && visible && !path_empty
}

/// Flash visibility (`continuous || time - lastFire <= 20`).
pub fn flash_visible(firing: bool, weapon: i64, time_ms: i64, last_fire_ms: Option<i64>) -> bool {
    if is_continuous_weapon(weapon) && firing {
        return true;
    }
    last_fire_ms.is_some_and(|last| time_ms - last <= FLASH_WINDOW_MS)
}

/// Flash muzzle roll (`fround(random.crandom() * 10)`; random is host).
pub fn flash_roll(crandom: f64) -> f64 {
    f(crandom * 10.0)
}

/// One barrel step (`Q3WeaponBarrel::step` → `{ angle, stopped }`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BarrelStep {
    pub angle: f64,
    pub stopped: bool,
}

/// Machinegun barrel spin state (`Q3WeaponBarrel` in TS).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct WeaponBarrel {
    pub time: i64,
    pub angle: f64,
    pub spinning: bool,
}

impl WeaponBarrel {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn step(&mut self, time_ms: i64, firing: bool) -> BarrelStep {
        let (next, stopped) = barrel_step(
            self.angle,
            self.spinning,
            firing,
            time_ms as i32,
            self.time as i32,
        );
        // State (`time`/`angle`/`spinning`) only advances on a spin
        // toggle; the stored angle is `qvmAngleMod(angle)` (f32 pipe)
        // while the returned angle stays unmodded.
        if self.spinning != firing {
            self.time = time_ms;
            self.angle = qvm_angle_mod(next);
            self.spinning = firing;
        }
        BarrelStep {
            angle: next,
            stopped,
        }
    }
}

/// View weapon render flags (`MINLIGHT | FIRST_PERSON | DEPTHHACK`).
pub fn view_weapon_flags() -> i32 {
    RF_MINLIGHT | RF_FIRST_PERSON | RF_DEPTHHACK
}

/// World weapon render flags (`LIGHTING_ORIGIN | (personal ? THIRD_PERSON)`).
pub fn world_weapon_flags(personal_model: bool) -> i32 {
    if personal_model {
        RF_LIGHTING_ORIGIN | RF_THIRD_PERSON
    } else {
        RF_LIGHTING_ORIGIN
    }
}

/// One view-pose result (`q3WeaponViewPose` composition).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WeaponViewPose {
    pub origin: [f64; 3],
    pub angles: [f64; 3],
}

/// Bob sign bit (`(bobCycle & 128) >> 7` into `q3WeaponViewPose`).
pub fn bob_sign_bit(bob_cycle: i64) -> i32 {
    (bob_cycle as i32 & 128) >> 7
}

/// Bob fraction sine (`abs(sin(((bobCycle & 127) / 127) * PI))`).
pub fn bob_fraction_sine(bob_cycle: i64) -> f64 {
    (((bob_cycle as i32 & 127) as f64 / 127.0) * std::f64::consts::PI)
        .sin()
        .abs()
}

/// Weapon view pose (`CG_CalculateWeaponPosition` via `q3_weapon_pose`).
///
/// `bob_cycle` bits: bit 7 selects the bob sign, bits 0..7 the cycle
/// fraction (`(bobCycle & 127) / 127 * PI`). Landing uses `landTime 0`.
/// Composition delegates to the `q3_weapon_view_pose` kernel so the
/// `add3` f32 rounding and land-window origin handling match TS
/// exactly (plain f64 adds do not).
pub fn weapon_view_pose(
    origin: [f64; 3],
    angles: [f64; 3],
    time_ms: i64,
    horizontal_speed: f64,
    bob_cycle: i64,
) -> WeaponViewPose {
    let pose = q3_weapon_view_pose(Q3WeaponViewMotion {
        origin,
        angles,
        time_milliseconds: time_ms as i32,
        horizontal_speed,
        bob_cycle: bob_sign_bit(bob_cycle),
        bob_fraction_sine: bob_fraction_sine(bob_cycle),
        land_time: 0,
        land_change: 0.0,
    });
    WeaponViewPose {
        origin: pose.origin,
        angles: pose.angles,
    }
}

/// View FOV offset (`fround(fround(scale) * fround(max(0, fov - above)))`).
pub fn view_fov_offset(fov: Option<(f64, f64)>, field_of_view: f64) -> f64 {
    match fov {
        None => 0.0,
        Some((scale, above)) => f(f(scale) * f((field_of_view - above).max(0.0))),
    }
}

/// Hand/attachment placement origin (`add3` chain over the view axis).
///
/// `axis[0..3]` is `qvmAnglesToAxis(angles)`: forward, left, up.
pub fn weapon_anchor_origin(
    position: [f64; 3],
    axis: [[f64; 3]; 3],
    offset: [f64; 3],
    fov_offset: f64,
) -> [f64; 3] {
    // TS: every `scale3`/`add3` frounds, and the z sum is frounded
    // before scaling: `scale3(axis[2], fround(offset.z + fovOffset))`.
    let z_offset = f(offset[2] + fov_offset);
    let scale =
        |row: [f64; 3], amount: f64| [f(row[0] * amount), f(row[1] * amount), f(row[2] * amount)];
    let add = |a: [f64; 3], b: [f64; 3]| [f(a[0] + b[0]), f(a[1] + b[1]), f(a[2] + b[2])];
    let shifted = add(
        add(scale(axis[0], offset[0]), scale(axis[1], offset[1])),
        scale(axis[2], z_offset),
    );
    add(position, shifted)
}

/// Hand model path (`modelAnchor?.path ?? stem_hand.md3`).
pub fn hand_path(model_anchor: Option<&str>, weapon_path: &str) -> String {
    match model_anchor {
        Some(path) => path.to_string(),
        None => format!("{}_hand.md3", selected_weapon_stem(weapon_path)),
    }
}

/// Warn-once key (`q3-hands-tag:{content}/{path}`).
pub fn hand_tag_warn_key(content: &str, weapon_path: &str) -> String {
    format!("q3-hands-tag:{content}/{weapon_path}")
}

/// Warn message (`Selected Q3 hands model has no {tag}; ...`).
pub fn hand_tag_warn(tag: &str) -> String {
    format!("Selected Q3 hands model has no {tag}; the weapon is not drawn.\n")
}

/// Torso weapon frame passthrough (`q3TorsoWeaponFrame` kernel rebadge).
pub fn torso_weapon_frame(
    frame: i32,
    drop_first: i32,
    attack_first: i32,
    attack2_first: i32,
) -> i32 {
    kernel_torso_weapon_frame(frame, drop_first, attack_first, attack2_first)
}

/// Hand frames with/without torso animation (`frame()` pose selection).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HandFrames {
    pub frame: i32,
    pub old_frame: i32,
    pub back_lerp: f64,
}

/// Select hand frames (animation `q3TorsoWeaponFrame` else source frames).
pub fn select_hand_frames(
    use_animation: bool,
    source: HandFrames,
    torso: HandFrames,
) -> HandFrames {
    if use_animation {
        torso
    } else {
        source
    }
}

/// Model requirement (`throw new Error("Selected Q3 weapon presentation
/// state is missing")`; the animation-config miss uses its own message).
pub fn require_view_state(view_present: bool) -> Result<(), String> {
    if view_present {
        Ok(())
    } else {
        Err("Selected Q3 weapon presentation state is missing".to_string())
    }
}

/// Animation-config missing message.
pub fn animation_missing_error() -> String {
    "Selected Q3 weapon animation configuration is missing".to_string()
}

// ---------------------------------------------------------------------------
// selected-q3-presentation.ts
// ---------------------------------------------------------------------------

/// Supplemental scene key (`source.source` / `source.content` / generation).
#[derive(Clone, Debug, PartialEq)]
pub struct SelectedPresentationKey {
    pub source_id: u64,
    pub content: String,
    pub generation: u64,
}

/// Construction options for the supplemental selected-source scene
/// (`SelectedQ3PresentationOptions` in TS: `ApplicationModPresentationsOptions`
/// plus `hardware(): "generic" | "ragepro"`). The base carries the
/// host presence/scalar facts (`assets`/`audio`/`queries`/`print`/
/// `nextFrame`/`clock`/`renderer`/`input`/`presentationMedia`/
/// `queueCommand`/`systemCinematics`); `hardware` is the `createQ3ScenePresentation`
/// discriminant consumed by `initialize`.
#[derive(Clone, Debug, PartialEq)]
pub struct SelectedQ3PresentationOptions {
    pub base: ApplicationModPresentationsOptions,
    pub hardware: Q3Hardware,
}

impl SelectedQ3PresentationOptions {
    pub fn new(base: ApplicationModPresentationsOptions, hardware: Q3Hardware) -> Self {
        Self { base, hardware }
    }

    /// Build from a `"generic" | "ragepro"` hardware tag (TS literal).
    pub fn from_hardware_tag(
        base: ApplicationModPresentationsOptions,
        tag: &str,
    ) -> Result<Self, String> {
        Ok(Self {
            base,
            hardware: parse_hardware(tag)?,
        })
    }

    /// `hardware()` discriminant for `createQ3ScenePresentation`.
    pub fn hardware(&self) -> Q3Hardware {
        self.hardware
    }

    /// `hardware()` as the TS tag string (`"generic" | "ragepro"`).
    pub fn hardware_str(&self) -> &'static str {
        self.hardware.as_str()
    }
}

impl Default for SelectedQ3PresentationOptions {
    fn default() -> Self {
        Self {
            base: ApplicationModPresentationsOptions::default(),
            hardware: Q3Hardware::Generic,
        }
    }
}

/// One seat's supplemental presentation lifecycle.
#[derive(Clone, Debug, PartialEq)]
pub struct SelectedQ3Presentation {
    pub key: SelectedPresentationKey,
    pub actor: String,
    pub seat: u32,
    pub frame: i64,
    pub busy: bool,
    pub closed: bool,
    /// `game/services/renderer !== null` after `initialize`.
    pub initialized: bool,
    /// `scene !== null` (a captured supplemental scene is retained).
    pub scene_present: bool,
    /// Pending cgame audio operations (`audio.pending(cursor)` count).
    pub audio_pending: usize,
}

impl SelectedQ3Presentation {
    pub fn new(key: SelectedPresentationKey, actor: String, seat: u32) -> Self {
        Self {
            key,
            actor,
            seat,
            frame: -1,
            busy: false,
            closed: false,
            initialized: false,
            scene_present: false,
            audio_pending: 0,
        }
    }

    /// `owns` (`!closed`, identity/content/generation, same presentation,
    /// same actor, `active && live`).
    pub fn owns(
        &self,
        source: &SelectedPresentationKey,
        seat: u32,
        actor: &str,
        active: bool,
        live: bool,
    ) -> bool {
        !self.closed
            && source.source_id == self.key.source_id
            && source.content == self.key.content
            && source.generation == self.key.generation
            && seat == self.seat
            && actor == self.actor
            && active
            && live
    }

    pub fn assert_current(
        &self,
        source: &SelectedPresentationKey,
        seat: u32,
        actor: &str,
        active: bool,
        live: bool,
    ) -> Result<(), String> {
        if self.owns(source, seat, actor, active, live) {
            Ok(())
        } else {
            Err("Selected Q3 presentation belongs to a retired source or viewer".to_string())
        }
    }

    /// `prepare` busy/ownership guard (`frame <= this.frame` skips later).
    pub fn prepare_check(&self, owns_ok: bool) -> Result<(), String> {
        if !owns_ok || self.busy {
            return Err("Selected Q3 scene source changed or is already preparing".to_string());
        }
        Ok(())
    }

    pub fn should_skip_frame(&self, frame: i64) -> bool {
        frame <= self.frame
    }

    pub fn mark_prepared(&mut self, frame: i64) {
        self.frame = frame;
    }

    /// `close` (idempotent; `audio.reset()` + `scene = null` in TS,
    /// set before the host cleanup steps run).
    pub fn close(&mut self) {
        if self.closed {
            return;
        }
        self.closed = true;
        self.audio_pending = 0;
        self.scene_present = false;
    }

    /// Uninitialized guard (`Selected Q3 presentation has not initialized`).
    pub fn require_initialized(&self, initialized: bool) -> Result<(), String> {
        if initialized {
            Ok(())
        } else {
            Err("Selected Q3 presentation has not initialized".to_string())
        }
    }
}

/// Entity generation tracking (`generations` in TS).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct EntityGenerations {
    map: HashMap<i32, String>,
}

impl EntityGenerations {
    pub fn new() -> Self {
        Self::default()
    }

    /// Numbers whose actor changed (client reset on regeneration).
    pub fn changed(&self, current: &[(i32, String)]) -> Vec<i32> {
        current
            .iter()
            .filter_map(|(number, actor)| match self.map.get(number) {
                Some(previous) if previous != actor => Some(*number),
                _ => None,
            })
            .collect()
    }

    pub fn update(&mut self, current: &[(i32, String)]) {
        for (number, actor) in current {
            self.map.insert(*number, actor.clone());
        }
    }

    /// Baseline entities (`presentationBaseline.entities` seed).
    pub fn seed(&mut self, entities: &[(i32, String)]) {
        self.update(entities);
    }
}

/// Q3 light plan (`scene.lights` → `lights` + truncated `q3Lights`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SceneLightPlan {
    pub minimum: f64,
    pub q3_truncated: usize,
}

/// Light mapping (`minimum: 0`, `q3Lights.slice(0, 32)`).
pub fn scene_light_plan(light_count: usize) -> SceneLightPlan {
    SceneLightPlan {
        minimum: 0.0,
        q3_truncated: light_count.min(Q3_LIGHT_LIMIT),
    }
}

/// Collection of seat presentations (`ApplicationSelectedQ3Presentations`).
#[derive(Clone, Debug, Default)]
pub struct SelectedPresentations {
    seats: HashMap<u32, SelectedQ3Presentation>,
    pub closed: bool,
    pub busy: bool,
}

impl SelectedPresentations {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn get(&self, seat: u32) -> Option<&SelectedQ3Presentation> {
        self.seats.get(&seat)
    }

    pub fn len(&self) -> usize {
        self.seats.len()
    }

    pub fn is_empty(&self) -> bool {
        self.seats.is_empty()
    }

    fn prepare_guard(&self) -> Result<(), String> {
        if self.closed || self.busy {
            return Err(
                "Selected Q3 presentation collection is closed or already preparing".to_string(),
            );
        }
        Ok(())
    }

    /// `prepare` entry guard (closed/busy, before the retain sweep).
    pub fn check_prepare(&self) -> Result<(), String> {
        self.prepare_guard()
    }

    pub fn insert(&mut self, seat: u32, presentation: SelectedQ3Presentation) {
        self.seats.insert(seat, presentation);
    }

    /// Retire seats no longer presented (`retainPresentations` in TS:
    /// delete from the map, then close each retired consumer; host
    /// close faults aggregate via [`seat_retirement_result`]).
    pub fn retain_presentations(&mut self, presentations: &[u32]) -> Result<(), String> {
        if self.closed {
            return Err("Selected Q3 presentation collection is closed".to_string());
        }
        for seat in self.seats.keys().copied().collect::<Vec<_>>() {
            if !presentations.contains(&seat) {
                if let Some(mut consumer) = self.seats.remove(&seat) {
                    consumer.close();
                }
            }
        }
        Ok(())
    }

    /// Retire consumers that do not own the source (`prepare` sweep).
    pub fn evict_unowned(
        &mut self,
        source: Option<&SelectedPresentationKey>,
        active: bool,
        live: bool,
    ) -> usize {
        let mut evicted = 0;
        self.seats.retain(|_, consumer| {
            let owns = match source {
                None => false,
                Some(key) => {
                    consumer.owns(key, consumer.seat, consumer.actor.as_str(), active, live)
                }
            };
            if !owns {
                evicted += 1;
            }
            owns
        });
        evicted
    }

    pub fn check_ready(&self) -> Result<(), String> {
        if self.closed {
            return Err("Selected Q3 presentation collection is closed".to_string());
        }
        Ok(())
    }

    /// `close` (closes every consumer, then clears; host faults
    /// aggregate via [`collection_cleanup_result`]).
    pub fn close(&mut self) -> Result<(), String> {
        if self.closed {
            return Ok(());
        }
        self.closed = true;
        for consumer in self.seats.values_mut() {
            consumer.close();
        }
        self.seats.clear();
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// Live remainder: `SelectedQ3WeaponPresenter` (`q3-selected-weapon.ts`).
// ---------------------------------------------------------------------------

/// Fallback animation config path (`models/players/sarge/animation.cfg`).
pub const ANIMATION_CFG_PATH: &str = "models/players/sarge/animation.cfg";
/// Default `frame` field of view (`fieldOfView = 90`).
pub const DEFAULT_FIELD_OF_VIEW: f64 = 90.0;
/// `PlayerAnimation.TORSO_ATTACK` index (error/reporting slot).
pub const TORSO_ATTACK_INDEX: i32 = 7;
/// `PlayerAnimation.TORSO_ATTACK2` index.
pub const TORSO_ATTACK2_INDEX: i32 = 8;
/// `PlayerAnimation.TORSO_DROP` index.
pub const TORSO_DROP_INDEX: i32 = 9;

/// Weapon stem (`path.replace(/\.[^.]+$/, "")`): strips the final
/// `.ext` only when at least one non-dot follows the last dot.
pub fn selected_weapon_stem(path: &str) -> String {
    match path.rfind('.') {
        Some(index) if index + 1 < path.len() => path[..index].to_string(),
        _ => path.to_string(),
    }
}

/// Barrel model path for a weapon path (`${stem}_barrel.md3`).
pub fn selected_barrel_path(weapon_path: &str) -> String {
    format!("{}_barrel.md3", selected_weapon_stem(weapon_path))
}

/// Flash model path for a weapon path (`${stem}_flash.md3`).
pub fn selected_flash_path(weapon_path: &str) -> String {
    format!("{}_flash.md3", selected_weapon_stem(weapon_path))
}

/// Own-hand model path for a weapon path (`${stem}_hand.md3`).
pub fn selected_hand_path(weapon_path: &str) -> String {
    format!("{}_hand.md3", selected_weapon_stem(weapon_path))
}

/// Model cache key (`` `${content}/${path}` ``).
pub fn model_cache_key(content: &str, path: &str) -> String {
    format!("{content}/{path}")
}

/// Synchronous `cacheEvictingRejection` cache: settled values
/// (including cached `None` models) are stored; a failed load stores
/// nothing, so the next lookup retries (TS evicts on rejection).
#[derive(Clone, Debug, Default)]
pub struct EvictingCache<V> {
    entries: HashMap<String, Option<V>>,
}

impl<V: Clone> EvictingCache<V> {
    pub fn new() -> Self {
        Self {
            entries: HashMap::new(),
        }
    }

    pub fn contains(&self, key: &str) -> bool {
        self.entries.contains_key(key)
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Cached value: outer `None` is a miss, inner `None` a cached
    /// absent model (`mounts.open` returned `null`).
    pub fn get(&self, key: &str) -> Option<Option<V>> {
        self.entries.get(key).cloned()
    }

    /// Cache hit returns the settled value; a miss runs `load` and
    /// stores only on success.
    pub fn get_or_load(
        &mut self,
        key: &str,
        load: impl FnOnce() -> Result<Option<V>, String>,
    ) -> Result<Option<V>, String> {
        if let Some(cached) = self.entries.get(key) {
            return Ok(cached.clone());
        }
        let loaded = load()?;
        self.entries.insert(key.to_string(), loaded.clone());
        Ok(loaded)
    }
}

/// How `animation(content)` resolves (character override wins before
/// the cache is consulted, as in TS).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AnimationResolution {
    CharacterOverride,
    Cached,
    Load,
}

/// Animation resolution order (`characterAnimation`, cache, load).
pub fn animation_resolution(has_character_animation: bool, cached: bool) -> AnimationResolution {
    if has_character_animation {
        AnimationResolution::CharacterOverride
    } else if cached {
        AnimationResolution::Cached
    } else {
        AnimationResolution::Load
    }
}

/// Animation resource gate (`resource === null` throws the missing
/// configuration error; the host then parses the config text).
pub fn animation_resource_outcome(resource_present: bool) -> Result<(), String> {
    if resource_present {
        Ok(())
    } else {
        Err(animation_missing_error())
    }
}

/// Model probe outcome (`mounts.open(path) === null ? null : model()`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModelProbe {
    Absent,
    LoadAsset,
}

/// Model probe selection for the cached `model()` loader.
pub fn model_probe(mount_present: bool) -> ModelProbe {
    if mount_present {
        ModelProbe::LoadAsset
    } else {
        ModelProbe::Absent
    }
}

/// One cached model fact (`ModelAsset` identity; bytes stay host-side).
#[derive(Clone, Debug, PartialEq)]
pub struct CachedModel {
    pub content: String,
    pub path: String,
}

/// Grapple view anchor (`modelAnchor` / `viewAnchor` in TS).
#[derive(Clone, Debug, PartialEq)]
pub struct ModelAnchor {
    pub path: String,
    pub tag: String,
    pub offset: [f64; 3],
    pub fov_above: f64,
    pub fov_scale: f64,
}

/// Parallel loads for one `frame` call. Barrel/flash/animation loads
/// happen only without a model anchor; the gun always loads directly.
#[derive(Clone, Debug, PartialEq)]
pub struct FrameLoadPlan {
    pub gun_path: String,
    pub hand_path: String,
    pub barrel_path: Option<String>,
    pub flash_path: Option<String>,
    pub load_animation: bool,
}

/// `frame` load plan (gun direct; hand/barrel/flash via cached probe).
pub fn frame_load_plan(weapon_path: &str, anchor: Option<&ModelAnchor>) -> FrameLoadPlan {
    let anchored = anchor.is_some();
    FrameLoadPlan {
        gun_path: weapon_path.to_string(),
        hand_path: match anchor {
            Some(anchor) => anchor.path.clone(),
            None => selected_hand_path(weapon_path),
        },
        barrel_path: if anchored {
            None
        } else {
            Some(selected_barrel_path(weapon_path))
        },
        flash_path: if anchored {
            None
        } else {
            Some(selected_flash_path(weapon_path))
        },
        load_animation: !anchored,
    }
}

/// Parallel loads for one `world` call (gun direct, parts probed).
#[derive(Clone, Debug, PartialEq)]
pub struct WorldLoadPlan {
    pub gun_path: String,
    pub barrel_path: String,
    pub flash_path: String,
}

/// `world` load plan for a weapon path.
pub fn world_load_plan(weapon_path: &str) -> WorldLoadPlan {
    WorldLoadPlan {
        gun_path: weapon_path.to_string(),
        barrel_path: selected_barrel_path(weapon_path),
        flash_path: selected_flash_path(weapon_path),
    }
}

/// Hand asset source (`ownHand ?? shotgun_hand.md3` direct load).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HandSource {
    Own,
    ShotgunFallback,
}

/// Hand fallback selection after the own-hand probe settles.
pub fn hand_source(own_hand_present: bool) -> HandSource {
    if own_hand_present {
        HandSource::Own
    } else {
        HandSource::ShotgunFallback
    }
}

/// Shader clock kind (`shaderTime.kind` in TS part factories).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShaderTimeKind {
    Seconds,
    Milliseconds,
}

/// One `part(...)` scene-entity plan (shared factory fields; the host
/// resolves `resource`/`model`/`axis` from the loaded asset).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WeaponPartPlan {
    pub origin: [f64; 3],
    pub previous_origin: [f64; 3],
    pub angles: [f64; 3],
    pub scale: [f64; 3],
    pub frame: i32,
    pub previous_frame: i32,
    pub back_lerp: f64,
    pub skin: i32,
    pub color: [f64; 4],
    pub shader_kind: ShaderTimeKind,
    pub shader_value: f64,
    pub flags: i32,
    pub lighting_origin: [f64; 3],
    pub shadow_plane: i32,
}

fn base_part(
    origin: [f64; 3],
    previous_origin: [f64; 3],
    angles: [f64; 3],
    kind: ShaderTimeKind,
    flags: i32,
    lighting: [f64; 3],
) -> WeaponPartPlan {
    WeaponPartPlan {
        origin,
        previous_origin,
        angles,
        scale: UNIT_SCALE,
        frame: 0,
        previous_frame: 0,
        back_lerp: 0.0,
        skin: 0,
        color: [1.0, 1.0, 1.0, 1.0],
        shader_kind: kind,
        shader_value: 0.0,
        flags,
        lighting_origin: lighting,
        shadow_plane: 0,
    }
}

/// `world` part factory (zero origin, seconds clock, character light).
pub fn world_part_plan(
    angles: [f64; 3],
    personal_model: bool,
    character_origin: [f64; 3],
) -> WeaponPartPlan {
    base_part(
        [0.0, 0.0, 0.0],
        [0.0, 0.0, 0.0],
        angles,
        ShaderTimeKind::Seconds,
        world_weapon_flags(personal_model),
        character_origin,
    )
}

/// `frame` part factory (previous origin tracks origin, ms clock).
pub fn frame_part_plan(
    origin: [f64; 3],
    angles: [f64; 3],
    source_origin: [f64; 3],
) -> WeaponPartPlan {
    base_part(
        origin,
        origin,
        angles,
        ShaderTimeKind::Milliseconds,
        view_weapon_flags(),
        source_origin,
    )
}

/// Barrel/flash part angles (`{ x: 0, y: 0, z: angle }`).
pub fn spin_angles(angle: f64) -> [f64; 3] {
    [0.0, 0.0, angle]
}

/// Pass render options (`shader === null ? {} : { customShader }`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PassOptions {
    pub custom_shader: Option<&'static str>,
}

/// Pass options for an optional custom shader.
pub fn pass_options(shader: Option<&'static str>) -> PassOptions {
    PassOptions {
        custom_shader: shader,
    }
}

/// Torso animation first frames (`config.animations[index]` slots;
/// `None` mirrors an undefined/null slot in TS).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TorsoFirstFrames {
    pub drop: Option<i32>,
    pub attack: Option<i32>,
    pub attack2: Option<i32>,
}

/// First frames from parsed animation slots (drop/attack/attack2).
pub fn torso_first_frames(animations: &[Option<Animation>]) -> TorsoFirstFrames {
    let first = |index: i32| {
        animations
            .get(index as usize)
            .copied()
            .flatten()
            .map(|a| a.first_frame)
    };
    TorsoFirstFrames {
        drop: first(TORSO_DROP_INDEX),
        attack: first(TORSO_ATTACK_INDEX),
        attack2: first(TORSO_ATTACK2_INDEX),
    }
}

/// Checked torso weapon frame (`q3TorsoWeaponFrame` in TS: drop,
/// attack, attack2 order; a missing slot throws before any match
/// after it, windows 9/6/6 with offsets 6/1/1, otherwise 0).
pub fn torso_weapon_frame_checked(frame: i32, first: &TorsoFirstFrames) -> Result<i32, String> {
    let slots = [
        (TORSO_DROP_INDEX, first.drop, 9, 6),
        (TORSO_ATTACK_INDEX, first.attack, 6, 1),
        (TORSO_ATTACK2_INDEX, first.attack2, 6, 1),
    ];
    for (index, first_frame, window, offset) in slots {
        let first_frame = match first_frame {
            Some(value) => value,
            None => return Err(format!("Missing Q3 weapon torso animation {index}")),
        };
        if frame >= first_frame && frame < first_frame + window {
            return Ok(frame - first_frame + offset);
        }
    }
    Ok(0)
}

/// Torso lerp input (`runLerpFrame` arguments in `frame`).
pub fn torso_lerp_input(time_ms: i64, torso_animation: i64) -> RunLerpFrameInput {
    RunLerpFrameInput {
        time_ms,
        new_animation: torso_animation,
        speed_scale: 1.0,
        no_player_animations: false,
    }
}

/// Hand pose (`animation === null` keeps the source frames with
/// `backLerp ?? 0`; otherwise torso frames map through the checked
/// torso weapon frame and `backLerp` comes from the torso).
pub fn hand_pose(
    animation: Option<&TorsoFirstFrames>,
    source_frame: i32,
    source_old_frame: i32,
    source_back_lerp: Option<f64>,
    torso: &LerpFrame,
) -> Result<HandFrames, String> {
    match animation {
        None => Ok(HandFrames {
            frame: source_frame,
            old_frame: source_old_frame,
            back_lerp: source_back_lerp.unwrap_or(0.0),
        }),
        Some(first) => Ok(HandFrames {
            frame: torso_weapon_frame_checked(torso.frame, first)?,
            old_frame: torso_weapon_frame_checked(torso.old_frame, first)?,
            back_lerp: torso.back_lerp,
        }),
    }
}

/// Inputs for one `world` call (view facts plus settled asset/tag
/// presence; loads follow [`world_load_plan`]).
#[derive(Clone, Debug, PartialEq)]
pub struct WorldWeaponInput {
    pub view_present: bool,
    pub visible: bool,
    pub path: String,
    pub firing: bool,
    pub weapon: i64,
    pub time_ms: i64,
    pub last_fire_ms: Option<i64>,
    pub powerups: i32,
    pub personal_model: bool,
    pub character_origin: [f64; 3],
    pub barrel_present: bool,
    pub flash_present: bool,
    pub gun_has_flash_tag: bool,
}

/// Which entity a world pass draws (gun graph or attached flash).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorldPassKind {
    Gun,
    Flash,
}

/// One `Q3CharacterPass` plan from `world` (shader plus part facts;
/// gun passes carry the barrel angle when a barrel is attached).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WorldPassPlan {
    pub kind: WorldPassKind,
    pub shader: Option<&'static str>,
    pub barrel_angle: Option<f64>,
    pub flash_roll: Option<f64>,
    pub part: WeaponPartPlan,
}

/// Stateful selected-weapon presenter (`SelectedQ3WeaponPresenter`:
/// torso lerp frame, view/world barrels, game random, load caches).
pub struct SelectedWeaponPresenter {
    pub torso: LerpFrame,
    pub barrel: WeaponBarrel,
    pub world_barrel: WeaponBarrel,
    random: GameRandom,
    character_animation: Option<PlayerAnimationConfig>,
    animations: EvictingCache<PlayerAnimationConfig>,
    models: EvictingCache<CachedModel>,
}

impl SelectedWeaponPresenter {
    pub fn new(character_animation: Option<PlayerAnimationConfig>) -> Self {
        Self {
            torso: LerpFrame::new(),
            barrel: WeaponBarrel::new(),
            world_barrel: WeaponBarrel::new(),
            random: GameRandom::new(0),
            character_animation,
            animations: EvictingCache::new(),
            models: EvictingCache::new(),
        }
    }

    pub fn has_character_animation(&self) -> bool {
        self.character_animation.is_some()
    }

    /// `animation(content)`: character override, else the evicting
    /// cache over the host loader (provider + config parse).
    pub fn animation(
        &mut self,
        content: &str,
        load: impl FnOnce() -> Result<PlayerAnimationConfig, String>,
    ) -> Result<PlayerAnimationConfig, String> {
        if let Some(config) = &self.character_animation {
            return Ok(config.clone());
        }
        match self.animations.get_or_load(content, || load().map(Some))? {
            Some(config) => Ok(config),
            None => Err(animation_missing_error()),
        }
    }

    /// Cached animation presence without loading (resolution facts).
    pub fn animation_cached(&self, content: &str) -> bool {
        self.animations.contains(content)
    }

    /// `model(content, path)`: evicting cache over the host probe
    /// (`mounts.open` miss caches `None`).
    pub fn model(
        &mut self,
        content: &str,
        path: &str,
        load: impl FnOnce() -> Result<Option<CachedModel>, String>,
    ) -> Result<Option<CachedModel>, String> {
        self.models
            .get_or_load(&model_cache_key(content, path), load)
    }

    /// Next flash roll (`fround(random.crandom() * 10)`; consumed
    /// only when a flash part is actually emitted).
    pub fn next_flash_roll(&mut self) -> f64 {
        flash_roll(self.random.crandom())
    }

    /// Advance the torso (`runLerpFrame` in `frame`, print-suppressed
    /// output collected for the host).
    pub fn advance_torso(
        &mut self,
        animations: &[Option<Animation>],
        time_ms: i64,
        torso_animation: i64,
        prints: &mut Vec<String>,
    ) -> Result<(), String> {
        run_lerp_frame(
            animations,
            &mut self.torso,
            &torso_lerp_input(time_ms, torso_animation),
            prints,
        )
    }

    /// `world(...)`: third-person gun passes. The hidden/absent guard
    /// returns before the world barrel steps; the flash roll is drawn
    /// only when the gun exposes `tag_flash`.
    pub fn world_passes(&mut self, input: &WorldWeaponInput) -> Vec<WorldPassPlan> {
        if !world_weapon_visible(input.view_present, input.visible, input.path.is_empty()) {
            return Vec::new();
        }
        let spin = self.world_barrel.step(input.time_ms, input.firing);
        let gun_part = world_part_plan(
            [0.0, 0.0, 0.0],
            input.personal_model,
            input.character_origin,
        );
        let barrel_angle = if input.barrel_present {
            Some(spin.angle)
        } else {
            None
        };
        let plan = world_shader_plan(input.powerups);
        let mut passes = vec![WorldPassPlan {
            kind: WorldPassKind::Gun,
            shader: plan.gun_shader,
            barrel_angle,
            flash_roll: None,
            part: gun_part,
        }];
        for shader in plan.extra_shaders {
            passes.push(WorldPassPlan {
                kind: WorldPassKind::Gun,
                shader: Some(shader),
                barrel_angle,
                flash_roll: None,
                part: gun_part,
            });
        }
        if input.flash_present
            && flash_visible(
                input.firing,
                input.weapon,
                input.time_ms,
                input.last_fire_ms,
            )
            && input.gun_has_flash_tag
        {
            let roll = self.next_flash_roll();
            passes.push(WorldPassPlan {
                kind: WorldPassKind::Flash,
                shader: None,
                barrel_angle: None,
                flash_roll: Some(roll),
                part: world_part_plan(
                    spin_angles(roll),
                    input.personal_model,
                    input.character_origin,
                ),
            });
        }
        passes
    }
}

/// Inputs for one `frame` call (view facts plus settled asset/tag
/// presence; loads follow [`frame_load_plan`]).
#[derive(Clone, Debug, PartialEq)]
pub struct FrameWeaponInput {
    pub view_present: bool,
    pub content: String,
    pub path: String,
    pub anchor: Option<ModelAnchor>,
    pub own_hand_present: bool,
    pub barrel_present: bool,
    pub flash_present: bool,
    pub time_ms: i64,
    pub torso_animation: i64,
    pub firing: bool,
    pub weapon: i64,
    pub last_fire_ms: Option<i64>,
    pub horizontal_speed: f64,
    pub bob_cycle: i64,
    pub origin: [f64; 3],
    pub angles: [f64; 3],
    pub axis: [[f64; 3]; 3],
    pub source_frame: i32,
    pub source_old_frame: i32,
    pub source_back_lerp: Option<f64>,
    pub hand_has_tag: bool,
    pub model_attachments: Vec<FrameModelAttachment>,
    pub field_of_view: f64,
}

/// One declared model attachment (`modelAttachments` entry, loaded
/// directly in order before the barrel/flash attachments).
#[derive(Clone, Debug, PartialEq)]
pub struct FrameModelAttachment {
    pub path: String,
    pub tag: String,
}

/// Ordered frame attachment kinds (models, then barrel, then flash).
#[derive(Clone, Debug, PartialEq)]
pub enum FrameAttachmentKind {
    Model { path: String },
    Barrel { angle: f64 },
    Flash { roll: f64 },
}

/// One ordered gun attachment in a drawn frame plan.
#[derive(Clone, Debug, PartialEq)]
pub struct FrameAttachmentPlan {
    pub tag: String,
    pub kind: FrameAttachmentKind,
    pub part: WeaponPartPlan,
}

/// Successful `frame` composition (hand anchors the gun graph).
#[derive(Clone, Debug, PartialEq)]
pub struct FrameWeaponPlan {
    pub loads: FrameLoadPlan,
    pub hand: HandSource,
    pub pose: WeaponViewPose,
    pub hand_origin: [f64; 3],
    pub hand_frames: HandFrames,
    pub tag_name: String,
    pub barrel: BarrelStep,
    pub attachments: Vec<FrameAttachmentPlan>,
}

/// `frame` result: drawn graph, or the warn-once tag-miss `null`.
#[derive(Clone, Debug, PartialEq)]
pub enum FrameWeaponOutcome {
    Drawn(FrameWeaponPlan),
    TagMissing { warn_key: String, warn_text: String },
}

impl SelectedWeaponPresenter {
    /// `frame(source, fieldOfView)`: first-person hand-anchored gun.
    /// `animations` is the loaded config (ignored when anchored, as
    /// TS loads `null` then); the torso advances and the hand pose is
    /// mapped before the tag gate, while the view barrel steps and
    /// the flash roll draws only once the tag resolves.
    pub fn frame_weapon(
        &mut self,
        input: &FrameWeaponInput,
        animations: Option<&[Option<Animation>]>,
        prints: &mut Vec<String>,
    ) -> Result<FrameWeaponOutcome, String> {
        require_view_state(input.view_present)?;
        let loads = frame_load_plan(&input.path, input.anchor.as_ref());
        let effective = if input.anchor.is_some() {
            None
        } else {
            animations
        };
        let first_frames = effective.map(torso_first_frames);
        if let Some(slots) = effective {
            self.advance_torso(slots, input.time_ms, input.torso_animation, prints)?;
        }
        let pose = weapon_view_pose(
            input.origin,
            input.angles,
            input.time_ms,
            input.horizontal_speed,
            input.bob_cycle,
        );
        let offset = input
            .anchor
            .as_ref()
            .map(|a| a.offset)
            .unwrap_or([0.0, 0.0, 0.0]);
        let fov = input.anchor.as_ref().map(|a| (a.fov_scale, a.fov_above));
        let hand_origin = weapon_anchor_origin(
            pose.origin,
            input.axis,
            offset,
            view_fov_offset(fov, input.field_of_view),
        );
        let hand_frames = hand_pose(
            first_frames.as_ref(),
            input.source_frame,
            input.source_old_frame,
            input.source_back_lerp,
            &self.torso,
        )?;
        let tag_name = input
            .anchor
            .as_ref()
            .map(|a| a.tag.clone())
            .unwrap_or_else(|| DEFAULT_WEAPON_TAG.to_string());
        if !input.hand_has_tag {
            return Ok(FrameWeaponOutcome::TagMissing {
                warn_key: hand_tag_warn_key(&input.content, &input.path),
                warn_text: hand_tag_warn(&tag_name),
            });
        }
        let zero_part = |angles: [f64; 3]| frame_part_plan([0.0, 0.0, 0.0], angles, input.origin);
        let mut attachments: Vec<FrameAttachmentPlan> = input
            .model_attachments
            .iter()
            .map(|attachment| FrameAttachmentPlan {
                tag: attachment.tag.clone(),
                kind: FrameAttachmentKind::Model {
                    path: attachment.path.clone(),
                },
                part: zero_part([0.0, 0.0, 0.0]),
            })
            .collect();
        let spin = self.barrel.step(input.time_ms, input.firing);
        // Anchored frames load no barrel/flash (`null` slots in TS).
        if loads.barrel_path.is_some() && input.barrel_present {
            attachments.push(FrameAttachmentPlan {
                tag: BARREL_TAG.to_string(),
                kind: FrameAttachmentKind::Barrel { angle: spin.angle },
                part: zero_part(spin_angles(spin.angle)),
            });
        }
        if loads.flash_path.is_some()
            && input.flash_present
            && flash_visible(
                input.firing,
                input.weapon,
                input.time_ms,
                input.last_fire_ms,
            )
        {
            let roll = self.next_flash_roll();
            attachments.push(FrameAttachmentPlan {
                tag: FLASH_TAG.to_string(),
                kind: FrameAttachmentKind::Flash { roll },
                part: zero_part(spin_angles(roll)),
            });
        }
        Ok(FrameWeaponOutcome::Drawn(FrameWeaponPlan {
            loads,
            hand: hand_source(input.own_hand_present),
            pose,
            hand_origin,
            hand_frames,
            tag_name,
            barrel: spin,
            attachments,
        }))
    }
}

// ---------------------------------------------------------------------------
// Live remainder: supplemental presentations
// (`selected-q3-presentation.ts` initialize/prepare/close sequencing).
// ---------------------------------------------------------------------------

/// Audio ring capacity (`new EventRing(4096)`).
pub const AUDIO_RING_CAPACITY: usize = 4096;
/// Supplemental Q3 light cap (`q3Lights.slice(0, 32)`).
pub const Q3_LIGHT_LIMIT: usize = 32;
/// Client configstring base (`544 + number`, `CS_PLAYERS`).
pub const CLIENT_CONFIGSTRING_BASE: i32 = 544;
/// Event entity-type threshold (`EntityType.ET_EVENTS`).
pub const ET_EVENTS: i32 = 13;
/// Memory ceiling (`Math.min(0x7fffffff, freemem())`).
pub const MAX_MEMORY_REMAINING: u64 = 0x7fff_ffff;
/// Cgame cvar script origin name (`selected-q3-cgame`).
pub const CGAME_SCRIPT_NAME: &str = "selected-q3-cgame";
/// Primary-view takeover rejection (supplemental output guard).
pub const TAKEOVER_ERROR: &str =
    "Supplemental Q3 scene attempted to take over the primary view or UI";
/// Aggregate message for `create` init+cleanup failure.
pub const INIT_CLEANUP_ERROR: &str = "Selected Q3 presentation initialization and cleanup failed";
/// Aggregate message for `prepare` frame+cleanup failure.
pub const FRAME_CLEANUP_ERROR: &str = "Selected Q3 frame and cleanup failed";
/// Aggregate message for per-seat `close` cleanup failure.
pub const PRESENTATION_CLEANUP_ERROR: &str = "Selected Q3 presentation cleanup failed";
/// Aggregate message for seat retirement failure.
pub const SEAT_RETIREMENT_ERROR: &str = "Selected Q3 seat retirement failed";
/// Aggregate message for collection `close` cleanup failure.
pub const COLLECTION_CLEANUP_ERROR: &str = "Selected Q3 presentation collection cleanup failed";
/// Error when the collection retires during seat initialization.
pub const RETIRED_DURING_INIT_ERROR: &str =
    "Selected Q3 presentation collection retired during initialization";
/// Ordered `close` cleanup steps (unbind, game, renderer,
/// cinematics, media, audio release-owner frame).
pub const CLOSE_STEPS: [&str; 6] = [
    "unbind",
    "game",
    "renderer",
    "cinematics",
    "media",
    "release-owner",
];

/// Collected host failures (`AggregateError` in TS).
#[derive(Clone, Debug, PartialEq)]
pub struct AggregateFailure {
    pub message: String,
    pub failures: Vec<String>,
}

/// Aggregate collected failures under `message` (ok when empty).
pub fn aggregate(message: &str, failures: Vec<String>) -> Result<(), AggregateFailure> {
    if failures.is_empty() {
        Ok(())
    } else {
        Err(AggregateFailure {
            message: message.to_string(),
            failures,
        })
    }
}

/// Seat-retirement outcome (`Selected Q3 seat retirement failed`).
pub fn seat_retirement_result(failures: Vec<String>) -> Result<(), AggregateFailure> {
    aggregate(SEAT_RETIREMENT_ERROR, failures)
}

/// Collection-cleanup outcome (`... collection cleanup failed`).
pub fn collection_cleanup_result(failures: Vec<String>) -> Result<(), AggregateFailure> {
    aggregate(COLLECTION_CLEANUP_ERROR, failures)
}

/// Create/prepare failure: the original error rethrows alone unless
/// the compensating `close()` also failed (then both aggregate).
#[derive(Clone, Debug, PartialEq)]
pub enum CreateFailure {
    Single(String),
    Aggregated(AggregateFailure),
}

/// `create` catch outcome (initialization + cleanup aggregation).
pub fn initialization_failure(error: String, cleanup_failure: Option<String>) -> CreateFailure {
    match cleanup_failure {
        None => CreateFailure::Single(error),
        Some(cleanup) => CreateFailure::Aggregated(AggregateFailure {
            message: INIT_CLEANUP_ERROR.to_string(),
            failures: vec![error, cleanup],
        }),
    }
}

/// `prepare` catch outcome (frame + cleanup aggregation).
pub fn frame_failure(error: String, cleanup_failure: Option<String>) -> CreateFailure {
    match cleanup_failure {
        None => CreateFailure::Single(error),
        Some(cleanup) => CreateFailure::Aggregated(AggregateFailure {
            message: FRAME_CLEANUP_ERROR.to_string(),
            failures: vec![error, cleanup],
        }),
    }
}

/// Supplemental output kinds (`output` callbacks in `initialize`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SupplementalOutput {
    Scene,
    Command,
    Text,
    Listener,
    Audio,
}

/// Output gate: scene/command/text/listener reject with the
/// takeover error; only audio is admitted (through the ring).
pub fn supplemental_output(kind: SupplementalOutput) -> Result<(), String> {
    match kind {
        SupplementalOutput::Audio => Ok(()),
        _ => Err(TAKEOVER_ERROR.to_string()),
    }
}

/// `initialize` construction facts (cvar/media/session constants).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct InitializePlan {
    pub cvar_dialect: &'static str,
    pub script_name: &'static str,
    pub origin_kind: &'static str,
    pub caller_kind: &'static str,
    pub media_sync: &'static str,
    pub media_kind: &'static str,
    pub scope: &'static str,
    pub server_message_sequence: i64,
    pub last_executed_server_command: i64,
    pub snapshot_ping: i64,
    pub mode_live: bool,
}

/// The fixed `initialize` plan (seat/client/session stay host facts).
pub fn initialize_plan() -> InitializePlan {
    InitializePlan {
        cvar_dialect: "q3",
        script_name: CGAME_SCRIPT_NAME,
        origin_kind: "script",
        caller_kind: "local-seat",
        media_sync: "source-sync",
        media_kind: "source",
        scope: "scene",
        server_message_sequence: 0,
        last_executed_server_command: 0,
        snapshot_ping: 0,
        mode_live: true,
    }
}

/// Memory remaining clamp (`Math.min(0x7fffffff, freemem())`).
pub fn memory_remaining(free_bytes: u64) -> u64 {
    free_bytes.min(MAX_MEMORY_REMAINING)
}

/// Hidden body gate (`pool.at(number).client !== null`).
pub fn body_hidden(has_client: bool) -> bool {
    has_client
}

/// Transport baseline selection (`presentationBaseline ?? state`).
pub fn transport_uses_baseline(has_baseline: bool) -> bool {
    has_baseline
}

/// Fallback light sample (ambient `color * 255`, no directed light,
/// up direction) when the light grid misses.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FallbackLight {
    pub ambient: [f64; 3],
    pub directed: [f64; 3],
    pub direction: [f64; 3],
}

/// Fallback light for a sampled color (`lightForPoint` miss path).
pub fn fallback_light(sample_color: [f64; 3]) -> FallbackLight {
    FallbackLight {
        ambient: [
            sample_color[0] * 255.0,
            sample_color[1] * 255.0,
            sample_color[2] * 255.0,
        ],
        directed: [0.0, 0.0, 0.0],
        direction: [0.0, 0.0, 1.0],
    }
}

/// One baseline entity row (`presentationBaseline.entities` entry).
#[derive(Clone, Debug, PartialEq)]
pub struct BaselineRow {
    pub number: i32,
    pub actor: String,
    pub entity_type: i32,
    pub event: i32,
}

/// Baseline entity seeding (`previousEvent`/`snapshotTime` per row).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BaselineEntityPlan {
    pub number: i32,
    pub previous_event: i32,
    pub snapshot_time: i64,
}

/// Baseline seeding for one row (`eType > ET_EVENTS ? 1 : event`).
pub fn baseline_entity_plan(row: &BaselineRow, baseline_time: i64) -> BaselineEntityPlan {
    BaselineEntityPlan {
        number: row.number,
        previous_event: if row.entity_type > ET_EVENTS {
            1
        } else {
            row.event
        },
        snapshot_time: baseline_time,
    }
}

impl EntityGenerations {
    /// Seed generations from the presentation baseline, returning
    /// the per-entity seeding the host applies before snapshots.
    pub fn baseline(
        &mut self,
        rows: &[BaselineRow],
        baseline_time: i64,
    ) -> Vec<BaselineEntityPlan> {
        let plans: Vec<BaselineEntityPlan> = rows
            .iter()
            .map(|row| baseline_entity_plan(row, baseline_time))
            .collect();
        self.update(
            &rows
                .iter()
                .map(|row| (row.number, row.actor.clone()))
                .collect::<Vec<_>>(),
        );
        plans
    }
}

/// Supplemental effect frame (`bindComponentEffects` result facts).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SupplementalEffectPlan {
    pub empty: bool,
    pub entity_count: usize,
    pub lights_minimum: f64,
    pub light_count: usize,
    pub q3_light_count: usize,
    pub seat: u32,
    pub time_ms: i64,
    pub has_q1_fog: bool,
    pub no_world_model: bool,
    pub split_screen: bool,
    pub supplemental_view_weapon: bool,
}

/// Empty effect frame (`empty` constant in TS).
pub fn empty_effect_plan() -> SupplementalEffectPlan {
    SupplementalEffectPlan {
        empty: true,
        entity_count: 0,
        lights_minimum: 0.0,
        light_count: 0,
        q3_light_count: 0,
        seat: 0,
        time_ms: 0,
        has_q1_fog: false,
        no_world_model: false,
        split_screen: false,
        supplemental_view_weapon: false,
    }
}

/// Effect-frame plan: closed, unowned, scene-less or renderer-less
/// presentations emit the empty frame; otherwise lights map with
/// `minimum: 0`, Q3 lights truncate to 32, and operations run seat-
/// targeted at transport time with the world model drawn.
#[allow(clippy::too_many_arguments)]
pub fn supplemental_effect_plan(
    closed: bool,
    owns_ok: bool,
    scene_present: bool,
    renderer_present: bool,
    entity_count: usize,
    light_count: usize,
    seat: u32,
    transport_time_ms: i64,
    split_screen: bool,
    has_q1_fog: bool,
) -> SupplementalEffectPlan {
    if closed || !owns_ok || !scene_present || !renderer_present {
        return empty_effect_plan();
    }
    SupplementalEffectPlan {
        empty: false,
        entity_count,
        lights_minimum: 0.0,
        light_count,
        q3_light_count: light_count.min(Q3_LIGHT_LIMIT),
        seat,
        time_ms: transport_time_ms,
        has_q1_fog,
        no_world_model: false,
        split_screen,
        supplemental_view_weapon: false,
    }
}

/// Client configstring index (`544 + number`).
pub fn client_info_index(number: i32) -> i32 {
    CLIENT_CONFIGSTRING_BASE + number
}

/// Client info gate (`number < pool.maxClients`).
pub fn needs_client_info(number: i32, max_clients: i32) -> bool {
    number < max_clients
}

/// Client info value (`find(index === 544 + number)?.value ?? ""`).
pub fn client_info_value(configstrings: &[(i32, String)], number: i32) -> String {
    let wanted = client_info_index(number);
    configstrings
        .iter()
        .find(|(index, _)| *index == wanted)
        .map(|(_, value)| value.clone())
        .unwrap_or_default()
}

/// Event admission (`events.filter(event.content === source.content)`).
pub fn event_admitted(event_content: &str, source_content: &str) -> bool {
    event_content == source_content
}

/// Scene draw inputs (`drawSceneFrame` head in `prepare`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DrawSceneFramePlan {
    pub server_time: i64,
    pub stereo_center: bool,
    pub demo_playback: bool,
    pub engine_frame_number: i64,
}

/// Draw plan for one prepare (`center`, live, engine frame number).
pub fn draw_scene_frame_plan(state_time: i64, frame: i64) -> DrawSceneFramePlan {
    DrawSceneFramePlan {
        server_time: state_time,
        stereo_center: true,
        demo_playback: false,
        engine_frame_number: frame,
    }
}

/// Regenerated client reset (`prepare` generation sweep per entity:
/// fresh client entity, plus client info below `maxClients`).
#[derive(Clone, Debug, PartialEq)]
pub struct ClientResetPlan {
    pub number: i32,
    pub client_info: Option<String>,
}

/// Reset plans for entities whose actor generation changed.
pub fn client_reset_plans(
    generations: &EntityGenerations,
    current: &[(i32, String)],
    configstrings: &[(i32, String)],
    max_clients: i32,
) -> Vec<ClientResetPlan> {
    generations
        .changed(current)
        .into_iter()
        .map(|number| ClientResetPlan {
            number,
            client_info: if needs_client_info(number, max_clients) {
                Some(client_info_value(configstrings, number))
            } else {
                None
            },
        })
        .collect()
}

/// Whether one `prepare` proceeds or is a stale-frame no-op.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PrepareStep {
    Run,
    SkipStaleFrame,
}

impl SelectedQ3Presentation {
    /// Mark `initialize` complete (game/services/renderer live).
    pub fn mark_initialized(&mut self) {
        self.initialized = true;
    }

    /// Stored-state initialized guard (see `require_initialized`).
    pub fn require_initialized_state(&self) -> Result<(), String> {
        self.require_initialized(self.initialized)
    }

    /// Cgame audio admission (`output.audio`): a closed consumer
    /// silently drops `clear-loops`; anything else asserts currency
    /// first. Returns whether the operation entered the ring.
    pub fn admit_audio(
        &mut self,
        clear_loops: bool,
        source: &SelectedPresentationKey,
        seat: u32,
        actor: &str,
        active: bool,
        live: bool,
    ) -> Result<bool, String> {
        if self.closed && clear_loops {
            return Ok(false);
        }
        self.assert_current(source, seat, actor, active, live)?;
        self.audio_pending += 1;
        Ok(true)
    }

    /// `flushAudio`: asserts currency even when idle; a non-empty
    /// ring is taken/retired as one cgame audio frame (count here,
    /// operations host-side). `None` means nothing was sent.
    pub fn flush_audio(
        &mut self,
        source: &SelectedPresentationKey,
        seat: u32,
        actor: &str,
        active: bool,
        live: bool,
    ) -> Result<Option<usize>, String> {
        self.assert_current(source, seat, actor, active, live)?;
        if self.audio_pending == 0 {
            return Ok(None);
        }
        let taken = self.audio_pending;
        self.audio_pending = 0;
        Ok(Some(taken))
    }

    /// `prepare` head: retired-source assertion first (stored
    /// identity, as TS `assertCurrent` reads `this.source`), then
    /// the changed/busy gate on the passed source, then the
    /// stale-frame no-op; on `Run` the consumer is busy until
    /// finish/abort. An uninitialized consumer closes, mirroring
    /// the TS try/catch around the initialized check.
    pub fn begin_prepare(
        &mut self,
        source: &SelectedPresentationKey,
        seat: u32,
        actor: &str,
        active: bool,
        live: bool,
        frame: i64,
    ) -> Result<PrepareStep, String> {
        let current = !self.closed && seat == self.seat && actor == self.actor && active && live;
        if !current {
            return Err(
                "Selected Q3 presentation belongs to a retired source or viewer".to_string(),
            );
        }
        self.prepare_check(self.owns(source, seat, actor, active, live))?;
        if self.should_skip_frame(frame) {
            return Ok(PrepareStep::SkipStaleFrame);
        }
        self.busy = true;
        if let Err(error) = self.require_initialized_state() {
            self.abort_prepare();
            return Err(error);
        }
        Ok(PrepareStep::Run)
    }

    /// `prepare` success: retain the captured scene + frame stamp.
    pub fn finish_prepare(&mut self, frame: i64) {
        self.scene_present = true;
        self.mark_prepared(frame);
        self.busy = false;
    }

    /// `prepare` failure: clear busy and close (TS catch path; the
    /// caller pairs errors through [`frame_failure`]).
    pub fn abort_prepare(&mut self) {
        self.busy = false;
        self.close();
    }

    /// `close` with host cleanup faults aggregated afterwards
    /// (fields null out before the aggregate throws, as in TS).
    pub fn close_collecting(&mut self, host_failures: Vec<String>) -> Result<(), AggregateFailure> {
        self.close();
        self.initialized = false;
        aggregate(PRESENTATION_CLEANUP_ERROR, host_failures)
    }
}

/// Seat gate (`source.state.clients.some(actor equals seat actor)`).
pub fn seat_eligible(actor_in_clients: bool) -> bool {
    actor_in_clients
}

/// Retired-during-initialization gate: a consumer created while the
/// collection closed is itself closed and prepare throws.
pub fn retired_during_init(collection_closed: bool) -> Result<(), String> {
    if collection_closed {
        Err(RETIRED_DURING_INIT_ERROR.to_string())
    } else {
        Ok(())
    }
}

/// Per-seat `prepare` action in the collection sweep.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SeatAction {
    /// Seat absent from the presented set: delete + close.
    Retire,
    /// Consumer does not own the source (or it is null): close.
    Evict,
    /// Eligible seat without a consumer: create, then prepare.
    CreateAndPrepare,
    /// Eligible seat with an owning consumer: prepare in place.
    Prepare,
    /// Seat actor not among the source clients: leave untouched.
    SkipIneligible,
}

/// Facts for one presented seat in a collection `prepare`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SeatPrepareInput {
    pub seat: u32,
    pub has_consumer: bool,
    pub consumer_owns: bool,
    pub actor_in_clients: bool,
}

/// Collection `prepare` sequencing: retire unpresented seats first,
/// evict unowned consumers next (a null source evicts all and stops),
/// then create/prepare eligible seats in presentation order.
#[derive(Clone, Debug, PartialEq)]
pub struct CollectionPreparePlan {
    pub retire: Vec<u32>,
    pub actions: Vec<(u32, SeatAction)>,
}

/// Plan one collection `prepare` (host executes create/prepare).
pub fn collection_prepare_plan(
    held_seats: &[u32],
    presented: &[SeatPrepareInput],
    source_present: bool,
) -> CollectionPreparePlan {
    let retire: Vec<u32> = held_seats
        .iter()
        .copied()
        .filter(|seat| !presented.iter().any(|row| row.seat == *seat))
        .collect();
    let mut actions = Vec::new();
    for row in presented {
        // Eviction runs first; an evicted seat still in the client
        // set is recreated by the prepare loop in the same call.
        let evicted = row.has_consumer && (!source_present || !row.consumer_owns);
        if evicted {
            actions.push((row.seat, SeatAction::Evict));
        }
        if !source_present {
            continue;
        }
        if !seat_eligible(row.actor_in_clients) {
            actions.push((row.seat, SeatAction::SkipIneligible));
        } else if row.has_consumer && !evicted {
            actions.push((row.seat, SeatAction::Prepare));
        } else {
            actions.push((row.seat, SeatAction::CreateAndPrepare));
        }
    }
    CollectionPreparePlan { retire, actions }
}

impl SelectedPresentations {
    pub fn held_seats(&self) -> Vec<u32> {
        let mut seats: Vec<u32> = self.seats.keys().copied().collect();
        seats.sort_unstable();
        seats
    }

    /// Collection busy entry (`prepare` head; TS `finally` clears).
    pub fn begin_prepare(&mut self) -> Result<(), String> {
        self.check_prepare()?;
        self.busy = true;
        Ok(())
    }

    /// Collection busy exit (`finally { busy = false }`).
    pub fn end_prepare(&mut self) {
        self.busy = false;
    }

    /// Plan against the live seat map (ownership per consumer).
    pub fn plan_prepare(
        &self,
        presented: &[(u32, String, bool)],
        source: Option<&SelectedPresentationKey>,
        active: bool,
        live: bool,
    ) -> CollectionPreparePlan {
        let rows: Vec<SeatPrepareInput> = presented
            .iter()
            .map(|(seat, actor, in_clients)| {
                let consumer = self.seats.get(seat);
                SeatPrepareInput {
                    seat: *seat,
                    has_consumer: consumer.is_some(),
                    consumer_owns: match (consumer, source) {
                        (Some(consumer), Some(key)) => {
                            consumer.owns(key, *seat, actor.as_str(), active, live)
                        }
                        _ => false,
                    },
                    actor_in_clients: *in_clients,
                }
            })
            .collect();
        collection_prepare_plan(&self.held_seats(), &rows, source.is_some())
    }
}
