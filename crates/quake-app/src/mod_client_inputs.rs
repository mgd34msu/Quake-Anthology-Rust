// SPDX-License-Identifier: GPL-2.0-or-later
//! Mod client input values.
//! Port of the derivation kernels in
//! `src/world/session/mod-client-input-values.ts`
//! (`modClientInputValues`): jump/impulse detection and
//! rerelease up-move mapping. Mod host and move scale stay
//! host-bound.

/// Command families.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CommandFamily {
    Q1Netquake,
    Q1Quakeworld,
    Q2Classic,
    Q2Rerelease,
    Q3,
}

/// `jump` detection per family.
pub fn jump_active(family: CommandFamily, buttons: i32, up_move: f64) -> bool {
    match family {
        CommandFamily::Q1Netquake | CommandFamily::Q1Quakeworld => (buttons & 2) != 0,
        CommandFamily::Q2Rerelease => (buttons & 8) != 0,
        CommandFamily::Q2Classic | CommandFamily::Q3 => up_move >= 10.0,
    }
}

/// Rerelease up-move from buttons: jump = +1, duck = -1.
pub fn rerelease_up_move(buttons: i32) -> f64 {
    if (buttons & 8) != 0 {
        1.0
    } else if (buttons & 16) != 0 {
        -1.0
    } else {
        0.0
    }
}

/// Impulse fallback chain.
pub fn impulse_value(
    control_impulse: Option<f64>,
    arsenal_impulse: Option<f64>,
    accepted_impulse: Option<f64>,
    command_impulse: f64,
) -> f64 {
    if let Some(control) = control_impulse {
        return control;
    }
    if let Some(arsenal) = arsenal_impulse {
        return arsenal;
    }
    accepted_impulse.unwrap_or(command_impulse)
}

/// Attack float from buttons.
pub fn attack_value(buttons: i32) -> f64 {
    (buttons & 1) as f64
}

/// Seconds-normalized clock values.
pub fn seconds(value: f64, is_seconds: bool) -> f64 {
    if is_seconds {
        value
    } else {
        value / 1000.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn input_values() {
        assert!(jump_active(CommandFamily::Q1Netquake, 2, 0.0));
        assert!(!jump_active(CommandFamily::Q1Netquake, 1, 0.0));
        assert!(jump_active(CommandFamily::Q2Rerelease, 8, 0.0));
        assert!(jump_active(CommandFamily::Q3, 0, 10.0));
        assert!(!jump_active(CommandFamily::Q3, 0, 9.0));
        assert_eq!(rerelease_up_move(8), 1.0);
        assert_eq!(rerelease_up_move(16), -1.0);
        assert_eq!(rerelease_up_move(0), 0.0);
        assert_eq!(impulse_value(Some(3.0), Some(2.0), Some(1.0), 0.0), 3.0);
        assert_eq!(impulse_value(None, Some(2.0), Some(1.0), 0.0), 2.0);
        assert_eq!(impulse_value(None, None, None, 7.0), 7.0);
        assert_eq!(attack_value(1), 1.0);
        assert_eq!(attack_value(2), 0.0);
        assert_eq!(seconds(3000.0, false), 3.0);
        assert_eq!(seconds(3.0, true), 3.0);
    }
}
