// SPDX-License-Identifier: GPL-2.0-or-later
//! Engine setting declarations.
//! Port of `src/core/cvars/setting-declarations.ts`.

/// Layer formats.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LayerFormat { Quake, Quake2, Quake3, KexQuake, KexQuake2 }

impl LayerFormat {
    pub fn as_str(&self) -> &'static str {
        match self { Self::Quake => "quake", Self::Quake2 => "quake2", Self::Quake3 => "quake3", Self::KexQuake => "kex-quake", Self::KexQuake2 => "kex-quake2" }
    }
}

/// Registry owner.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingRegistry { Shared, Input }

/// Spelling conversion: identity, gamma (1/v), or Q2 mode table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpellingConversion { Identity, Gamma, Q2Mode }

/// One spelling with documentation (`SettingSpelling` in TS).
#[derive(Clone, Copy, Debug)]
pub struct SettingSpelling {
    pub name: &'static str,
    pub formats: &'static [LayerFormat],
    pub conversion: SpellingConversion,
    pub summary: &'static str,
    pub usage: &'static str,
    pub example: &'static str,
}

/// Companion cvar fixed by a game.
#[derive(Clone, Copy, Debug)]
pub struct SettingCompanion { pub format: LayerFormat, pub name: &'static str, pub value: &'static str }

/// One engine setting (`EngineSetting` in TS).
#[derive(Clone, Copy, Debug)]
pub struct EngineSetting {
    pub canonical: &'static str,
    pub registry: SettingRegistry,
    pub formats: &'static [LayerFormat],
    pub spellings: &'static [SettingSpelling],
    pub companions: &'static [SettingCompanion],
}

/// Trimmed finite number, or `None` (`finiteNumber`).
pub fn finite_number(value: &str) -> Option<f64> {
    let value = value.trim();
    if value.is_empty() { return None; }
    value.parse::<f64>().ok().filter(|v| v.is_finite())
}

/// Gamma read: `r_gamma = 1 / gamma`.
pub fn gamma_read(gamma: f64) -> f64 { 1.0 / gamma }
pub fn gamma_read_str(value: &str) -> String { String::from(format!("{}", 1.0 / finite_number(value).unwrap_or(f64::INFINITY))) }
pub fn gamma_write_str(value: &str) -> Result<String, &'static str> {
    let gamma = finite_number(value).filter(|v| *v >= 1.0/3.0 && *v <= 2.0);
    match gamma { Some(g) => Ok(format!("{}", 1.0/g)), None => Err("Gamma must be between 1/3 and 2") }
}
pub fn gamma_write(gamma: f64) -> Result<f64, &'static str> {
    if !gamma.is_finite() || gamma < 1.0/3.0 || gamma > 2.0 { Err("Gamma must be between 1/3 and 2") } else { Ok(1.0/gamma) }
}

/// Q2 mode table.
pub const Q2_MODE_WIDTHS: [i32; 11] = [320, 400, 512, 640, 800, 960, 1024, 1152, 1280, 1600, 2048];
pub fn q2_mode_read(width: i32) -> i32 { Q2_MODE_WIDTHS.iter().position(|&w| w == width).map(|i| i as i32).unwrap_or(-1) }
pub fn q2_mode_read_str(value: &str) -> String { format!("{}", q2_mode_read(finite_number(value).map(|v| v as i32).unwrap_or(-999))) }
pub fn q2_mode_write(index: i32) -> Result<i32, &'static str> {
    if !(0..=10).contains(&index) { Err("gl_mode must name a mode from 0 to 10") } else { Ok(Q2_MODE_WIDTHS[index as usize]) }
}
pub fn q2_mode_write_str(value: &str) -> Result<String, &'static str> { q2_mode_write(finite_number(value).map(|v| v as i32).unwrap_or(-1)).map(|w| w.to_string()) }

/// Convert between canonical and spelling.
pub fn convert_spelling(conversion: SpellingConversion, value: &str) -> String {
    match conversion {
        SpellingConversion::Identity => value.to_string(),
        SpellingConversion::Gamma => String::from(format!("{}", 1.0 / finite_number(value).unwrap_or(f64::NAN))),
        SpellingConversion::Q2Mode => q2_mode_read_str(value),
    }
}
pub fn convert_spelling_reverse(conversion: SpellingConversion, value: &str) -> Result<String, &'static str> {
    match conversion { SpellingConversion::Identity => Ok(value.to_string()), SpellingConversion::Gamma => gamma_write_str(value), SpellingConversion::Q2Mode => q2_mode_write_str(value) }
}

const fn sp(name: &'static str, formats: &'static [LayerFormat], conversion: SpellingConversion, example: &'static str) -> SettingSpelling {
    // Generic summary/usage derived; overridden per-entry below for volume etc.
    SettingSpelling { name, formats, conversion, summary: "Another spelling of the canonical setting. Changes the same setting.", usage: name, example }
}

use LayerFormat::{KexQuake, KexQuake2, Quake, Quake2, Quake3};

pub const ENGINE_SETTINGS: &[EngineSetting] = &[
    EngineSetting {
        canonical: "volume", registry: SettingRegistry::Shared, formats: &[Quake],
        spellings: &[
            SettingSpelling { name: "s_volume", formats: &[Quake2, Quake3], conversion: SpellingConversion::Identity, summary: "Alias of volume. Changes the same effects gain and audio menu preference.", usage: "s_volume <0..1>", example: "s_volume 0.7" },
            sp("snd_volume", &[KexQuake, KexQuake2], SpellingConversion::Identity, "snd_volume 0.7"),
        ], companions: &[],
    },
    EngineSetting {
        canonical: "bgmvolume", registry: SettingRegistry::Shared, formats: &[Quake],
        spellings: &[
            SettingSpelling { name: "s_musicvolume", formats: &[Quake3], conversion: SpellingConversion::Identity, summary: "Alias of bgmvolume. Changes the same music gain and audio menu preference.", usage: "s_musicvolume <0..1>", example: "s_musicvolume 0.5" },
            SettingSpelling { name: "ogg_volume", formats: &[], conversion: SpellingConversion::Identity, summary: "Quake II music volume. Alias of bgmvolume and the shared music gain.", usage: "ogg_volume <0..1>", example: "ogg_volume 0.5" },
            sp("snd_musicvolume", &[KexQuake], SpellingConversion::Identity, "snd_musicvolume 0.5"),
            sp("s_bgvolume", &[KexQuake2], SpellingConversion::Identity, "s_bgvolume 0.5"),
        ], companions: &[],
    },
    EngineSetting {
        canonical: "r_gamma", registry: SettingRegistry::Shared, formats: &[Quake3],
        spellings: &[
            SettingSpelling { name: "gamma", formats: &[Quake, KexQuake], conversion: SpellingConversion::Gamma, summary: "Quake brightness convention: lower values brighten. Alias of r_gamma with gamma = 1 / r_gamma.", usage: "gamma <1/3..2>", example: "gamma 0.5" },
            SettingSpelling { name: "vid_gamma", formats: &[Quake2], conversion: SpellingConversion::Gamma, summary: "Quake II brightness convention: lower values brighten. Alias of r_gamma with vid_gamma = 1 / r_gamma.", usage: "vid_gamma <1/3..2>", example: "vid_gamma 0.5" },
        ], companions: &[],
    },
    EngineSetting {
        canonical: "fov", registry: SettingRegistry::Shared, formats: &[Quake, Quake2],
        spellings: &[
            sp("cg_fov", &[Quake3], SpellingConversion::Identity, "cg_fov 100"),
            sp("r_fov", &[KexQuake], SpellingConversion::Identity, "r_fov 100"),
            sp("fov_0", &[KexQuake2], SpellingConversion::Identity, "fov_0 100"),
        ], companions: &[],
    },
    EngineSetting {
        canonical: "r_fullscreen", registry: SettingRegistry::Shared, formats: &[Quake3],
        spellings: &[sp("vid_fullscreen", &[Quake2], SpellingConversion::Identity, "vid_fullscreen 1")], companions: &[],
    },
    EngineSetting {
        canonical: "r_customwidth", registry: SettingRegistry::Shared, formats: &[Quake3],
        spellings: &[
            sp("vid_config_x", &[Quake], SpellingConversion::Identity, "vid_config_x 1280"),
            sp("v_width", &[KexQuake, KexQuake2], SpellingConversion::Identity, "v_width 1280"),
            SettingSpelling { name: "gl_mode", formats: &[Quake2], conversion: SpellingConversion::Q2Mode, summary: "Quake II video mode index. Changes the custom width to the mode's width; -1 reads back for widths outside the table.", usage: "gl_mode <0..10>", example: "gl_mode 8" },
        ], companions: &[SettingCompanion { format: Quake3, name: "r_mode", value: "-1" }],
    },
    EngineSetting {
        canonical: "r_customheight", registry: SettingRegistry::Shared, formats: &[Quake3],
        spellings: &[
            sp("vid_config_y", &[Quake], SpellingConversion::Identity, "vid_config_y 720"),
            sp("v_height", &[KexQuake, KexQuake2], SpellingConversion::Identity, "v_height 720"),
        ], companions: &[],
    },
    EngineSetting {
        canonical: "sensitivity", registry: SettingRegistry::Input, formats: &[Quake, Quake2, Quake3],
        spellings: &[sp("cl_sensitivity", &[KexQuake], SpellingConversion::Identity, "cl_sensitivity 4.5")], companions: &[],
    },
    EngineSetting {
        canonical: "m_pitch", registry: SettingRegistry::Input, formats: &[Quake, Quake2, Quake3, KexQuake],
        spellings: &[], companions: &[],
    },
];

/// Alias registration decision (`registerSettingAliases`).
pub fn aliases_to_register<'a>(settings: &'a [EngineSetting], registry: SettingRegistry, existing: &[&str]) -> Vec<(&'a str, &'a str)> {
    let mut out = Vec::new();
    for setting in settings {
        if setting.registry != registry { continue; }
        if !existing.contains(&setting.canonical) { continue; }
        for spelling in setting.spellings { if existing.contains(&spelling.name) { continue; } out.push((spelling.name, setting.canonical)); }
    }
    out
}
pub fn companions_for(canonical: &str) -> &'static [SettingCompanion] {
    for s in ENGINE_SETTINGS { if s.canonical == canonical { return s.companions; } }
    &[]
}
pub fn spelling_for(canonical: &str, name: &str) -> Option<&'static SettingSpelling> {
    for s in ENGINE_SETTINGS { if s.canonical == canonical { for sp in s.spellings { if sp.name == name { return Some(sp); } } } }
    None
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
        assert!(gamma_write_str("0.5").is_ok());
        assert!(gamma_write_str("3").is_err());
    }

    #[test]
    fn q2_mode_table() {
        assert_eq!(Q2_MODE_WIDTHS.len(), 11);
        assert_eq!(q2_mode_read(1280), 8);
        assert_eq!(q2_mode_read(999), -1);
        assert_eq!(q2_mode_write(8), Ok(1280));
        assert!(q2_mode_write(11).is_err());
        assert!(q2_mode_write(-1).is_err());
        assert_eq!(q2_mode_read_str("1280"), "8");
        assert_eq!(convert_spelling_reverse(SpellingConversion::Q2Mode, "8"), Ok("1280".to_string()));
    }

    #[test]
    fn table_and_aliases() {
        assert_eq!(ENGINE_SETTINGS.len(), 9);
        let volume = ENGINE_SETTINGS.iter().find(|s| s.canonical == "volume").unwrap();
        assert_eq!(volume.spellings.len(), 2);
        assert!(volume.companions.is_empty());
        let pitch = ENGINE_SETTINGS.iter().find(|s| s.canonical == "m_pitch").unwrap();
        assert!(pitch.spellings.is_empty());
        let aliases = aliases_to_register(ENGINE_SETTINGS, SettingRegistry::Shared, &["volume"]);
        assert_eq!(aliases, vec![("s_volume", "volume"), ("snd_volume", "volume")]);
        assert!(aliases_to_register(ENGINE_SETTINGS, SettingRegistry::Input, &[]).is_empty());
        let width = ENGINE_SETTINGS.iter().find(|s| s.canonical == "r_customwidth").unwrap();
        assert_eq!(width.companions.len(), 1);
        assert_eq!(companions_for("r_customwidth")[0].name, "r_mode");
        assert!(spelling_for("r_gamma", "gamma").is_some());
        assert!(spelling_for("r_gamma", "unknown").is_none());
    }

    #[test]
    fn conversion_helpers() {
        assert_eq!(convert_spelling(SpellingConversion::Identity, "hi"), "hi");
        assert_eq!(convert_spelling(SpellingConversion::Gamma, "0.5"), "2");
        assert_eq!(convert_spelling(SpellingConversion::Q2Mode, "1280"), "8");
    }
}
