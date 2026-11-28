// SPDX-License-Identifier: GPL-2.0-or-later
//! The seat registry owns values; menus and profile restore use
//! `MouseInput.tuning`.
//! Port of `src/input/mouse-settings.ts` (cvar registration, `read`,
//! `write`). `document()` and `registerSettingAliases` need the
//! unported documentation/alias machinery in `core/cvars`.

use quake_contracts::common::CommandDialect;

use crate::cvars::{CvarFlag, CvarRegistry};
use crate::mouse::{MouseTuning, DEFAULT_MOUSE_TUNING};

const DECLARATIONS: &[(&str, f64)] = &[
    ("sensitivity", 3.0),
    ("cl_mouseAccel", 0.0),
    ("m_filter", 0.0),
    ("m_yaw", 0.022),
    ("m_pitch", 0.022),
    ("m_side", 0.8),
    ("m_forward", 1.0),
    ("lookspring", 0.0),
    ("lookstrafe", 0.0),
    ("freelook", 1.0),
];

pub struct MouseSettings;

impl MouseSettings {
    pub fn register(cvars: &mut CvarRegistry) {
        for (name, value) in [("v_centerspeed", "500"), ("v_centermove", "0.15")] {
            if cvars.get(name).is_none() || cvars.is_console_created(name) {
                cvars.register(name, value, CvarFlag::None.as_u32());
            }
        }
        let defaults = DEFAULT_MOUSE_TUNING;
        let declarations: [(&str, f64); 10] = [
            ("sensitivity", defaults.sensitivity),
            ("cl_mouseAccel", defaults.acceleration),
            ("m_filter", if defaults.filter { 1.0 } else { 0.0 }),
            ("m_yaw", defaults.yaw),
            ("m_pitch", defaults.pitch),
            ("m_side", defaults.side),
            ("m_forward", defaults.forward),
            ("lookspring", 0.0),
            ("lookstrafe", 0.0),
            ("freelook", if defaults.free_look { 1.0 } else { 0.0 }),
        ];
        for (name, value) in declarations {
            if cvars.get(name).is_none() || cvars.is_console_created(name) {
                cvars.register(name, &format_float(value), CvarFlag::Archive.as_u32());
            }
        }
        debug_assert_eq!(&declarations, DECLARATIONS);
    }

    pub fn read(cvars: &CvarRegistry) -> MouseTuning {
        let pitch = variable_value(cvars, "m_pitch");
        let filter = if cvars.dialect == CommandDialect::Q3 {
            cvars
                .get("m_filter")
                .map(|read| read.integer_value)
                .unwrap_or(0)
                != 0
        } else {
            variable_value(cvars, "m_filter") != 0.0
        };
        MouseTuning {
            sensitivity: variable_value(cvars, "sensitivity") as f64,
            acceleration: variable_value(cvars, "cl_mouseAccel") as f64,
            filter,
            yaw: variable_value(cvars, "m_yaw") as f64,
            pitch: pitch.abs() as f64,
            invert_pitch: pitch.is_sign_negative(),
            side: variable_value(cvars, "m_side") as f64,
            forward: variable_value(cvars, "m_forward") as f64,
            free_look: variable_value(cvars, "freelook") != 0.0,
            look_spring: variable_value(cvars, "lookspring") != 0.0,
            look_strafe: variable_value(cvars, "lookstrafe") != 0.0,
        }
    }

    pub fn write(cvars: &mut CvarRegistry, value: &MouseTuning) {
        let pitch = value.pitch * if value.invert_pitch { -1.0 } else { 1.0 };
        cvars.set("sensitivity", &format_float(value.sensitivity));
        cvars.set("cl_mouseAccel", &format_float(value.acceleration));
        cvars.set("m_filter", if value.filter { "1" } else { "0" });
        cvars.set("m_yaw", &zero_sign(value.yaw));
        cvars.set("m_pitch", &zero_sign(pitch));
        cvars.set("m_side", &format_float(value.side));
        cvars.set("m_forward", &format_float(value.forward));
        cvars.set("lookspring", if value.look_spring { "1" } else { "0" });
        cvars.set("lookstrafe", if value.look_strafe { "1" } else { "0" });
        cvars.set("freelook", if value.free_look { "1" } else { "0" });
    }
}

fn variable_value(cvars: &CvarRegistry, name: &str) -> f32 {
    cvars
        .get(name)
        .map(|read| read.numeric_value)
        .unwrap_or(0.0)
}

fn format_float(value: f64) -> String {
    if value == 0.0 {
        return "0".to_string();
    }
    format!("{value}")
}

fn zero_sign(value: f64) -> String {
    if value == 0.0 && value.is_sign_negative() {
        return "-0".to_string();
    }
    format_float(value)
}
