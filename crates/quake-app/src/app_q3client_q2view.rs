// NEEDS-LIB-REGISTRATION: pub mod app_q3client_q2view; in crates/quake-app/src/lib.rs
// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 effect view live layer.
//! Port of `src/app/bootstrap/effects/q2-view.ts` (`Q2EffectViews`,
//! `Q2EffectPlayerView`): IR blink timing (10 Hz), nuke-blind blend,
//! sphere-camera lens swap (140 deg FOV), and retention pruning.
//! The String-keyed types at the top own the view-selection facts;
//! the `Live*` layer below applies them to the real `SceneCamera`
//! (lens swap, sphere origin/axis selection) plus the
//! `effects.ts` applications of the view (`sharedPlayerView`
//! bonus-flash tail, `playerView` recipient merge, `pose` lookup).
//! The projection kernel mirrors `perspectiveProjection`
//! (`src/render/scene/view.ts`) locally, because `quake-app` has
//! no `quake-render` dependency.

use std::collections::{HashMap, HashSet};

use quake_contracts::identity::ActorId;
use quake_contracts::math::{Mat4, Vec3, Vec4};
use quake_contracts::render::SceneCamera;
use quake_contracts::session::Q2MissionPackPlayerEffect;
use quake_core::math::angles_to_axis;

/// Sphere-camera FOV in degrees (`perspectiveProjection(140, ...)`).
pub const SPHERE_FOV_DEGREES: f64 = 140.0;

/// IR frames at 10 Hz (`state.irUntil * 10`).
pub const IR_FRAMES_PER_SECOND: f64 = 10.0;

/// IR blink cutoff (`frames > 30`).
pub const IR_BLINK_CUTOFF: i32 = 30;

/// IR blend alpha while IR is active.
pub const IR_BLEND_ALPHA: f64 = 0.2;

/// Mission-pack effect event kinds (excluding `tracker-pain`).
#[derive(Clone, Debug, PartialEq)]
pub enum Q2MissionPackEffect {
    Ir {
        actor: String,
        until: f64,
    },
    NukeBlind {
        actor: String,
        until: f64,
    },
    SphereCamera {
        actor: String,
        sphere: Option<String>,
    },
}

/// Per-player effect state.
#[derive(Clone, Debug, Default)]
pub struct PlayerEffects {
    pub ir_until: f64,
    pub nuke_until: f64,
    pub sphere: Option<String>,
}

/// `Q2EffectPlayerView` in TS.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2EffectPlayerView {
    pub use_sphere: bool,
    pub infrared: bool,
    pub blend: Option<[f64; 4]>,
}

impl Q2EffectPlayerView {
    pub fn plain() -> Self {
        Self {
            use_sphere: false,
            infrared: false,
            blend: None,
        }
    }
}

/// IR active frames: `round(irUntil*10) - round(seconds*10)`.
pub fn ir_frames(ir_until: f64, seconds: f64) -> i32 {
    (ir_until * IR_FRAMES_PER_SECOND).round() as i32
        - (seconds * IR_FRAMES_PER_SECOND).round() as i32
}

/// IR visible: frames positive and (far out or blink bit set).
pub fn ir_visible(frames: i32) -> bool {
    frames > 0 && (frames > IR_BLINK_CUTOFF || (frames & 4) != 0)
}

/// Nuke-blind alpha clamped to [0,1] over 2 seconds.
pub fn nuke_alpha(nuke_until: f64, seconds: f64) -> f64 {
    ((nuke_until - seconds) / 2.0).clamp(0.0, 1.0)
}

/// Combined blend: nuke alpha plus IR tint.
pub fn effect_blend(nuke_until: f64, seconds: f64, infrared: bool) -> Option<[f64; 4]> {
    let nuke = nuke_alpha(nuke_until, seconds);
    let alpha = nuke + (1.0 - nuke) * if infrared { IR_BLEND_ALPHA } else { 0.0 };
    if alpha <= 0.0 {
        return None;
    }
    let fraction = nuke / alpha;
    Some([1.0, fraction, fraction, alpha])
}

/// Sphere vertical FOV from viewport aspect (140 deg horizontal).
pub fn sphere_vertical_fov(width: f64, height: f64) -> f64 {
    if width <= 0.0 {
        return 0.0;
    }
    ((height / width) * ((SPHERE_FOV_DEGREES * std::f64::consts::PI / 360.0).tan())).atan() * 360.0
        / std::f64::consts::PI
}

/// `Q2EffectViews` in TS.
#[derive(Clone, Debug, Default)]
pub struct Q2EffectViews {
    players: HashMap<String, PlayerEffects>,
}

impl Q2EffectViews {
    pub fn new() -> Self {
        Self {
            players: HashMap::new(),
        }
    }

    pub fn receive(&mut self, event: &Q2MissionPackEffect) {
        let actor = match event {
            Q2MissionPackEffect::Ir { actor, .. } => actor,
            Q2MissionPackEffect::NukeBlind { actor, .. } => actor,
            Q2MissionPackEffect::SphereCamera { actor, .. } => actor,
        };
        let state = self.players.entry(actor.clone()).or_default();
        match event {
            Q2MissionPackEffect::Ir { until, .. } => state.ir_until = *until,
            Q2MissionPackEffect::NukeBlind { until, .. } => state.nuke_until = *until,
            Q2MissionPackEffect::SphereCamera { sphere, .. } => state.sphere = sphere.clone(),
        }
    }

    pub fn frame(&self, actor: &str, seconds: f64, pose_present: bool) -> Q2EffectPlayerView {
        let Some(state) = self.players.get(actor) else {
            return Q2EffectPlayerView::plain();
        };
        let infrared = ir_visible(ir_frames(state.ir_until, seconds));
        let blend = effect_blend(state.nuke_until, seconds, infrared);
        let use_sphere = state.sphere.is_some() && pose_present;
        Q2EffectPlayerView {
            use_sphere,
            infrared,
            blend,
        }
    }

    pub fn retain(&mut self, actors: &std::collections::HashSet<String>) {
        self.players.retain(|actor, state| {
            if !actors.contains(actor) {
                return false;
            }
            if let Some(sphere) = &state.sphere {
                if !actors.contains(sphere) {
                    state.sphere = None;
                }
            }
            true
        });
    }

    pub fn clear(&mut self) {
        self.players.clear();
    }

    pub fn len(&self) -> usize {
        self.players.len()
    }

    pub fn is_empty(&self) -> bool {
        self.players.is_empty()
    }
}

// ---------------------------------------------------------------------------
// Live layer: `Q2EffectViews.frame` over the real `SceneCamera`, plus
// the `effects.ts` applications (`pose`, `sharedPlayerView`,
// `playerView`). The facts above keep the String-keyed kernels; the
// types below speak `ActorId` / `SceneCamera` / `Vec4` directly.
// ---------------------------------------------------------------------------

/// Sphere-camera far plane (`perspectiveProjection(140, vertical, 16384)`).
pub const SPHERE_FAR: f64 = 16384.0;

/// Default near plane (`perspectiveProjection(..., near = 4)`).
pub const PERSPECTIVE_NEAR_DEFAULT: f64 = 4.0;

/// `RangeError` text `perspectiveProjection` throws for bad fields
/// of view or unordered clipping distances.
pub const PERSPECTIVE_RANGE_ERROR: &str =
    "Camera requires finite fields of view and ordered positive clipping distances";

/// Bonus-flash color (`215/255, 186/255, 69/255` in
/// `sharedPlayerView`, from WinQuake `V_BonusFlash_f`/`V_CalcBlend`).
pub const BONUS_FLASH_COLOR: [f64; 3] = [215.0 / 255.0, 186.0 / 255.0, 69.0 / 255.0];

/// Bonus-flash ceiling in percent (`Math.min(50, ...)`).
pub const BONUS_FLASH_MAX_PERCENT: f64 = 50.0;

/// Bonus-flash decay in percent per second (`(until - seconds) * 100`).
pub const BONUS_FLASH_DECAY_PER_SECOND: f64 = 100.0;

/// Retained sphere-camera payload: the fields of the
/// `sphere-camera` effect spread-copied by `receive` in TS
/// (`{ ...event, origin: { ... }, angles: { ... } }`; the actor is
/// the map key, so it is not repeated here). A retained payload
/// always carries `Some` sphere: an event with a null sphere
/// clears the slot instead of storing a payload.
#[derive(Clone, Debug, PartialEq)]
pub struct LiveSphereCamera {
    pub sphere: Option<ActorId>,
    pub origin: Vec3,
    pub angles: Vec3,
}

/// Live per-player effect state (`PlayerEffects` in TS).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LivePlayerEffects {
    pub ir_until: f64,
    pub nuke_until: f64,
    pub sphere: Option<LiveSphereCamera>,
}

/// Live `Q2EffectPlayerView` in TS (`{ camera, infrared, blend }`).
#[derive(Clone, Debug, PartialEq)]
pub struct LiveQ2EffectPlayerView {
    pub camera: SceneCamera,
    pub infrared: bool,
    pub blend: Option<Vec4>,
}

/// One pose seat frames sample (`poses` entries in `effects.ts`:
/// `Pick<SimulationPresentation, "actor" | "origin" | "angles">`).
#[derive(Clone, Debug, PartialEq)]
pub struct LiveEffectPose {
    pub actor: ActorId,
    pub origin: Vec3,
    pub angles: Vec3,
}

/// `perspectiveProjection` in `src/render/scene/view.ts`
/// (column-major): the `Math.fround` staging runs in f64 via the
/// binary32 round-trip, then stores into the f32 `Mat4`. `None`
/// near selects the TS default of 4. Fields of view must be
/// finite and inside (0, 180); clipping distances must be finite,
/// positive and ordered, else the TS `RangeError` text.
pub fn perspective_projection(
    fov_x: f64,
    fov_y: f64,
    far: f64,
    near: Option<f64>,
) -> Result<Mat4, String> {
    let near = near.unwrap_or(PERSPECTIVE_NEAR_DEFAULT);
    if !(fov_x.is_finite() && fov_x > 0.0 && fov_x < 180.0)
        || !(fov_y.is_finite() && fov_y > 0.0 && fov_y < 180.0)
        || !far.is_finite()
        || !near.is_finite()
        || near <= 0.0
        || far <= near
    {
        return Err(PERSPECTIVE_RANGE_ERROR.to_string());
    }
    let fro = |value: f64| value as f32 as f64;
    let width = fro(2.0 * fro(near * (fov_x * std::f64::consts::PI / 360.0).tan()));
    let height = fro(2.0 * fro(near * (fov_y * std::f64::consts::PI / 360.0).tan()));
    let depth = fro(far - near);
    let values = [
        fro((2.0 * near) / width),
        0.0,
        0.0,
        0.0,
        0.0,
        fro((2.0 * near) / height),
        0.0,
        0.0,
        0.0,
        0.0,
        fro(-fro(far + near) / depth),
        -1.0,
        0.0,
        0.0,
        fro(fro(-2.0 * far * near) / depth),
        0.0,
    ];
    Ok(values.map(|value| value as f32))
}

/// Sphere-camera selection block in `frame`: the 140-degree lens
/// replaces only projection indices 0 and 5 of a copy of the seat
/// camera; origin and axis come from the sphere. The vertical
/// field of view is derived from the seat viewport aspect exactly
/// as in TS, so a degenerate viewport surfaces the
/// `perspectiveProjection` range error instead of a camera.
pub fn sphere_camera(
    camera: &SceneCamera,
    origin: Vec3,
    angles: Vec3,
) -> Result<SceneCamera, String> {
    let vertical = ((camera.viewport.height / camera.viewport.width)
        * (SPHERE_FOV_DEGREES * std::f64::consts::PI / 360.0).tan())
    .atan()
        * 360.0
        / std::f64::consts::PI;
    let lens = perspective_projection(SPHERE_FOV_DEGREES, vertical, SPHERE_FAR, None)?;
    let mut selected = camera.clone();
    selected.projection[0] = lens[0];
    selected.projection[5] = lens[5];
    selected.origin = origin;
    selected.axis = angles_to_axis(angles);
    Ok(selected)
}

/// `pose(actor)` in `effects.ts`: the first pose whose actor
/// equals the query (`poses.find(...)` in TS).
pub fn find_pose<'a>(poses: &'a [LiveEffectPose], actor: &ActorId) -> Option<&'a LiveEffectPose> {
    poses.iter().find(|pose| pose.actor.equals(actor))
}

/// Live `Q2EffectViews` in TS, keyed by the real `ActorId`.
#[derive(Clone, Debug, Default)]
pub struct LiveQ2EffectViews {
    players: HashMap<ActorId, LivePlayerEffects>,
}

impl LiveQ2EffectViews {
    pub fn new() -> Self {
        Self {
            players: HashMap::new(),
        }
    }

    /// `receive` in TS: admitted kinds create the zeroed entry on
    /// first sight, then overwrite their own field. The TS
    /// signature excludes `tracker-pain` at the type level; the
    /// shared Rust enum carries it, so that kind is a no-op here
    /// (no entry is created). Sphere payloads are copied whole
    /// (origin/angles spread in TS); a null sphere clears the slot.
    pub fn receive(&mut self, event: &Q2MissionPackPlayerEffect) {
        let actor = match event {
            Q2MissionPackPlayerEffect::TrackerPain { .. } => return,
            Q2MissionPackPlayerEffect::Ir { actor, .. } => actor,
            Q2MissionPackPlayerEffect::NukeBlind { actor, .. } => actor,
            Q2MissionPackPlayerEffect::SphereCamera { actor, .. } => actor,
        };
        let state = self.players.entry(actor.clone()).or_default();
        match event {
            Q2MissionPackPlayerEffect::Ir { until, .. } => state.ir_until = *until,
            Q2MissionPackPlayerEffect::NukeBlind { until, .. } => state.nuke_until = *until,
            Q2MissionPackPlayerEffect::SphereCamera {
                sphere,
                origin,
                angles,
                ..
            } => {
                state.sphere = match sphere {
                    None => None,
                    Some(target) => Some(LiveSphereCamera {
                        sphere: Some(target.clone()),
                        origin: *origin,
                        angles: *angles,
                    }),
                };
            }
            Q2MissionPackPlayerEffect::TrackerPain { .. } => {}
        }
    }

    /// `frame` in TS. An unknown actor returns the seat camera
    /// unchanged with no infrared and no blend. The sphere leg
    /// reads the live pose origin for the sphere actor and falls
    /// back to the retained event origin
    /// (`pose(sphere)?.origin ?? sphere.origin`); the only
    /// failure is the sphere lens range error.
    pub fn frame(
        &self,
        actor: &ActorId,
        camera: &SceneCamera,
        seconds: f64,
        mut pose: impl FnMut(&ActorId) -> Option<Vec3>,
    ) -> Result<LiveQ2EffectPlayerView, String> {
        let Some(state) = self.players.get(actor) else {
            return Ok(LiveQ2EffectPlayerView {
                camera: camera.clone(),
                infrared: false,
                blend: None,
            });
        };
        let infrared = ir_visible(ir_frames(state.ir_until, seconds));
        let nuke = nuke_alpha(state.nuke_until, seconds);
        let alpha = nuke + (1.0 - nuke) * if infrared { IR_BLEND_ALPHA } else { 0.0 };
        let blend = if alpha > 0.0 {
            let fraction = nuke / alpha;
            Some(Vec4 {
                x: 1.0,
                y: fraction as f32,
                z: fraction as f32,
                w: alpha as f32,
            })
        } else {
            None
        };
        let mut selected = camera.clone();
        if let Some(sphere) = &state.sphere {
            if let Some(target) = &sphere.sphere {
                let origin = pose(target).unwrap_or(sphere.origin);
                selected = sphere_camera(camera, origin, sphere.angles)?;
            }
        }
        Ok(LiveQ2EffectPlayerView {
            camera: selected,
            infrared,
            blend,
        })
    }

    /// `frame` fed by a pose table (`actor => this.pose(actor)` in
    /// `effects.ts`): the pose callback resolves through
    /// [`find_pose`] and contributes only the origin, as in TS.
    pub fn frame_with_poses(
        &self,
        actor: &ActorId,
        camera: &SceneCamera,
        seconds: f64,
        poses: &[LiveEffectPose],
    ) -> Result<LiveQ2EffectPlayerView, String> {
        self.frame(actor, camera, seconds, |target| {
            find_pose(poses, target).map(|pose| pose.origin)
        })
    }

    /// `sharedPlayerView` in `effects.ts`: [`frame_with_poses`]
    /// plus the bonus-flash tail. The caller passes the world
    /// seconds (`this.time ?? 0` in TS) and the actor's
    /// bonus-flash deadline, when one is recorded.
    ///
    /// [`frame_with_poses`]: Self::frame_with_poses
    pub fn shared_player_view(
        &self,
        actor: &ActorId,
        camera: &SceneCamera,
        seconds: f64,
        bonus_until: Option<f64>,
        poses: &[LiveEffectPose],
    ) -> Result<LiveQ2EffectPlayerView, String> {
        let view = self.frame_with_poses(actor, camera, seconds, poses)?;
        Ok(apply_bonus_flash(view, bonus_until, seconds))
    }

    /// `retain` in TS: drop players outside the live set; a live
    /// player whose sphere target left the set keeps the entry
    /// with the sphere link cleared.
    pub fn retain(&mut self, actors: &HashSet<ActorId>) {
        self.players.retain(|actor, state| {
            if !actors.contains(actor) {
                return false;
            }
            if let Some(sphere) = &state.sphere {
                if let Some(target) = &sphere.sphere {
                    if !actors.contains(target) {
                        state.sphere = None;
                    }
                }
            }
            true
        });
    }

    /// `clear` in TS.
    pub fn clear(&mut self) {
        self.players.clear();
    }

    pub fn len(&self) -> usize {
        self.players.len()
    }

    pub fn is_empty(&self) -> bool {
        self.players.is_empty()
    }
}

/// Bonus-flash percent (`sharedPlayerView` in `effects.ts`): 50
/// percent at the deadline side, decaying at 100 per second,
/// clamped into [0, 50] (`V_BonusFlash_f` / `V_CalcBlend`).
pub fn bonus_flash_percent(until: f64, seconds: f64) -> f64 {
    ((until - seconds) * BONUS_FLASH_DECAY_PER_SECOND)
        .max(0.0)
        .min(BONUS_FLASH_MAX_PERCENT)
}

fn blend_array(blend: Vec4) -> [f64; 4] {
    [
        f64::from(blend.x),
        f64::from(blend.y),
        f64::from(blend.z),
        f64::from(blend.w),
    ]
}

fn blend_vec4(blend: [f64; 4]) -> Vec4 {
    Vec4 {
        x: blend[0] as f32,
        y: blend[1] as f32,
        z: blend[2] as f32,
        w: blend[3] as f32,
    }
}

/// `addQ2Blend` over the live `Vec4` (kernel:
/// `quake_content::q2_view::add_q2_blend`): a non-positive alpha
/// keeps the input blend.
pub fn add_q2_blend_vec4(blend: Vec4, color: [f64; 3], alpha: f64) -> Vec4 {
    blend_vec4(quake_content::q2_view::add_q2_blend(
        blend_array(blend),
        color,
        alpha,
    ))
}

/// Bonus-flash tail of `sharedPlayerView`: no recorded deadline
/// or a zero percent keeps the view; otherwise the flash color
/// is folded over the current blend (transparent black when
/// absent) at `percent / 255`.
pub fn apply_bonus_flash(
    view: LiveQ2EffectPlayerView,
    bonus_until: Option<f64>,
    seconds: f64,
) -> LiveQ2EffectPlayerView {
    let Some(until) = bonus_until else {
        return view;
    };
    let percent = bonus_flash_percent(until, seconds);
    if percent == 0.0 {
        return view;
    }
    let base = view.blend.unwrap_or(Vec4 {
        x: 0.0,
        y: 0.0,
        z: 0.0,
        w: 0.0,
    });
    LiveQ2EffectPlayerView {
        blend: Some(add_q2_blend_vec4(base, BONUS_FLASH_COLOR, percent / 255.0)),
        ..view
    }
}

/// `playerView` in `effects.ts`: merge the recipient-local view
/// over the shared view. The local view (computed by the
/// recipient's own store over `shared.camera`) wins the camera,
/// infrared is the OR of both, and a present local blend folds
/// over the shared blend (transparent black when absent) at its
/// own alpha; an absent local blend keeps the shared blend.
/// Without a recipient store the shared view is returned as is.
pub fn recipient_player_view(
    shared: LiveQ2EffectPlayerView,
    local: Option<LiveQ2EffectPlayerView>,
) -> LiveQ2EffectPlayerView {
    let Some(local) = local else {
        return shared;
    };
    let blend = match local.blend {
        None => shared.blend,
        Some(local_blend) => {
            let base = shared.blend.unwrap_or(Vec4 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
                w: 0.0,
            });
            Some(add_q2_blend_vec4(
                base,
                [
                    f64::from(local_blend.x),
                    f64::from(local_blend.y),
                    f64::from(local_blend.z),
                ],
                f64::from(local_blend.w),
            ))
        }
    };
    LiveQ2EffectPlayerView {
        camera: local.camera,
        infrared: shared.infrared || local.infrared,
        blend,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ir_blink_timing() {
        assert_eq!(ir_frames(3.0, 2.0), 10);
        assert!(ir_visible(31));
        assert!(ir_visible(4));
        assert!(!ir_visible(1));
        assert!(!ir_visible(0));
        assert!(!ir_visible(-5));
    }

    #[test]
    fn blend_cases() {
        assert_eq!(effect_blend(0.0, 10.0, false), None);
        let blend = effect_blend(12.0, 10.0, false).unwrap();
        assert!((blend[3] - 1.0).abs() < 1e-9);
        let ir_only = effect_blend(0.0, 10.0, true).unwrap();
        assert!((ir_only[3] - 0.2).abs() < 1e-9);
    }

    #[test]
    fn sphere_fov_square_viewport() {
        let vertical = sphere_vertical_fov(640.0, 480.0);
        // TS: 2*atan((h/w)*tan(140/2)) = 2*atan(0.75*2.747)=128.2 deg
        assert!((vertical - 128.2).abs() < 5.0, "vertical={vertical}");
        assert_eq!(sphere_vertical_fov(0.0, 480.0), 0.0);
    }

    #[test]
    fn receive_frame_retain() {
        let mut views = Q2EffectViews::new();
        views.receive(&Q2MissionPackEffect::Ir {
            actor: "a".to_string(),
            until: 20.0,
        });
        views.receive(&Q2MissionPackEffect::SphereCamera {
            actor: "a".to_string(),
            sphere: Some("b".to_string()),
        });
        // ir frames =10 -> (10&4)==0 and 10<30, so not visible per TS blink rule;
        // use a visible interval: until 20 at 16.9s => 31 frames visible
        let view = views.frame("a", 16.9, true);
        assert!(view.infrared);
        assert!(view.use_sphere);
        let missing = views.frame("ghost", 16.9, true);
        assert_eq!(missing, Q2EffectPlayerView::plain());
        let actors: std::collections::HashSet<String> = ["a".to_string()].into_iter().collect();
        views.retain(&actors);
        // Sphere target b is gone, so the link clears.
        let view = views.frame("a", 16.9, true);
        assert!(!view.use_sphere);
    }
}
