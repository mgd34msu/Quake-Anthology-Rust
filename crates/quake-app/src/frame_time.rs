// SPDX-License-Identifier: GPL-2.0-or-later
//! Frame-time scaling kernels.
//! Port of `frameTimeCvarNames` / `minimumFrameMilliseconds` /
//! `sourceFrameMilliseconds` in `app/bootstrap/frame-time.ts`.
//! The `CvarRegistry` variants (`registerFrameTimeCvars`,
//! `readFrameTimeControls`, `refreshFrameTimeCvars`) stay host-bound.

use quake_contracts::common::CommandDialect;
use quake_core::cvar_mirror::SharedCvarMirror;
use quake_core::cvars::{CvarFlag, CvarRegistry, Q2CvarFlag};

use crate::console_log::register_console_log_cvar;

/// `FrameTimeControls` in `app/bootstrap/frame-time.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FrameTimeControls {
    pub timescale: f64,
    pub fixedtime: f64,
    pub host_framerate: f64,
    pub camera_mode: f64,
}

/// `CvarRegistry` view needed by `readFrameTimeControls`.
pub trait FrameCvars {
    fn find(&self, name: &str) -> Option<f64>;
    fn dialect(&self) -> &str;
    fn variable_value(&self, name: &str) -> f64;
}

/// `readFrameTimeControls` in `app/bootstrap/frame-time.ts`.
pub fn read_frame_time_controls(cvars: &dyn FrameCvars) -> FrameTimeControls {
    FrameTimeControls {
        timescale: cvars.find("timescale").unwrap_or(1.0),
        fixedtime: if cvars.dialect() == "q3" {
            cvars.find("fixedtime").unwrap_or(0.0)
        } else {
            cvars.variable_value("fixedtime")
        },
        host_framerate: cvars.variable_value("host_framerate"),
        camera_mode: cvars.find("com_cameraMode").unwrap_or(0.0),
    }
}

/// `frameTimeCvarNames` in `app/bootstrap/frame-time.ts`.
pub fn frame_time_cvar_names(dialect: &str) -> Vec<&'static str> {
    if dialect.starts_with("q1") {
        vec!["timescale", "host_framerate"]
    } else if dialect.starts_with("q2") {
        vec!["timescale", "fixedtime"]
    } else {
        vec!["timescale", "fixedtime", "com_cameraMode"]
    }
}

/// `minimumFrameMilliseconds` in `app/bootstrap/frame-time.ts`:
/// Q1 hosts never run above 72 Hz, dedicated servers pace to
/// `sys_ticrate`.
pub fn minimum_frame_milliseconds(dialect: &str, ticrate: Option<f64>, dedicated: bool) -> f64 {
    if !dialect.starts_with("q1") {
        return 4.0;
    }
    let ticrate = ticrate.unwrap_or(0.05);
    if dedicated && ticrate.is_finite() && ticrate > 0.0 {
        ticrate * 1000.0
    } else {
        1000.0 / 72.0
    }
}

/// `sourceFrameMilliseconds` in `app/bootstrap/frame-time.ts`:
/// transform sim/client frame deltas; socket timestamps stay wall time.
pub fn source_frame_milliseconds(
    dialect: &str,
    raw_milliseconds: f64,
    controls: &FrameTimeControls,
    dedicated: bool,
    local_server: bool,
) -> Result<f64, String> {
    if !raw_milliseconds.is_finite() || raw_milliseconds < 0.0 {
        return Err("Frame milliseconds must be finite and nonnegative".to_owned());
    }
    for value in [
        controls.timescale,
        controls.fixedtime,
        controls.host_framerate,
        controls.camera_mode,
    ] {
        if !value.is_finite() {
            return Err("Frame time controls must be finite".to_owned());
        }
    }
    if dialect == "q1-netquake" || dialect == "q1-quakeworld" {
        if controls.host_framerate > 0.0 {
            return Ok(controls.host_framerate * 1000.0);
        }
        let scaled = if controls.timescale == 0.0 {
            raw_milliseconds
        } else {
            raw_milliseconds * controls.timescale
        };
        return Ok(scaled.clamp(1.0, 100.0));
    }
    if dialect == "q2-classic" || dialect == "q2-rerelease" {
        if controls.fixedtime != 0.0 {
            return Ok(controls.fixedtime);
        }
        let scaled = if controls.timescale == 0.0 {
            raw_milliseconds
        } else {
            (raw_milliseconds * controls.timescale).max(1.0)
        };
        // sv_main.c never lets the server fall more than one tic behind.
        return Ok(scaled.min(if dedicated || !local_server { 5000.0 } else { 200.0 }));
    }
    let mut milliseconds = raw_milliseconds.trunc();
    let scale = controls.timescale as f32;
    let fixedtime = controls.fixedtime.trunc();
    let camera_mode = controls.camera_mode.trunc();
    if fixedtime != 0.0 {
        milliseconds = fixedtime;
    } else if scale != 0.0 || camera_mode != 0.0 {
        let product = ((milliseconds as f32) * scale) as f32;
        // timescale is a console cvar; a value that overflows the
        // source int cast just stops the clock for this frame.
        milliseconds = if !product.is_finite() || product < -2147483648.0 || product >= 2147483648.0 {
            0.0
        } else {
            (product as i32) as f64
        };
    }
    if milliseconds < 1.0 && scale != 0.0 {
        milliseconds = 1.0;
    }
    Ok(milliseconds.min(if dedicated || !local_server { 5000.0 } else { 200.0 }))
}

/// `frameTimeCvarNames` over a dialect enum (TS `dialect.startsWith`).
pub fn frame_time_cvar_names_for_dialect(dialect: CommandDialect) -> Vec<&'static str> {
    match dialect {
        CommandDialect::Q1Netquake | CommandDialect::Q1Quakeworld => {
            vec!["timescale", "host_framerate"]
        }
        CommandDialect::Q2Classic | CommandDialect::Q2Rerelease => vec!["timescale", "fixedtime"],
        CommandDialect::Q3 => vec!["timescale", "fixedtime", "com_cameraMode"],
    }
}

/// `registerFrameTimeCvars` in `app/bootstrap/frame-time.ts`.
/// Q1 only registers names missing from the registry; other dialects
/// register (reset) them.
pub fn register_frame_time_cvars(cvars: &mut CvarRegistry) {
    let q1 = matches!(
        cvars.dialect,
        CommandDialect::Q1Netquake | CommandDialect::Q1Quakeworld
    );
    let q2 = matches!(
        cvars.dialect,
        CommandDialect::Q2Classic | CommandDialect::Q2Rerelease
    );
    let register = |cvars: &mut CvarRegistry, name: &str, value: &str, flags: u32| {
        if !q1 || cvars.get(name).is_none() {
            cvars.register(name, value, flags);
        }
    };
    let timescale_flags = if q1 {
        0
    } else if q2 {
        Q2CvarFlag::Cheat as u32
    } else {
        CvarFlag::Cheat.as_u32() | CvarFlag::SystemInfo.as_u32()
    };
    register(cvars, "timescale", "1", timescale_flags);
    if q1 {
        register(cvars, "host_framerate", "0", 0);
        register(cvars, "sys_ticrate", "0.05", 0);
    } else {
        let fixed_flags = if q2 {
            Q2CvarFlag::Cheat as u32
        } else {
            CvarFlag::Cheat.as_u32()
        };
        register(cvars, "fixedtime", "0", fixed_flags);
        if !q2 {
            register(cvars, "com_cameraMode", "0", CvarFlag::Cheat.as_u32());
        }
    }
    register_console_log_cvar(cvars);
}

/// `refreshFrameTimeCvars` in `app/bootstrap/frame-time.ts`: copies
/// each present owner value into the mirror (forced).
pub fn refresh_frame_time_cvars(owner: &CvarRegistry, mirror: &mut CvarRegistry) {
    for name in frame_time_cvar_names_for_dialect(owner.dialect) {
        if let Some(value) = owner.get(name) {
            mirror.set_with_force(name, &value.value, true);
        }
    }
}

/// `FrameTimeCvarMirror` in `app/bootstrap/frame-time.ts`: cgame
/// accesses a seat registry while engine time remains owned by its
/// source world. Mirrors the dialect's frame-time cvars that the owner
/// declares; `refresh` copies current values into the mirror.
pub struct FrameTimeCvarMirror {
    names: Vec<String>,
    owner_ptr: usize,
    mirror_ptr: usize,
    closed: bool,
}

impl FrameTimeCvarMirror {
    /// Validates the owner/mirror pair like `SharedCvarMirror` and keeps
    /// the owner-declared frame-time names.
    pub fn new(owner: &CvarRegistry, mirror: &CvarRegistry) -> Result<Self, String> {
        let names: Vec<&str> = frame_time_cvar_names_for_dialect(owner.dialect)
            .into_iter()
            .filter(|name| owner.get(name).is_some())
            .collect();
        let owned: Vec<String> = names.iter().map(|name| name.to_string()).collect();
        let refs: Vec<&str> = names.clone();
        SharedCvarMirror::validate(owner, mirror, &refs)?;
        Ok(Self {
            names: owned,
            owner_ptr: owner as *const _ as usize,
            mirror_ptr: mirror as *const _ as usize,
            closed: false,
        })
    }

    /// Mirrored names.
    pub fn names(&self) -> &[String] {
        &self.names
    }

    /// `refresh`: copies the owner's current values into the mirror.
    pub fn refresh(&self, owner: &CvarRegistry, mirror: &mut CvarRegistry) -> Result<(), String> {
        if self.closed {
            return Err("Frame time cvar mirror is closed".to_string());
        }
        SharedCvarMirror::refresh(owner, mirror, &self.names);
        Ok(())
    }

    /// Closes the mirror; refreshes fail afterwards.
    pub fn close(&mut self) {
        self.closed = true;
    }

    /// Whether the mirror is closed.
    pub fn is_closed(&self) -> bool {
        self.closed
    }
}

/// `q3ServerPaused` in `app/bootstrap/frame-time.ts`.
/// `SV_CheckPaused` counts connected humans, including clients that
/// have not begun.
pub fn q3_server_paused(cvars: &mut CvarRegistry, requested: bool, connected_humans: usize) -> bool {
    if cvars.get("sv_paused").is_none() {
        cvars.register("sv_paused", "0", CvarFlag::ReadOnly.as_u32());
    }
    if !requested {
        return false;
    }
    let paused = connected_humans <= 1;
    cvars.set_with_force("sv_paused", if paused { "1" } else { "0" }, true);
    paused
}

#[cfg(test)]
mod tests {
    use super::*;

    fn controls() -> FrameTimeControls {
        FrameTimeControls {
            timescale: 1.0,
            fixedtime: 0.0,
            host_framerate: 0.0,
            camera_mode: 0.0,
        }
    }

    #[test]
    fn cvar_names_by_dialect() {
        assert_eq!(frame_time_cvar_names("q1-quakeworld"), vec!["timescale", "host_framerate"]);
        assert_eq!(frame_time_cvar_names("q2-classic"), vec!["timescale", "fixedtime"]);
        assert_eq!(frame_time_cvar_names("q3"), vec!["timescale", "fixedtime", "com_cameraMode"]);
    }

    #[test]
    fn min_frame() {
        assert_eq!(minimum_frame_milliseconds("q3", None, false), 4.0);
        assert_eq!(minimum_frame_milliseconds("q1-quakeworld", None, false), 1000.0 / 72.0);
        assert_eq!(minimum_frame_milliseconds("q1-quakeworld", Some(0.05), true), 50.0);
    }

    #[test]
    fn controls_read() {
        struct Stub;
        impl FrameCvars for Stub {
            fn find(&self, name: &str) -> Option<f64> {
                match name {
                    "timescale" => Some(1.5),
                    "com_cameraMode" => Some(3.0),
                    _ => None,
                }
            }
            fn dialect(&self) -> &str {
                "q1"
            }
            fn variable_value(&self, name: &str) -> f64 {
                match name {
                    "fixedtime" => 20.0,
                    "host_framerate" => 0.02,
                    _ => 0.0,
                }
            }
        }
        let read = read_frame_time_controls(&Stub);
        assert_eq!(read.timescale, 1.5);
        assert_eq!(read.fixedtime, 20.0);
        assert_eq!(read.host_framerate, 0.02);
        assert_eq!(read.camera_mode, 3.0);
    }

    #[test]
    fn scaling() {
        let host = FrameTimeControls {
            host_framerate: 0.02,
            ..controls()
        };
        assert_eq!(source_frame_milliseconds("q1-quakeworld", 16.0, &host, false, false).unwrap(), 20.0);
        let timeless = FrameTimeControls {
            timescale: 0.0,
            ..controls()
        };
        assert_eq!(source_frame_milliseconds("q1-quakeworld", 500.0, &timeless, false, false).unwrap(), 100.0);
        let fixed = FrameTimeControls {
            fixedtime: 20.0,
            ..controls()
        };
        assert_eq!(source_frame_milliseconds("q2-classic", 16.0, &fixed, false, true).unwrap(), 20.0);
        assert_eq!(source_frame_milliseconds("q2-classic", 2000.0, &controls(), false, true).unwrap(), 200.0);
        assert_eq!(source_frame_milliseconds("q2-classic", 2000.0, &controls(), true, false).unwrap(), 2000.0);
        assert!(source_frame_milliseconds("q3", -1.0, &controls(), false, false).is_err());
    }
}
