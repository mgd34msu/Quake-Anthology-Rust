// SPDX-License-Identifier: GPL-2.0-or-later
//! Frontend preference diff/seat kernels.
//! Port of `changedFrontendPreferences` / `frontendSeatSettings` /
//! `frontendMouseTuning` in `app/bootstrap/frontend-preferences.ts`.
//! All other frontend-preference functions route through the
//! `ConfigStore`/settings UI host and stay host-bound.

/// Mouse tuning defaults overlaid by the frontend preferences.
#[derive(Clone, Debug, PartialEq)]
pub struct MouseTuning {
    pub sensitivity: f64,
    pub pitch: f64,
    pub yaw: f64,
    pub acceleration: f64,
    pub filter: bool,
    pub look_spring: bool,
    pub look_strafe: bool,
    pub free_look: bool,
    pub invert_pitch: bool,
}

/// Flattened frontend preference values (the `FrontendPreferenceOverrides`
/// key set from `frontend-preferences.ts`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FrontendPreferences {
    pub effects_volume: Option<f64>,
    pub music_volume: Option<f64>,
    pub controller_vibration: Option<bool>,
    pub controller_vibration_strength: Option<f64>,
    pub sensitivity: Option<f64>,
    pub pitch: Option<f64>,
    pub yaw: Option<f64>,
    pub acceleration: Option<f64>,
    pub filter: Option<bool>,
    pub look_spring: Option<bool>,
    pub look_strafe: Option<bool>,
    pub free_look: Option<bool>,
    pub invert_mouse: Option<bool>,
    pub always_run: Option<bool>,
}

/// `frontendMouseTuning` in `app/bootstrap/frontend-preferences.ts`:
/// copies the incoming tuning, overlaying only defined values.
pub fn frontend_mouse_tuning(values: &FrontendPreferences, mouse: &MouseTuning) -> MouseTuning {
    let mut tuning = mouse.clone();
    if let Some(sensitivity) = values.sensitivity {
        tuning.sensitivity = sensitivity;
    }
    if let Some(pitch) = values.pitch {
        tuning.pitch = pitch;
    }
    if let Some(yaw) = values.yaw {
        tuning.yaw = yaw;
    }
    if let Some(acceleration) = values.acceleration {
        tuning.acceleration = acceleration;
    }
    if let Some(filter) = values.filter {
        tuning.filter = filter;
    }
    if let Some(look_spring) = values.look_spring {
        tuning.look_spring = look_spring;
    }
    if let Some(look_strafe) = values.look_strafe {
        tuning.look_strafe = look_strafe;
    }
    if let Some(free_look) = values.free_look {
        tuning.free_look = free_look;
    }
    if let Some(invert_mouse) = values.invert_mouse {
        tuning.invert_pitch = invert_mouse;
    }
    tuning
}

/// `changedFrontendPreferences` in `app/bootstrap/frontend-preferences.ts`:
/// fields keep their `selected` value unless changed before→after.
pub fn changed_frontend_preferences(
    before: &FrontendPreferences,
    after: &FrontendPreferences,
    selected: &FrontendPreferences,
) -> FrontendPreferences {
    let mut changed = selected.clone();
    if after.controller_vibration_strength != before.controller_vibration_strength {
        changed.controller_vibration_strength = after.controller_vibration_strength;
    }
    if after.controller_vibration != before.controller_vibration {
        changed.controller_vibration = after.controller_vibration;
    }
    if after.effects_volume != before.effects_volume {
        changed.effects_volume = after.effects_volume;
    }
    if after.music_volume != before.music_volume {
        changed.music_volume = after.music_volume;
    }
    if after.sensitivity != before.sensitivity {
        changed.sensitivity = after.sensitivity;
    }
    if after.pitch != before.pitch {
        changed.pitch = after.pitch;
    }
    if after.yaw != before.yaw {
        changed.yaw = after.yaw;
    }
    if after.acceleration != before.acceleration {
        changed.acceleration = after.acceleration;
    }
    if after.filter != before.filter {
        changed.filter = after.filter;
    }
    if after.look_spring != before.look_spring {
        changed.look_spring = after.look_spring;
    }
    if after.look_strafe != before.look_strafe {
        changed.look_strafe = after.look_strafe;
    }
    if after.free_look != before.free_look {
        changed.free_look = after.free_look;
    }
    if after.invert_mouse != before.invert_mouse {
        changed.invert_mouse = after.invert_mouse;
    }
    if after.always_run != before.always_run {
        changed.always_run = after.always_run;
    }
    changed
}

/// Saved seat settings (`SeatSettings` in `settings/config.ts`, the
/// fields `frontendSeatSettings` touches).
#[derive(Clone, Debug, PartialEq)]
pub struct SeatSettings {
    pub mouse: MouseTuning,
    pub always_run: bool,
    pub rumble: bool,
    pub rumble_strength: f64,
}

/// `frontendSeatSettings` in `app/bootstrap/frontend-preferences.ts`.
pub fn frontend_seat_settings(
    values: &FrontendPreferences,
    saved: &SeatSettings,
) -> SeatSettings {
    let mut seat = saved.clone();
    seat.mouse = frontend_mouse_tuning(values, &saved.mouse);
    if let Some(always_run) = values.always_run {
        seat.always_run = always_run;
    }
    if let Some(rumble) = values.controller_vibration {
        seat.rumble = rumble;
    }
    if let Some(strength) = values.controller_vibration_strength {
        seat.rumble_strength = strength;
    }
    seat
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tuning() -> MouseTuning {
        MouseTuning {
            sensitivity: 1.0,
            pitch: 1.0,
            yaw: 1.0,
            acceleration: 0.0,
            filter: false,
            look_spring: false,
            look_strafe: false,
            free_look: false,
            invert_pitch: false,
        }
    }

    #[test]
    fn mouse_overlay() {
        let values = FrontendPreferences {
            sensitivity: Some(2.5),
            invert_mouse: Some(true),
            ..FrontendPreferences::default()
        };
        let tuned = frontend_mouse_tuning(&values, &tuning());
        assert_eq!(tuned.sensitivity, 2.5);
        assert!(tuned.invert_pitch);
        assert_eq!(tuned.pitch, 1.0);
    }

    #[test]
    fn changed_diff() {
        let before = FrontendPreferences::default();
        let after = FrontendPreferences {
            effects_volume: Some(0.5),
            always_run: Some(true),
            ..FrontendPreferences::default()
        };
        let selected = FrontendPreferences {
            music_volume: Some(0.1),
            ..FrontendPreferences::default()
        };
        let changed = changed_frontend_preferences(&before, &after, &selected);
        assert_eq!(changed.effects_volume, Some(0.5));
        assert!(changed.always_run.unwrap());
        assert_eq!(changed.music_volume, Some(0.1));
        assert_eq!(changed.sensitivity, None);
    }

    #[test]
    fn seat_settings() {
        let values = FrontendPreferences {
            always_run: Some(true),
            controller_vibration: Some(true),
            controller_vibration_strength: Some(0.7),
            ..FrontendPreferences::default()
        };
        let saved = SeatSettings {
            mouse: tuning(),
            always_run: false,
            rumble: false,
            rumble_strength: 0.0,
        };
        let seat = frontend_seat_settings(&values, &saved);
        assert!(seat.always_run);
        assert!(seat.rumble);
        assert_eq!(seat.rumble_strength, 0.7);
    }
}
