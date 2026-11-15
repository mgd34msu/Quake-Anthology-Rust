
// ---------------------------------------------------------------------------
// UI preferences
// ---------------------------------------------------------------------------
//
// Port of `defaultUiPreferences`/`readUiPreferences` (`ui/settings/accessibility.ts`):
// per-seat `ui_seat<N>_*` cvars with defaults and validation ranges.

/// UI preference values.
#[derive(Clone, Debug, PartialEq)]
pub struct UiPreferences {
    pub hud_scale: f64,
    pub text_scale: f64,
    pub menu_scale: f64,
    pub crosshair_size: f64,
    pub high_contrast: bool,
    pub reduced_flashes: bool,
    pub captions: bool,
    pub crosshair: bool,
    pub typeface: String,
    pub color_mode: String,
}

impl UiPreferences {
    pub fn defaults() -> Self {
        UiPreferences {
            hud_scale: 1.0,
            text_scale: 1.0,
            menu_scale: 1.0,
            crosshair_size: 8.0,
            high_contrast: false,
            reduced_flashes: false,
            captions: true,
            crosshair: true,
            typeface: "standard".to_string(),
            color_mode: "standard".to_string(),
        }
    }
}

/// Cvar name for a preference key on a seat (`ui_seat1_hudScale`).
pub fn ui_preference_name(seat: usize, key: &str) -> String {
    format!("ui_seat{}_{key}", seat + 1)
}

/// Scale validation range: `None` when the value is unacceptable.
pub fn ui_scale_range(key: &str) -> Option<(f64, f64)> {
    match key {
        "hudScale" => Some((0.5, 1.5)),
        "textScale" => Some((0.75, 2.0)),
        "menuScale" => Some((0.75, 1.0)),
        "crosshairSize" => Some((2.0, 32.0)),
        _ => None,
    }
}

/// Toggle keys.
pub fn ui_toggle_keys() -> &'static [&'static str] {
    &["highContrast", "reducedFlashes", "captions", "crosshair"]
}

/// Choice keys with their options.
pub fn ui_choice_options(key: &str) -> Option<&'static [&'static str]> {
    match key {
        "typeface" => Some(&["standard", "bold"]),
        "colorMode" => Some(&["standard", "blue-yellow", "monochrome"]),
        _ => None,
    }
}

/// `readUiPreferences`: read per-seat cvars with defaults via lookup.
pub fn read_ui_preferences(seat: usize, lookup: impl Fn(&str) -> Option<String>) -> UiPreferences {
    let defaults = UiPreferences::defaults();
    let read = |key: &str| -> String {
        let fallback = match key {
            "hudScale" => defaults.hud_scale.to_string(),
            "textScale" => defaults.text_scale.to_string(),
            "menuScale" => defaults.menu_scale.to_string(),
            "crosshairSize" => defaults.crosshair_size.to_string(),
            "highContrast" => "0".to_string(),
            "reducedFlashes" => "0".to_string(),
            "captions" => "1".to_string(),
            "crosshair" => "1".to_string(),
            "typeface" => defaults.typeface.clone(),
            _ => defaults.color_mode.clone(),
        };
        lookup(&ui_preference_name(seat, key)).unwrap_or(fallback)
    };
    UiPreferences {
        hud_scale: read("hudScale").parse().unwrap_or(1.0),
        text_scale: read("textScale").parse().unwrap_or(1.0),
        menu_scale: read("menuScale").parse().unwrap_or(1.0),
        crosshair_size: read("crosshairSize").parse().unwrap_or(8.0),
        high_contrast: read("highContrast") == "1",
        reduced_flashes: read("reducedFlashes") == "1",
        captions: read("captions") == "1",
        crosshair: read("crosshair") == "1",
        typeface: if read("typeface") == "bold" { "bold".into() } else { "standard".into() },
        color_mode: {
            let mode = read("colorMode");
            if mode == "blue-yellow" || mode == "monochrome" { mode } else { "standard".into() }
        },
    }
}

#[cfg(test)]
mod tests_uip {
    use super::*;

    #[test]
    fn names_and_ranges() {
        assert_eq!(ui_preference_name(0, "hudScale"), "ui_seat1_hudScale");
        assert_eq!(ui_preference_name(3, "colorMode"), "ui_seat4_colorMode");
        assert_eq!(ui_scale_range("hudScale"), Some((0.5, 1.5)));
        assert_eq!(ui_scale_range("highContrast"), None);
        assert_eq!(ui_choice_options("colorMode"), Some(["standard", "blue-yellow", "monochrome"].as_slice()));
        assert_eq!(ui_toggle_keys().len(), 4);
    }

    #[test]
    fn defaults_read() {
        let prefs = read_ui_preferences(0, |_| None);
        assert_eq!(prefs.hud_scale, 1.0);
        assert_eq!(prefs.crosshair_size, 8.0);
        assert!(prefs.captions);
        assert!(!prefs.high_contrast);
        assert_eq!(prefs.typeface, "standard");
        assert_eq!(prefs.color_mode, "standard");
    }

    #[test]
    fn lookup_read() {
        let prefs = read_ui_preferences(1, |name| match name {
            "ui_seat2_hudScale" => Some("1.5".into()),
            "ui_seat2_typeface" => Some("bold".into()),
            "ui_seat2_colorMode" => Some("monochrome".into()),
            "ui_seat2_highContrast" => Some("1".into()),
            _ => None,
        });
        assert_eq!(prefs.hud_scale, 1.5);
        assert_eq!(prefs.typeface, "bold");
        assert_eq!(prefs.color_mode, "monochrome");
        assert!(prefs.high_contrast);
    }
}
