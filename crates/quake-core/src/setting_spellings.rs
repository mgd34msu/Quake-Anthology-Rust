// SPDX-License-Identifier: GPL-2.0-or-later
//! Setting spelling resolution.
//! Pure core of `src/settings/setting-spellings.ts`
//! (`settingFor`, `toCanonical`, `spellingIn`, `fileCvars`)
//! over `setting_declarations::ENGINE_SETTINGS`.
//!
//! Format writing prefers the canonical name; companion cvars
//! (`r_mode = -1` for quake3 video) are emitted alongside.

use crate::setting_declarations::{
    finite_number, gamma_read, gamma_write, q2_mode_read, q2_mode_write, EngineSetting,
    LayerFormat, ENGINE_SETTINGS,
};
use std::collections::HashMap;

/// A setting spelling match: canonical setting plus spelling name.
#[derive(Clone, Copy, Debug)]
pub struct SpellingMatch<'a> {
    pub setting: &'a EngineSetting,
    pub spelling: Option<&'a str>,
    pub conversion: crate::setting_declarations::SpellingConversion,
}

/// `settingFor`: canonical or any spelling name, case-insensitive.
pub fn setting_for<'a>(name: &str) -> Option<SpellingMatch<'a>> {
    let lower = name.to_lowercase();
    for setting in ENGINE_SETTINGS {
        if setting.canonical.to_lowercase() == lower {
            return Some(SpellingMatch {
                setting,
                spelling: None,
                conversion: crate::setting_declarations::SpellingConversion::Identity,
            });
        }
        for entry in setting.spellings {
            if entry.name.to_lowercase() == lower {
                return Some(SpellingMatch {
                    setting,
                    spelling: Some(entry.name),
                    conversion: entry.conversion,
                });
            }
        }
    }
    None
}

/// `toCanonical`: read a value in a spelling to the canonical value.
pub fn to_canonical(name: &str, value: &str) -> Option<(String, String)> {
    let found = setting_for(name)?;
    match found.conversion {
        crate::setting_declarations::SpellingConversion::Identity => {
            finite_number(value)?;
            Some((found.setting.canonical.to_string(), value.to_string()))
        }
        crate::setting_declarations::SpellingConversion::Gamma => {
            let number = value.trim().parse::<f64>().ok()?;
            Some((found.setting.canonical.to_string(), gamma_read(number).to_string()))
        }
        crate::setting_declarations::SpellingConversion::Q2Mode => {
            let number = value.trim().parse::<f64>().ok()?;
            let index = q2_mode_read(number as i32);
            Some((found.setting.canonical.to_string(), index.to_string()))
        }
    }
}

/// `spellingIn`: native spelling for a format, or `None`.
pub fn spelling_in<'a>(
    format: LayerFormat,
    canonical: &str,
) -> Option<(&'a str, crate::setting_declarations::SpellingConversion)> {
    let setting = ENGINE_SETTINGS.iter().find(|s| s.canonical == canonical)?;
    // Canonical format: canonical name, identity.
    let is_canonical_format = setting.formats.contains(&format);
    if is_canonical_format && setting.spellings.iter().all(|s| s.name != canonical) {
        // `found.spelling !== null` means a spelling entry claimed the name.
        if !ENGINE_SETTINGS.iter().any(|s| {
            s.spellings.iter().any(|e| e.name.to_lowercase() == canonical.to_lowercase())
        }) {
            return Some((setting.canonical, crate::setting_declarations::SpellingConversion::Identity));
        }
    }
    if setting.formats.contains(&format) {
        return Some((setting.canonical, crate::setting_declarations::SpellingConversion::Identity));
    }
    let used = setting.spellings.iter().find(|e| e.formats.contains(&format))?;
    Some((used.name, used.conversion))
}

/// Render a canonical value in a spelling (7 significant digits for
/// conversions, identity otherwise).
pub fn render_value(
    conversion: crate::setting_declarations::SpellingConversion,
    canonical_value: &str,
) -> String {
    match conversion {
        crate::setting_declarations::SpellingConversion::Identity => canonical_value.to_string(),
        crate::setting_declarations::SpellingConversion::Gamma => {
            let number = canonical_value.trim().parse::<f64>().unwrap_or(f64::NAN);
            if number.is_finite() {
                let converted = gamma_write(number).map(|v| v.to_string()).unwrap_or_else(|_| number.to_string());
                converted
            } else {
                canonical_value.to_string()
            }
        }
        crate::setting_declarations::SpellingConversion::Q2Mode => {
            let number = canonical_value.trim().parse::<f64>().unwrap_or(f64::NAN);
            if number.is_finite() {
                q2_mode_write(number as i32).map(|v| v.to_string()).unwrap_or_else(|_| canonical_value.to_string())
            } else {
                canonical_value.to_string()
            }
        }
    }
}

/// `fileCvars`: native file entries for the canonical values given.
pub fn file_cvars(
    format: LayerFormat,
    canonical: &HashMap<String, String>,
) -> HashMap<String, (String, String)> {
    let mut out = HashMap::new();
    for setting in ENGINE_SETTINGS {
        let value = match canonical.get(setting.canonical) {
            Some(v) => v,
            None => continue,
        };
        let (name, conversion) = match spelling_in(format, setting.canonical) {
            Some(found) => found,
            None => continue,
        };
        out.insert(
            name.to_lowercase(),
            (name.to_string(), render_value(conversion, value)),
        );
        if setting.canonical == "r_customwidth" && format == LayerFormat::Quake3 {
            out.insert("r_mode".to_string(), ("r_mode".to_string(), "-1".to_string()));
        }
    }
    out
}

#[cfg(test)]
mod setting_spellings_tests {
    use super::*;

    #[test]
    fn lookup() {
        assert!(setting_for("volume").is_some());
        assert!(setting_for("S_VOLUME").is_some());
        assert_eq!(setting_for("gamma").map(|m| m.setting.canonical), Some("r_gamma"));
        assert!(setting_for("nope").is_none());
        let (canonical, value) = to_canonical("volume", "0.7").unwrap();
        assert_eq!((canonical.as_str(), value.as_str()), ("volume", "0.7"));
        assert!(to_canonical("volume", "abc").is_none());
        let (canonical, value) = to_canonical("gamma", "0.5").unwrap();
        assert_eq!(canonical, "r_gamma");
        assert_eq!(value, "2");
    }

    #[test]
    fn native_spellings() {
        assert_eq!(spelling_in(LayerFormat::Quake3, "fov").map(|(n, _)| n), Some("cg_fov"));
        assert_eq!(spelling_in(LayerFormat::Quake, "fov").map(|(n, _)| n), Some("fov"));
        assert_eq!(spelling_in(LayerFormat::Quake3, "r_customwidth").map(|(n, _)| n), Some("r_customwidth"));
        assert!(spelling_in(LayerFormat::Quake2, "r_gamma").is_some());
        let mut canonical = HashMap::new();
        canonical.insert("r_customwidth".to_string(), "1280".to_string());
        canonical.insert("volume".to_string(), "0.7".to_string());
        let file = file_cvars(LayerFormat::Quake3, &canonical);
        assert_eq!(file.get("r_customwidth").map(|v| v.1.as_str()), Some("1280"));
        assert_eq!(file.get("r_mode").map(|v| v.1.as_str()), Some("-1"));
        assert_eq!(file.get("s_volume").map(|v| v.1.as_str()), Some("0.7"));
    }
}
