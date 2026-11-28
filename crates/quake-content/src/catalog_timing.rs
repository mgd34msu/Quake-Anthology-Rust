// SPDX-License-Identifier: GPL-2.0-or-later
//! Native provider timing profiles.
//! Port of `src/content/catalog/timing.ts` (`nativeProviderTiming`).

/// Game family selector.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GameFamily {
    Q1,
    Q2,
    Q3,
}

/// Numeric profile: binary32 arithmetic, rounded each operation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NumericProfile {
    pub id: &'static str,
    pub arithmetic_kind: &'static str,
    pub round: &'static str,
    pub scalar_storage: &'static str,
    pub float_to_int: &'static str,
    pub integer_overflow: &'static str,
}

/// Clock profile.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ClockProfile {
    Q1Netquake {
        minimum_frame_seconds: f64,
        maximum_frame_seconds: f64,
        fixed_frame_seconds: Option<f64>,
    },
    Q2Rerelease {
        frame_milliseconds: f64,
        preparation: &'static str,
    },
    Q2Classic {
        frame_milliseconds: f64,
    },
    Q3 {
        server_frame_milliseconds: f64,
        fixed_movement_milliseconds: Option<f64>,
        maximum_command_milliseconds: f64,
    },
}

/// Provider timing profile.
#[derive(Clone, Debug, PartialEq)]
pub struct ProviderTiming {
    pub provider: String,
    pub numeric: NumericProfile,
    pub clock: ClockProfile,
}

/// Build the native provider timing profile for a family/edition.
pub fn native_provider_timing(
    provider: &str,
    family: GameFamily,
    rerelease: bool,
) -> ProviderTiming {
    ProviderTiming {
        provider: provider.to_string(),
        numeric: NumericProfile {
            id: match family {
                GameFamily::Q1 => "q1:binary32",
                GameFamily::Q2 => "q2:binary32",
                GameFamily::Q3 => "q3:binary32",
            },
            arithmetic_kind: "binary32",
            round: "each-operation",
            scalar_storage: "binary32",
            float_to_int: "checked-c-truncation",
            integer_overflow: "wrap32",
        },
        clock: match family {
            GameFamily::Q1 => ClockProfile::Q1Netquake {
                minimum_frame_seconds: 0.001,
                maximum_frame_seconds: 0.1,
                fixed_frame_seconds: None,
            },
            GameFamily::Q2 => {
                if rerelease {
                    ClockProfile::Q2Rerelease {
                        frame_milliseconds: 25.0,
                        preparation: "before-frame",
                    }
                } else {
                    ClockProfile::Q2Classic {
                        frame_milliseconds: 100.0,
                    }
                }
            }
            GameFamily::Q3 => ClockProfile::Q3 {
                server_frame_milliseconds: 50.0,
                fixed_movement_milliseconds: None,
                maximum_command_milliseconds: 200.0,
            },
        },
    }
}

/// `providerTiming`: the recipe's timing entry for one provider.
pub fn provider_timing(
    timing: &[ProviderTiming],
    provider: &str,
) -> Result<ProviderTiming, String> {
    timing
        .iter()
        .find(|entry| entry.provider == provider)
        .cloned()
        .ok_or_else(|| format!("Recipe has no timing for {provider}"))
}

/// `admitWeaponTiming`: append when new; an existing provider entry must
/// match numeric and clock profiles exactly or admission fails.
pub fn admit_weapon_timing(
    timing: &mut Vec<ProviderTiming>,
    weapon: ProviderTiming,
) -> Result<(), String> {
    let Some(existing) = timing
        .iter()
        .find(|entry| entry.provider == weapon.provider)
    else {
        timing.push(weapon);
        return Ok(());
    };
    let actual = existing.numeric;
    let expected = weapon.numeric;
    let numeric_matches = actual.id == expected.id
        && actual.arithmetic_kind == "binary32"
        && expected.arithmetic_kind == "binary32"
        && actual.round == expected.round
        && actual.scalar_storage == expected.scalar_storage
        && actual.float_to_int == expected.float_to_int
        && actual.integer_overflow == expected.integer_overflow;
    let clock_matches = match (existing.clock, weapon.clock) {
        (
            ClockProfile::Q1Netquake {
                minimum_frame_seconds,
                maximum_frame_seconds,
                fixed_frame_seconds,
            },
            ClockProfile::Q1Netquake {
                minimum_frame_seconds: wanted_minimum,
                maximum_frame_seconds: wanted_maximum,
                fixed_frame_seconds: wanted_fixed,
            },
        ) => {
            minimum_frame_seconds == wanted_minimum
                && maximum_frame_seconds == wanted_maximum
                && fixed_frame_seconds == wanted_fixed
        }
        (
            ClockProfile::Q2Classic { frame_milliseconds },
            ClockProfile::Q2Classic {
                frame_milliseconds: wanted,
            },
        ) => frame_milliseconds == wanted,
        (
            ClockProfile::Q2Rerelease {
                frame_milliseconds,
                preparation,
            },
            ClockProfile::Q2Rerelease {
                frame_milliseconds: wanted,
                preparation: wanted_preparation,
            },
        ) => frame_milliseconds == wanted && preparation == wanted_preparation,
        (
            ClockProfile::Q3 {
                server_frame_milliseconds,
                fixed_movement_milliseconds,
                maximum_command_milliseconds,
            },
            ClockProfile::Q3 {
                server_frame_milliseconds: wanted_server,
                fixed_movement_milliseconds: wanted_fixed,
                maximum_command_milliseconds: wanted_maximum,
            },
        ) => {
            server_frame_milliseconds == wanted_server
                && fixed_movement_milliseconds == wanted_fixed
                && maximum_command_milliseconds == wanted_maximum
        }
        _ => false,
    };
    if numeric_matches && clock_matches {
        Ok(())
    } else {
        Err(format!(
            "Selected weapon provider {} has conflicting timing",
            weapon.provider
        ))
    }
}
