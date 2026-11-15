// NEEDS-LIB-REGISTRATION: pub mod app_q3client_q2view; in crates/quake-app/src/lib.rs
// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 effect view live layer.
//! Port of `src/app/bootstrap/effects/q2-view.ts` (`Q2EffectViews`,
//! `Q2EffectPlayerView`): IR blink timing (10 Hz), nuke-blind blend,
//! sphere-camera lens swap (140 deg FOV), and retention pruning.
//! Projection math stays with the render owners; this module owns
//! per-player effect state and view selection facts.

use std::collections::HashMap;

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
