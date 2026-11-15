// SPDX-License-Identifier: GPL-2.0-or-later
//! Engine setting declarations.
//! Pure core of `src/core/cvars/setting-declarations.ts`:
//! `ENGINE_SETTINGS`, `finiteNumber`, and the gamma / gl_mode
//! conversions. Alias registration against a live registry stays
//! host-side (see `register_aliases` decision below).

/// Layer formats.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LayerFormat {
    Quake,
    Quake2,
    Quake3,
    KexQuake,
    KexQuake2,
}

/// Registry owner: shared client settings or per-seat input settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingRegistry {
    Shared,
    Input,
}

/// Spelling conversion: identity, gamma (1/v), or Q2 mode table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpellingConversion {
    Identity,
    Gamma,
    Q2Mode,
}

/// One spelling of a setting.
#[derive(Clone, Copy, Debug)]
pub struct SettingSpelling {
    pub name: &'static str,
    pub formats: &'static [LayerFormat],
    pub conversion: SpellingConversion,
    pub example: &'static str,
}

/// One engine setting.
#[derive(Clone, Copy, Debug)]
pub struct EngineSetting {
    pub canonical: &'static str,
    pub registry: SettingRegistry,
    pub formats: &'static [LayerFormat],
    pub spellings: &'static [SettingSpelling],
}

/// Trimmed finite number, or `None` (`finiteNumber`).
pub fn finite_number(value: &str) -> Option<f64> {
    let value = value.trim();
    if value.is_empty() {
        return None;
    }
    value.parse::<f64>().ok().filter(|v| v.is_finite())
}

/// Gamma read: `r_gamma = 1 / gamma`.
pub fn gamma_read(gamma: f64) -> f64 {
    1.0 / gamma
}

/// Gamma write: valid gamma range is 1/3..=2.
pub fn gamma_write(gamma: f64) -> Result<f64, &'static str> {
    if !gamma.is_finite() || gamma < 1.0 / 3.0 || gamma > 2.0 {
        Err("Gamma must be between 1/3 and 2")
    } else {
        Ok(1.0 / gamma)
    }
}

/// Quake II mode width table (heights follow at 3:4).
pub const Q2_MODE_WIDTHS: [i32; 11] = [320, 400, 512, 640, 800, 960, 1024, 1152, 1280, 1600, 2048];

/// Mode read: width to table index, -1 outside the table.
pub fn q2_mode_read(width: i32) -> i32 {
    Q2_MODE_WIDTHS.iter().position(|&w| w == width).map(|i| i as i32).unwrap_or(-1)
}

/// Mode write: index (0..=10) to width.
pub fn q2_mode_write(index: i32) -> Result<i32, &'static str> {
    if !(0..=10).contains(&index) {
        Err("gl_mode must name a mode from 0 to 10")
    } else {
        Ok(Q2_MODE_WIDTHS[index as usize])
    }
}

const fn sp(
    name: &'static str,
    formats: &'static [LayerFormat],
    conversion: SpellingConversion,
    example: &'static str,
) -> SettingSpelling {
    SettingSpelling {
        name,
        formats,
        conversion,
        example,
    }
}

use LayerFormat::{KexQuake, KexQuake2, Quake, Quake2, Quake3};

pub const ENGINE_SETTINGS: &[EngineSetting] = &[
    EngineSetting {
        canonical: "volume",
        registry: SettingRegistry::Shared,
        formats: &[Quake],
        spellings: &[
            sp("s_volume", &[Quake2, Quake3], SpellingConversion::Identity, "s_volume 0.7"),
            sp("snd_volume", &[KexQuake, KexQuake2], SpellingConversion::Identity, "snd_volume 0.7"),
        ],
    },
    EngineSetting {
        canonical: "bgmvolume",
        registry: SettingRegistry::Shared,
        formats: &[Quake],
        spellings: &[
            sp("s_musicvolume", &[Quake3], SpellingConversion::Identity, "s_musicvolume 0.5"),
            sp("ogg_volume", &[], SpellingConversion::Identity, "ogg_volume 0.5"),
            sp("snd_musicvolume", &[KexQuake], SpellingConversion::Identity, "snd_musicvolume 0.5"),
            sp("s_bgvolume", &[KexQuake2], SpellingConversion::Identity, "s_bgvolume 0.5"),
        ],
    },
    EngineSetting {
        canonical: "r_gamma",
        registry: SettingRegistry::Shared,
        formats: &[Quake3],
        spellings: &[
            sp("gamma", &[Quake, KexQuake], SpellingConversion::Gamma, "gamma 0.5"),
            sp("vid_gamma", &[Quake2], SpellingConversion::Gamma, "vid_gamma 0.5"),
        ],
    },
    EngineSetting {
        canonical: "fov",
        registry: SettingRegistry::Shared,
        formats: &[Quake, Quake2],
        spellings: &[
            sp("cg_fov", &[Quake3], SpellingConversion::Identity, "cg_fov 100"),
            sp("r_fov", &[KexQuake], SpellingConversion::Identity, "r_fov 100"),
            sp("fov_0", &[KexQuake2], SpellingConversion::Identity, "fov_0 100"),
        ],
    },
    EngineSetting {
        canonical: "r_fullscreen",
        registry: SettingRegistry::Shared,
        formats: &[Quake3],
        spellings: &[sp("vid_fullscreen", &[Quake2], SpellingConversion::Identity, "vid_fullscreen 1")],
    },
    EngineSetting {
        canonical: "r_customwidth",
        registry: SettingRegistry::Shared,
        formats: &[Quake3],
        spellings: &[
            sp("vid_config_x", &[Quake], SpellingConversion::Identity, "vid_config_x 1280"),
            sp("v_width", &[KexQuake, KexQuake2], SpellingConversion::Identity, "v_width 1280"),
            sp("gl_mode", &[Quake2], SpellingConversion::Q2Mode, "gl_mode 8"),
        ],
    },
    EngineSetting {
        canonical: "r_customheight",
        registry: SettingRegistry::Shared,
        formats: &[Quake3],
        spellings: &[
            sp("vid_config_y", &[Quake], SpellingConversion::Identity, "vid_config_y 720"),
            sp("v_height", &[KexQuake, KexQuake2], SpellingConversion::Identity, "v_height 720"),
        ],
    },
    EngineSetting {
        canonical: "sensitivity",
        registry: SettingRegistry::Input,
        formats: &[Quake, Quake2, Quake3],
        spellings: &[sp("cl_sensitivity", &[KexQuake], SpellingConversion::Identity, "cl_sensitivity 4.5")],
    },
    EngineSetting {
        canonical: "m_pitch",
        registry: SettingRegistry::Input,
        formats: &[Quake, Quake2, Quake3, KexQuake],
        spellings: &[],
    },
];

/// Alias registration decision (`registerSettingAliases`): spellings of
/// `registry` settings whose canonical exists and whose name is unused.
pub fn aliases_to_register<'a>(
    settings: &'a [EngineSetting],
    registry: SettingRegistry,
    existing: &[&str],
) -> Vec<(&'a str, &'a str)> {
    let mut out = Vec::new();
    for setting in settings {
        if setting.registry != registry {
            continue;
        }
        if !existing.contains(&setting.canonical) {
            continue;
        }
        for spelling in setting.spellings {
            if existing.contains(&spelling.name) {
                continue;
            }
            out.push((spelling.name, setting.canonical));
        }
    }
    out
}

#[cfg(test)]
mod setting_declarations_tests {
    use super::*;

    #[test]
    fn finite_and_gamma() {
        assert_eq!(finite_number(" 1.5 "), Some(1.5));
        assert_eq!(finite_number(""), None);
        assert_eq!(finite_number("abc"), None);
        assert_eq!(finite_number("inf"), None);
        assert_eq!(gamma_read(0.5), 2.0);
        assert_eq!(gamma_write(0.5), Ok(2.0));
        assert!(gamma_write(3.0).is_err());
        assert!(gamma_write(0.1).is_err());
    }

    #[test]
    fn q2_mode_table() {
        assert_eq!(Q2_MODE_WIDTHS.len(), 11);
        assert_eq!(q2_mode_read(1280), 8);
        assert_eq!(q2_mode_read(999), -1);
        assert_eq!(q2_mode_write(8), Ok(1280));
        assert!(q2_mode_write(11).is_err());
        assert!(q2_mode_write(-1).is_err());
    }

    #[test]
    fn table_and_aliases() {
        assert_eq!(ENGINE_SETTINGS.len(), 9);
        let volume = ENGINE_SETTINGS.iter().find(|s| s.canonical == "volume").unwrap();
        assert_eq!(volume.spellings.len(), 2);
        let pitch = ENGINE_SETTINGS.iter().find(|s| s.canonical == "m_pitch").unwrap();
        assert!(pitch.spellings.is_empty());
        let aliases = aliases_to_register(ENGINE_SETTINGS, SettingRegistry::Shared, &["volume"]);
        assert_eq!(aliases, vec![("s_volume", "volume"), ("snd_volume", "volume")]);
        assert!(aliases_to_register(ENGINE_SETTINGS, SettingRegistry::Input, &[]).is_empty());
    }
}
