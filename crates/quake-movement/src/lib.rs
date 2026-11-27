// SPDX-License-Identifier: GPL-2.0-or-later
//! Swappable player movement providers (Q1, Q2, Q3, QuakeWorld).
//! Port of `src/movement/`.

#![allow(
    clippy::too_many_arguments,
    clippy::type_complexity,
    clippy::large_enum_variant,
    clippy::result_large_err,
    clippy::should_implement_trait,
    clippy::new_without_default,
    clippy::len_without_is_empty,
    clippy::wrong_self_convention,
    clippy::doc_lazy_continuation
)]

pub mod blend;
pub mod client_outputs;
pub mod constants;
pub mod context;
pub mod hull;
pub mod ladder;
pub mod locomotion;
pub mod movement_jumped;
pub mod netquake;
pub mod player_actions;
pub mod player_animation;
pub mod player_movement;
pub mod providers;
pub mod q1_context_decisions;
pub mod q1_monster_decisions;
pub mod q1_netquake_decisions;
pub mod q1_pusher;
pub mod q1_quakeworld_decisions;
pub mod q2_air_categorize;
pub mod q2_bounds;
pub mod q2_classic;
pub mod q2_classic_kernels;
pub mod q2_masks;
pub mod q2_math;
pub mod q2_rerelease;
pub mod q2_rerelease_decisions;
pub mod q2_rerelease_driver;
pub mod q2_types;
pub mod q2_view;
pub mod q3_animation;
pub mod q3_grapple;
pub mod q3_history;
pub mod q3_jump_pad;
pub mod q3_move;
pub mod q3_postures;
pub mod q3_prediction_interp;
pub mod q3_prediction_view;
pub mod q3_provider;
pub mod q3_slide_kernels;
pub mod q3_timers;
pub mod q3_types;
pub mod q3_view;
pub mod q3_weapon;
pub mod quakeworld;
pub mod slide;
pub mod slopes;
pub mod step;
pub mod sweep_body;
pub mod swept;
pub mod walk;
pub mod water_transition;

pub use constants::{
    MoveType, PhysicsPreset, Powerup, Q1MovementHooks, Q1PlayerAction, Q1PlayerInput, Q1SoundPath,
    WeaponState, Q1_CONTENTS_EMPTY, Q1_CONTENTS_LAVA, Q1_CONTENTS_SLIME, Q1_CONTENTS_SOLID,
    Q1_CONTENTS_WATER,
};
pub use player_actions::Q1JumpResult;
pub use q3_weapon::{ExternalWeaponSlot, Q3SourceWeaponOptions};
pub use step::{air_step, apply_gravity, apply_jump, Q1_MOVE_NOCLIP, Q1_MOVE_WALK};
pub use walk::{accelerate, clip_velocity, friction, water_move};

pub use providers::{
    apply_q2_movement_contacts, apply_q2_movement_contacts_classic,
    apply_q2_movement_contacts_rerelease, create_q2_classic_movement_provider,
    create_q2_rerelease_movement_provider, move_q2_classic, move_q2_rerelease, q1_step,
    q2_player_shape, q2_swept_step, q2_walk_step, q3_step_slide, q3_swept_step, q3_walk_step,
    water_step, Q2ClassicMovementProvider, Q2RereleaseMovementProvider,
};

pub use slide::{slide_clip, slide_move, MAX_BUMPS};

pub use sweep_body::{
    sweep_body, sweep_body_paired, BodyTrace, CollisionPolicy, PairedResponse, SweepStop,
};
pub use swept::swept_step;

pub use ladder::ladder_move;

pub use slopes::{is_steep_slope, slope_friction, MAX_SLOPE_Z};

// ---------------------------------------------------------------------------
// Input tuning. Port of `src/input/user-command.ts`
// (`defaultViewInputTuning`, `clamp`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ViewInputTuning {
    pub forward_speed: f64,
    pub back_speed: f64,
    pub side_speed: f64,
    pub up_speed: f64,
    pub yaw_speed: f64,
    pub pitch_speed: f64,
    pub angle_speed_multiplier: f64,
    pub move_speed_multiplier: f64,
    pub always_run: bool,
}

/// `defaultViewInputTuning`.
pub fn default_view_input_tuning(dialect: &str) -> ViewInputTuning {
    ViewInputTuning {
        forward_speed: 200.0,
        back_speed: 200.0,
        side_speed: if dialect.starts_with("q1") {
            350.0
        } else {
            200.0
        },
        up_speed: 200.0,
        yaw_speed: 140.0,
        pitch_speed: 150.0,
        angle_speed_multiplier: 1.5,
        move_speed_multiplier: 2.0,
        always_run: !dialect.starts_with("q1"),
    }
}

/// `clamp` (symmetric).
pub fn clamp_move(value: f64, maximum: f64) -> f64 {
    (-maximum).max(value.min(maximum))
}

/// `q1Yaw` (ANGLE2SHORT round trip).
pub fn q1_yaw(angle: f64) -> f64 {
    fn f(v: f64) -> f64 {
        (v as f32) as f64
    }
    let word = (f(angle * 65536.0) / 360.0).trunc() as i64 & 65535;
    (word as f64) * (360.0 / 65536.0)
}

// ---------------------------------------------------------------------------
// Weapon selection resolution. Port of `src/input/weapon-bindings.ts`
// (`resolveWeaponSelection`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WeaponKind {
    Weapon,
    Powerup,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WeaponBindingItem {
    pub id: String,
    pub label: String,
    pub kind: WeaponKind,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResolvedWeaponSelection {
    pub kind: WeaponKind,
    pub item: String,
}

fn normalize_name(value: &str) -> String {
    value.to_lowercase().replace(' ', "")
}

fn has_forbidden_arg(argument: &str) -> bool {
    argument
        .chars()
        .any(|c| c == ';' || c == '\r' || c == '\n' || c == '\\' || c == '"')
        || argument.contains("//")
        || argument.contains("/*")
}

/// `resolveWeaponSelection` (Q1/Q3 list-lookup paths).
pub fn resolve_weapon_selection(
    command: &str,
    args: &[&str],
    items: &[WeaponBindingItem],
) -> Option<ResolvedWeaponSelection> {
    let name = command.to_lowercase();
    if name != "use" && name != "weapon" && name != "impulse" {
        return None;
    }
    if args.is_empty() || args.iter().any(|a| has_forbidden_arg(a)) {
        return None;
    }
    if name == "use" {
        let requested = args
            .iter()
            .map(|a| normalize_name(a))
            .collect::<Vec<_>>()
            .join("");
        if let Some(canonical) = items.iter().find(|item| item.id == requested) {
            return Some(ResolvedWeaponSelection {
                kind: canonical.kind,
                item: canonical.id.clone(),
            });
        }
        let matching: Vec<&WeaponBindingItem> = items
            .iter()
            .filter(|item| normalize_name(&item.label) == requested)
            .collect();
        if matching.len() == 1 {
            return Some(ResolvedWeaponSelection {
                kind: matching[0].kind,
                item: matching[0].id.clone(),
            });
        }
        return None;
    }
    if args.len() != 1 {
        return None;
    }
    let argument = args[0];
    if argument.is_empty()
        || !argument.chars().next().map(|c| c != '0').unwrap_or(false)
        || !argument.chars().all(|c| c.is_ascii_digit())
    {
        return None;
    }
    let number: i64 = argument.parse().ok()?;
    // List lookup: the number is a 1-based index into the weapon-kind
    // items in caller order (Q1 impulse order / Q3 weapon order). The
    // table-driven resolver lives in `quake-content`; this crate keeps
    // the order-based contract its callers supply items in.
    let item = items
        .iter()
        .filter(|item| item.kind == WeaponKind::Weapon)
        .nth((number - 1) as usize);
    item.map(|item| ResolvedWeaponSelection {
        kind: item.kind,
        item: item.id.clone(),
    })
}

// ---------------------------------------------------------------------------
// User-command button masks. Port of `src/input/user-command.ts` build path.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ButtonStates {
    pub attack: bool,
    pub jump: bool,
    pub move_up: bool,
    pub use_btn: bool,
    pub holster: bool,
    pub crouch: bool,
    pub move_down: bool,
    pub any_key: bool,
    pub focus_game: bool,
}

/// Q1 button mask (`pressed` semantics; caller folds pressed/active).
pub fn q1_buttons(states: &ButtonStates, attack_allowed: bool) -> u16 {
    let mut buttons = 0;
    if states.attack && attack_allowed {
        buttons |= 1;
    }
    if states.jump || states.move_up {
        buttons |= 2;
    }
    buttons
}

/// Q2 rerelease mask (`holster/jump/crouch` adds).
pub fn q2_rerelease_buttons(states: &ButtonStates) -> u16 {
    let mut buttons = 0;
    if states.use_btn && states.any_key && states.focus_game {
        buttons |= 128;
    }
    if states.holster {
        buttons |= 4;
    }
    if states.jump || states.move_up {
        buttons |= 8;
    }
    if states.crouch || states.move_down {
        buttons |= 16;
    }
    buttons
}

/// Q2 pitch delta clamp (`frame.deltaAngles` wrap + 89 bound).
pub fn q2_pitch_clamp(pitch: f64, delta: f64) -> f64 {
    let mut delta = delta;
    if delta > 180.0 {
        delta -= 360.0;
    }
    let mut pitch = pitch;
    if pitch + delta < -360.0 {
        pitch += 360.0;
    }
    if pitch + delta > 360.0 {
        pitch -= 360.0;
    }
    (-89.0 - delta).max(pitch.min(89.0 - delta))
}

/// Frame time for user commands (`sourceFrameMilliseconds > 250 ? 100 : trunc`).
pub fn user_command_milliseconds(source_frame_ms: f64) -> i64 {
    if source_frame_ms > 250.0 {
        100
    } else {
        source_frame_ms.trunc() as i64
    }
}

pub mod q1_factories;
pub mod q2_dimensions;
pub mod q3_prediction;

#[cfg(test)]
mod tests;
