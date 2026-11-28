// SPDX-License-Identifier: GPL-2.0-or-later
//! View settings.
//! Port of `src/app/bootstrap/view-settings.ts` and the settings
//! registration in `src/app/bootstrap/shared-setting-cvars.ts`.

use std::cell::RefCell;
use std::rc::Rc;

use quake_contracts::common::CommandDialect;
use quake_core::cvars::{
    register_audio_output_cvars, CvarAlias, CvarDocumentation, CvarFlag, CvarRegistry,
    CvarValueBinding,
};
use quake_core::device_settings::register_input_device_cvars;
use quake_core::settings_store::{audio_output_format, AudioOutputFormat};
use quake_core::user_command::default_view_input_tuning;

use crate::music_settings::valid_menu_track;
use crate::render_settings::register_render_settings;

/// `validateFieldOfView`: between 60 and 160 degrees.
pub fn validate_field_of_view(text: &str) -> Option<String> {
    let trimmed = text;
    let numeric = trimmed
        .chars()
        .all(|ch| ch.is_ascii_digit() || ch == '.' || ch == '+' || ch == '-')
        && !trimmed.is_empty();
    if !numeric {
        return Some("Field of view must be between 60 and 160 degrees".to_string());
    }
    match text.parse::<f64>() {
        Ok(value) if value.is_finite() && (60.0..=160.0).contains(&value) => None,
        Ok(_) => Some("Field of view must be between 60 and 160 degrees".to_string()),
        Err(_) => Some("Field of view must be between 60 and 160 degrees".to_string()),
    }
}

/// `cl_run` validator.
pub fn validate_run(value: &str) -> Option<String> {
    if value == "0" || value == "1" {
        None
    } else {
        Some("Always run must be 0 or 1".to_string())
    }
}

/// `cl_run` value binding (TS inline `validate` in `bindRunCvar`).
struct RunCvarBinding;

impl CvarValueBinding for RunCvarBinding {
    fn validate(&self, value: &str) -> Option<String> {
        validate_run(value)
    }

    fn changed(&mut self, _value: &str) {}
}

/// `"0"` or `"1"` binding shared by `s_geometryAcoustics` and
/// `music_shuffle` (TS inline `validate` in both files).
struct FlagBinding;

impl CvarValueBinding for FlagBinding {
    fn validate(&self, value: &str) -> Option<String> {
        if value == "0" || value == "1" {
            None
        } else {
            Some("Use 0 or 1".to_string())
        }
    }

    fn changed(&mut self, _value: &str) {}
}

/// Finite-number binding (`volume`, `bgmvolume` in TS).
struct FiniteNumberBinding;

impl CvarValueBinding for FiniteNumberBinding {
    fn validate(&self, value: &str) -> Option<String> {
        if !value.trim().is_empty()
            && value
                .trim()
                .parse::<f64>()
                .is_ok_and(|number| number.is_finite())
        {
            None
        } else {
            Some("Expected a finite number".to_string())
        }
    }

    fn changed(&mut self, _value: &str) {}
}

/// `r_gamma` binding: finite, then 0.5 through 3 (TS inline `validate`).
struct GammaBinding;

impl CvarValueBinding for GammaBinding {
    fn validate(&self, value: &str) -> Option<String> {
        let numeric = value
            .trim()
            .parse::<f64>()
            .ok()
            .filter(|number| value.trim() != "" && number.is_finite());
        match numeric {
            None => Some("Expected a finite number".to_string()),
            Some(number) if (0.5..=3.0).contains(&number) => None,
            Some(_) => Some("Brightness must be between 0.5 and 3".to_string()),
        }
    }

    fn changed(&mut self, _value: &str) {}
}

/// `music_menu_track` binding (TS `registerMusicSettings`).
struct MenuTrackBinding;

impl CvarValueBinding for MenuTrackBinding {
    fn validate(&self, value: &str) -> Option<String> {
        if valid_menu_track(value) {
            None
        } else {
            Some("Use auto, 0, a track number 1..255, or a mounted OGG/WAV music path".to_string())
        }
    }

    fn changed(&mut self, _value: &str) {}
}

/// `registerRunCvar`: declares `cl_run` with the movement dialect's
/// `alwaysRun` default, archiving it without replacing an existing
/// canonical value outside Q1.
pub fn register_run_cvar(
    cvars: &mut CvarRegistry,
    movement_dialect: CommandDialect,
) -> Result<(), String> {
    let default_value = if default_view_input_tuning(movement_dialect).always_run {
        "1"
    } else {
        "0"
    };
    let stored = cvars.find("cl_run").is_some();
    let is_q1 = matches!(
        cvars.dialect,
        CommandDialect::Q1Netquake | CommandDialect::Q1Quakeworld
    );
    if !stored || !is_q1 || cvars.is_console_created("cl_run") {
        cvars.register("cl_run", default_value, CvarFlag::Archive.as_u32());
    } else {
        cvars.add_flags("cl_run", CvarFlag::Archive.as_u32());
    }
    cvars.document(
        "cl_run",
        CvarDocumentation {
            summary: "Always run for this player; the speed key reverses run and walk. Uses the Always run menu preference.".to_string(),
            usage: "cl_run [0|1]".to_string(),
            examples: vec!["cl_run 1".to_string(), "set cl_run 0".to_string()],
            allowed_values: Some(vec!["0".to_string(), "1".to_string()]),
        },
    )?;
    Ok(())
}

/// `bindAlwaysRun` read: whether `cl_run` currently requests running.
pub fn run_cvar_read(cvars: &CvarRegistry) -> bool {
    cvars.variable_value("cl_run") != 0.0
}

/// `bindAlwaysRun` write: store the run preference in `cl_run`.
pub fn run_cvar_write(cvars: &mut CvarRegistry, value: bool) {
    cvars.set("cl_run", if value { "1" } else { "0" });
}

/// `bindRunCvar`: registers `cl_run`, performs the fresh/invalid
/// initialization from `always_run`, validates the value, and binds it.
/// Returns the unbind closure (`bindValue`). The caller passes the
/// builder's dialect and `always_run` preference because the Rust
/// `InputCommandBuilder` exposes neither; sync the builder tuning from
/// [`run_cvar_read`] / [`run_cvar_write`] (its `bind_always_run` half).
pub fn bind_run_cvar(
    cvars: &mut CvarRegistry,
    movement_dialect: CommandDialect,
    always_run: bool,
) -> Result<Box<dyn Fn(&mut CvarRegistry)>, String> {
    let stored = cvars.find("cl_run").is_some();
    register_run_cvar(cvars, movement_dialect)?;
    let default = if always_run { "1" } else { "0" };
    if !stored {
        cvars.set("cl_run", default);
    }
    if validate_run(&cvars.variable_string("cl_run")).is_some() {
        cvars.set_with_force("cl_run", default, true);
    }
    cvars.bind_value("cl_run", Rc::new(RefCell::new(RunCvarBinding)))
}

/// `registerMusicSettings` in `playlist-settings.ts`: the two music
/// cvars plus the `ogg_*` identity aliases.
fn register_music_settings(cvars: &mut CvarRegistry) -> Result<(), String> {
    cvars.register("music_shuffle", "0", CvarFlag::Archive.as_u32());
    cvars.register("music_menu_track", "auto", CvarFlag::Archive.as_u32());
    let _ = cvars.bind_value("music_shuffle", Rc::new(RefCell::new(FlagBinding)))?;
    let _ = cvars.bind_value("music_menu_track", Rc::new(RefCell::new(MenuTrackBinding)))?;
    let shuffle = CvarDocumentation {
        summary: "Shuffle mounted Quake II gameplay music at track end. Menu music remains fixed."
            .to_string(),
        usage: "music_shuffle <0|1>".to_string(),
        examples: vec!["music_shuffle 1".to_string()],
        allowed_values: None,
    };
    let menu = CvarDocumentation {
        summary: "Menu music: auto uses Anthology's title/family fallback; 0 disables; numbers and paths select an explicit mounted track. Auto is an Anthology extension.".to_string(),
        usage: "music_menu_track <auto|0|1..255|path>".to_string(),
        examples: vec![
            "music_menu_track auto".to_string(),
            "music_menu_track 77".to_string(),
            "music_menu_track 0".to_string(),
        ],
        allowed_values: None,
    };
    cvars.document("music_shuffle", shuffle.clone())?;
    cvars.document("music_menu_track", menu.clone())?;
    cvars.register_alias(CvarAlias::identity(
        "ogg_shuffle",
        "music_shuffle",
        Some(shuffle),
    ))?;
    cvars.register_alias(CvarAlias::identity(
        "ogg_menu_track",
        "music_menu_track",
        Some(menu),
    ))?;
    Ok(())
}

/// `registerSharedClientSettings`: every world dialect's shared
/// aliases exist before source configuration executes. `r_gamma` must
/// be registered first (its owner provides the canonical cvar).
pub fn register_shared_client_settings(
    cvars: &mut CvarRegistry,
    output_format: AudioOutputFormat,
) -> Result<(), String> {
    register_render_settings(cvars)?;
    register_input_device_cvars(cvars);
    register_audio_output_cvars(cvars, output_format)?;
    register_music_settings(cvars)?;
    cvars.register("s_geometryAcoustics", "0", CvarFlag::Archive.as_u32());
    let _ = cvars.bind_value("s_geometryAcoustics", Rc::new(RefCell::new(FlagBinding)))?;
    cvars.document(
        "s_geometryAcoustics",
        CvarDocumentation {
            summary: "Enable shared geometry sound obstruction. Off preserves native attenuation; this is a functional A3D replacement, not native numerical emulation.".to_string(),
            usage: "s_geometryAcoustics <0|1>".to_string(),
            examples: vec![
                "s_geometryAcoustics 1".to_string(),
                "s_geometryAcoustics 0".to_string(),
            ],
            allowed_values: Some(vec!["0".to_string(), "1".to_string()]),
        },
    )?;
    cvars.register("r_saveFontData", "0", CvarFlag::None.as_u32());
    cvars.document(
        "r_saveFontData",
        CvarDocumentation {
            summary:
                "Export generated Q3 font atlases and DAT records to this content's user directory."
                    .to_string(),
            usage: "r_saveFontData <0|1>".to_string(),
            examples: vec!["r_saveFontData 1".to_string()],
            allowed_values: None,
        },
    )?;
    let volume = if cvars.dialect == CommandDialect::Q3 {
        "0.8"
    } else {
        "0.7"
    };
    let bgmvolume = if cvars.dialect == CommandDialect::Q3 {
        "0.25"
    } else {
        "1"
    };
    cvars.register("volume", volume, CvarFlag::Archive.as_u32());
    cvars.register("bgmvolume", bgmvolume, CvarFlag::Archive.as_u32());
    for name in ["volume", "bgmvolume"] {
        let _ = cvars.bind_value(name, Rc::new(RefCell::new(FiniteNumberBinding)))?;
    }
    let _ = cvars.bind_value("r_gamma", Rc::new(RefCell::new(GammaBinding)))?;
    cvars.document(
        "volume",
        CvarDocumentation {
            summary: "Effects volume shared with the audio menu. Output clamps to 0 through 1."
                .to_string(),
            usage: "volume <0..1>".to_string(),
            examples: vec!["volume 0.7".to_string(), "volume 0".to_string()],
            allowed_values: None,
        },
    )?;
    cvars.document(
        "bgmvolume",
        CvarDocumentation {
            summary: "Music volume shared with the audio menu. Output clamps to 0 through 1."
                .to_string(),
            usage: "bgmvolume <0..1>".to_string(),
            examples: vec!["bgmvolume 0.5".to_string(), "bgmvolume 0".to_string()],
            allowed_values: None,
        },
    )?;
    Ok(())
}

/// `applyAudioOutputSettings`: selects the cvar-described output
/// format when it differs from the live `current` format. Returns
/// `true` when a selection was applied.
pub fn apply_audio_output_settings(
    cvars: &CvarRegistry,
    current: AudioOutputFormat,
    select: &mut dyn FnMut(AudioOutputFormat),
) -> Result<bool, String> {
    let (sample_rate, sample_bits, channels) = cvars.read_audio_output_cvars()?;
    let desired = audio_output_format(sample_rate, channels, sample_bits)?;
    if desired.sample_rate != current.sample_rate
        || desired.sample_bits != current.sample_bits
        || desired.channels != current.channels
    {
        select(desired);
        Ok(true)
    } else {
        Ok(false)
    }
}
