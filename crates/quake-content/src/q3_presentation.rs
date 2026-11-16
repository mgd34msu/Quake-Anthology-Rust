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

#[cfg(test)]
mod q3_presentation_tests {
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
