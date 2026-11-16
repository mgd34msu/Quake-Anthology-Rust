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
//! kernels plus the `scores::weapon_*` stem paths.

use std::collections::HashMap;

use quake_content::q3_ref_entity::{RF_DEPTHHACK, RF_FIRST_PERSON, RF_LIGHTING_ORIGIN, RF_MINLIGHT, RF_THIRD_PERSON};
use quake_content::q3_weapon_pose::{barrel_step, land_offset, torso_weapon_frame as kernel_torso_weapon_frame, view_drift, weapon_bob};
use quake_core::math::qvm_angle_mod;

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
        gun_shader: if invisible { Some("powerups/invisibility") } else { None },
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
        let (next, stopped) = barrel_step(self.angle, self.spinning, firing, time_ms as i32, self.time as i32);
        // `this.angle = qvmAngleMod(angle)` on a spin toggle (f32 pipe).
        if self.spinning != firing {
            self.angle = qvm_angle_mod(next as f32) as f64;
        }
        self.time = time_ms;
        self.spinning = firing;
        BarrelStep { angle: next, stopped }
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

/// Weapon view pose (`CG_CalculateWeaponPosition` via `q3_weapon_pose`).
///
/// `bob_cycle` bits: bit 7 selects the bob sign, bits 0..7 the cycle
/// fraction (`(bobCycle & 127) / 127 * PI`). Landing uses `landTime 0`.
pub fn weapon_view_pose(origin: [f64; 3], angles: [f64; 3], time_ms: i64, horizontal_speed: f64, bob_cycle: i64) -> WeaponViewPose {
    let bob_cycle_i = bob_cycle as i32;
    let bob_fraction = ((bob_cycle_i & 127) as f64 / 127.0 * std::f64::consts::PI).abs().sin();
    let (pitch, yaw, roll) = weapon_bob(horizontal_speed, bob_cycle_i, bob_fraction);
    let mut out_origin = origin;
    out_origin[2] += land_offset(time_ms as i32, 0, 0.0);
    let drift = view_drift(horizontal_speed, time_ms as i32);
    WeaponViewPose {
        origin: out_origin,
        angles: [
            angles[0] + pitch + drift,
            angles[1] + yaw + drift,
            angles[2] + roll + drift,
        ],
    }
}

/// View FOV offset (`fround(fround(scale) * fround(max(0, fov - above)))`).
pub fn view_fov_offset(fov: Option<(f64, f64)>, field_of_view: f64) -> f64 {
    match fov {
        None => 0.0,
        Some((scale, above)) => f(f(scale) * f(field_of_view - above).max(0.0)),
    }
}

/// Hand/attachment placement origin (`add3` chain over the view axis).
///
/// `axis[0..3]` is `qvmAnglesToAxis(angles)`: forward, left, up.
pub fn weapon_anchor_origin(position: [f64; 3], axis: [[f64; 3]; 3], offset: [f64; 3], fov_offset: f64) -> [f64; 3] {
    let mut origin = position;
    for component in 0..3 {
        origin[component] += axis[0][component] * offset[0];
        origin[component] += axis[1][component] * offset[1];
        origin[component] += axis[2][component] * (offset[2] + fov_offset);
    }
    origin
}

/// Hand model path (`modelAnchor?.path ?? stem_hand.md3`).
pub fn hand_path(model_anchor: Option<&str>, weapon_path: &str) -> String {
    match model_anchor {
        Some(path) => path.to_string(),
        None => format!("{}_hand.md3", crate::scores::weapon_stem(weapon_path)),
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
pub fn torso_weapon_frame(frame: i32, drop_first: i32, attack_first: i32, attack2_first: i32) -> i32 {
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
pub fn select_hand_frames(use_animation: bool, source: HandFrames, torso: HandFrames) -> HandFrames {
    if use_animation { torso } else { source }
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

/// One seat's supplemental presentation lifecycle.
#[derive(Clone, Debug, PartialEq)]
pub struct SelectedQ3Presentation {
    pub key: SelectedPresentationKey,
    pub actor: String,
    pub seat: u32,
    pub frame: i64,
    pub busy: bool,
    pub closed: bool,
}

impl SelectedQ3Presentation {
    pub fn new(key: SelectedPresentationKey, actor: String, seat: u32) -> Self {
        Self { key, actor, seat, frame: -1, busy: false, closed: false }
    }

    /// `owns` (`!closed`, identity/content/generation, same presentation,
    /// same actor, `active && live`).
    pub fn owns(&self, source: &SelectedPresentationKey, seat: u32, actor: &str, active: bool, live: bool) -> bool {
        !self.closed
            && source.source_id == self.key.source_id
            && source.content == self.key.content
            && source.generation == self.key.generation
            && seat == self.seat
            && actor == self.actor
            && active
            && live
    }

    pub fn assert_current(&self, source: &SelectedPresentationKey, seat: u32, actor: &str, active: bool, live: bool) -> Result<(), String> {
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

    /// `close` (idempotent; `audio.reset()` + `scene = null` in TS).
    pub fn close(&mut self) {
        self.closed = true;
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
    SceneLightPlan { minimum: 0.0, q3_truncated: light_count.min(32) }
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
            return Err("Selected Q3 presentation collection is closed or already preparing".to_string());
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

    /// Retire seats no longer presented (`retainPresentations` in TS).
    pub fn retain_presentations(&mut self, presentations: &[u32]) -> Result<(), String> {
        if self.closed {
            return Err("Selected Q3 presentation collection is closed".to_string());
        }
        let mut failures = Vec::new();
        for seat in self.seats.keys().copied().collect::<Vec<_>>() {
            if !presentations.contains(&seat) {
                self.seats.remove(&seat);
                failures.push(seat);
            }
        }
        // Closures are host-owned; retirement is the observable state here.
        // `AggregateError("Selected Q3 seat retirement failed")` on host faults.
        let _ = failures;
        Ok(())
    }

    /// Retire consumers that do not own the source (`prepare` sweep).
    pub fn evict_unowned(&mut self, source: Option<&SelectedPresentationKey>, active: bool, live: bool) -> usize {
        let mut evicted = 0;
        self.seats.retain(|_, consumer| {
            let owns = match source {
                None => false,
                Some(key) => consumer.owns(key, consumer.seat, consumer.actor.as_str(), active, live),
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

    /// `close` (per-consumer faults aggregate as cleanup failure).
    pub fn close(&mut self) -> Result<(), String> {
        if self.closed {
            return Ok(());
        }
        self.closed = true;
        self.seats.clear();
        Ok(())
    }
}
