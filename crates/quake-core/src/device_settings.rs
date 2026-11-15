// SPDX-License-Identifier: GPL-2.0-or-later
//! Input device cvar defaults and registration (MIDI + joystick).
//! Port of `src/input/device-settings.ts`.

use quake_contracts::common::CommandDialect;

use crate::cvars::{CvarFlag, CvarRegistry, Q2CvarFlag};

#[path = "device_goldens.rs"]
mod device_goldens;

const MIDI_DEFAULTS: &[(&str, &str)] = &[
    ("in_midi", "0"),
    ("in_midiport", "1"),
    ("in_midichannel", "1"),
    ("in_mididevice", "0"),
    ("in_midiseat", "1"),
];

fn joystick_defaults() -> [(&'static str, &'static str, u32); 10] {
    [
        ("in_mouse", "1", CvarFlag::Archive.as_u32()),
        ("in_dgamouse", "1", CvarFlag::Archive.as_u32()),
        ("in_subframe", "1", CvarFlag::Archive.as_u32()),
        ("in_nograb", "0", CvarFlag::None.as_u32()),
        (
            "in_joystick",
            "0",
            CvarFlag::Archive.as_u32() | CvarFlag::Latch.as_u32(),
        ),
        ("in_debugjoystick", "0", CvarFlag::Temporary.as_u32()),
        ("joy_threshold", "0.15", CvarFlag::Archive.as_u32()),
        (
            "in_joystickProfile",
            if cfg!(windows) { "windows" } else { "linux" },
            CvarFlag::Archive.as_u32() | CvarFlag::Latch.as_u32(),
        ),
        ("in_joyBallScale", "0.02", CvarFlag::Archive.as_u32()),
        ("in_joystickSeat", "1", CvarFlag::Archive.as_u32()),
    ]
}

pub fn input_device_cvar_names() -> Vec<&'static str> {
    MIDI_DEFAULTS
        .iter()
        .map(|(name, _)| *name)
        .chain(joystick_defaults().iter().map(|(name, _, _)| *name))
        .collect()
}

pub fn register_midi_settings(cvars: &mut CvarRegistry) {
    for (name, value) in MIDI_DEFAULTS {
        if cvars.get(name).is_none() || cvars.is_console_created(name) {
            cvars.register(name, value, CvarFlag::Archive.as_u32());
        }
    }
}

pub fn register_source_input_settings(cvars: &mut CvarRegistry) {
    for (name, value, flags) in joystick_defaults() {
        let source_flags = match cvars.dialect {
            CommandDialect::Q2Classic | CommandDialect::Q2Rerelease => {
                (if (flags & CvarFlag::Archive.as_u32()) != 0 {
                    Q2CvarFlag::Archive as u32
                } else {
                    0
                }) | (if (flags & CvarFlag::Latch.as_u32()) != 0 {
                    Q2CvarFlag::Latch as u32
                } else {
                    0
                })
            }
            CommandDialect::Q3 => flags,
            _ => flags & CvarFlag::Archive.as_u32(),
        };
        if cvars.get(name).is_none() || cvars.is_console_created(name) {
            cvars.register(name, value, source_flags);
        }
    }
}

pub fn register_input_device_cvars(cvars: &mut CvarRegistry) {
    register_midi_settings(cvars);
    register_source_input_settings(cvars);
}

#[cfg(test)]
mod tests {
    use super::*;
    use quake_contracts::common::{CommandContext, CommandOrigin};
    use quake_contracts::identity::create_identity_owner;

    fn context(dialect: CommandDialect) -> CvarRegistry {
        let owner = create_identity_owner("device-test");
        let ctx = CommandContext {
            session: owner.session().clone(),
            origin: CommandOrigin::LocalConsole,
            producer: None,
        };
        CvarRegistry::new(dialect, ctx)
    }

    fn dialect_for(name: &str) -> CommandDialect {
        match name {
            "all-q1-netquake" => CommandDialect::Q1Netquake,
            "all-q1-quakeworld" => CommandDialect::Q1Quakeworld,
            "all-q2-classic" => CommandDialect::Q2Classic,
            "all-q2-rerelease" => CommandDialect::Q2Rerelease,
            "all-q3" => CommandDialect::Q3,
            "midi-only" => CommandDialect::Q3,
            "source-only" => CommandDialect::Q2Classic,
            "existing" => CommandDialect::Q3,
            _ => CommandDialect::Q3,
        }
    }

    fn dump(registry: &CvarRegistry) -> String {
        input_device_cvar_names()
            .iter()
            .map(|name| match registry.get(name) {
                Some(read) => format!("{name}={}:{}", read.value, read.flags),
                None => format!("{name}=missing"),
            })
            .collect::<Vec<_>>()
            .join(";")
    }

    fn run_case(case: &device_goldens::DeviceCase) -> Vec<(String, String)> {
        let mut obs: Vec<(String, String)> = Vec::new();
        match case.name {
            "names" => {
                obs.push(("names".to_string(), input_device_cvar_names().join(",")));
            }
            "all-q1-netquake" | "all-q1-quakeworld" | "all-q2-classic" | "all-q2-rerelease"
            | "all-q3" => {
                let mut registry = context(dialect_for(case.name));
                register_input_device_cvars(&mut registry);
                obs.push(("dump".to_string(), dump(&registry)));
            }
            "midi-only" => {
                let mut registry = context(dialect_for(case.name));
                register_midi_settings(&mut registry);
                obs.push(("dump".to_string(), dump(&registry)));
            }
            "source-only" => {
                let mut registry = context(dialect_for(case.name));
                register_source_input_settings(&mut registry);
                obs.push(("dump".to_string(), dump(&registry)));
            }
            "existing" => {
                let mut registry = context(dialect_for(case.name));
                registry.register("in_mouse", "0", 0);
                register_input_device_cvars(&mut registry);
                obs.push(("dump".to_string(), dump(&registry)));
            }
            _ => {}
        }
        obs
    }

    #[test]
    fn device_settings_goldens() {
        for &case in device_goldens::DEVICE_CASES {
            let expected: Vec<(String, String)> = case
                .obs
                .iter()
                .map(|obs| (obs.key.to_string(), obs.value.to_string()))
                .collect();
            assert_eq!(run_case(case), expected, "device case {}", case.name);
        }
    }
}
