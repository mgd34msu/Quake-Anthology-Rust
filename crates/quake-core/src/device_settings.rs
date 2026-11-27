// SPDX-License-Identifier: GPL-2.0-or-later
//! Input device cvar defaults and registration (MIDI + joystick).
//! Port of `src/input/device-settings.ts`.

use quake_contracts::common::CommandDialect;

use crate::cvars::{CvarFlag, CvarRegistry, Q2CvarFlag};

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
