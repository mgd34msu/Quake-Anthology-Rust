// ---------------------------------------------------------------------------
// UI preferences
// ---------------------------------------------------------------------------
//
// Port of `defaultUiPreferences`/`readUiPreferences` (`ui/settings/accessibility.ts`):
// per-seat `ui_seat<N>_*` cvars with defaults and validation ranges.

use quake_core::cvars::{CvarAlias, CvarDocumentation, CvarFlag, CvarRegistry, CvarValueBinding};
use std::cell::RefCell;
use std::rc::Rc;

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
        typeface: if read("typeface") == "bold" {
            "bold".into()
        } else {
            "standard".into()
        },
        color_mode: {
            let mode = read("colorMode");
            if mode == "blue-yellow" || mode == "monochrome" {
                mode
            } else {
                "standard".into()
            }
        },
    }
}

/// Range validator for a scale preference (`ranges` in TS
/// `registerAccessibilitySettings`): `Expected {low} through {high}`.
struct ScaleBinding {
    low: f64,
    high: f64,
}

impl CvarValueBinding for ScaleBinding {
    fn validate(&self, value: &str) -> Option<String> {
        if value
            .trim()
            .parse::<f64>()
            .is_ok_and(|number| number.is_finite() && (self.low..=self.high).contains(&number))
        {
            None
        } else {
            Some(format!("Expected {} through {}", self.low, self.high))
        }
    }

    fn changed(&mut self, _value: &str) {}
}

/// Toggle validator: only `"0"` or `"1"` (`Expected 0 or 1` in TS).
struct ToggleBinding;

impl CvarValueBinding for ToggleBinding {
    fn validate(&self, value: &str) -> Option<String> {
        if value == "0" || value == "1" {
            None
        } else {
            Some("Expected 0 or 1".to_string())
        }
    }

    fn changed(&mut self, _value: &str) {}
}

/// Choice validator (`Expected {choices.join(", ")}` in TS).
struct ChoiceBinding {
    choices: &'static [&'static str],
}

impl CvarValueBinding for ChoiceBinding {
    fn validate(&self, value: &str) -> Option<String> {
        if self.choices.contains(&value) {
            None
        } else {
            Some(format!("Expected {}", self.choices.join(", ")))
        }
    }

    fn changed(&mut self, _value: &str) {}
}

/// Language validator, reusing the seat-language validation.
struct LanguageBinding;

impl CvarValueBinding for LanguageBinding {
    fn validate(&self, value: &str) -> Option<String> {
        crate::seat_language::validate_language(value)
            .err()
            .map(str::to_string)
    }

    fn changed(&mut self, _value: &str) {}
}

/// `registerAccessibilitySettings`: register the language cvars, then the
/// per-seat accessibility cvars and the `crosshair` alias.
pub fn register_accessibility_settings(cvars: &mut CvarRegistry) -> Result<(), String> {
    for seat in 0..crate::seat_language::SEAT_LANGUAGE_COUNT {
        let name = crate::seat_language::seat_language_name(seat);
        cvars.register(
            &name,
            crate::seat_language::DEFAULT_LANGUAGE,
            CvarFlag::Archive.as_u32(),
        );
        let _ = cvars.bind_value(&name, Rc::new(RefCell::new(LanguageBinding)))?;
    }
    let defaults = UiPreferences::defaults();
    for seat in 0..4 {
        for key in ["hudScale", "textScale", "menuScale", "crosshairSize"] {
            let (low, high) = ui_scale_range(key).expect("Missing accessibility bounds");
            let name = ui_preference_name(seat, key);
            let default = match key {
                "hudScale" => defaults.hud_scale.to_string(),
                "textScale" => defaults.text_scale.to_string(),
                "menuScale" => defaults.menu_scale.to_string(),
                _ => defaults.crosshair_size.to_string(),
            };
            cvars.register(&name, &default, CvarFlag::Archive.as_u32());
            let _ = cvars.bind_value(&name, Rc::new(RefCell::new(ScaleBinding { low, high })))?;
        }
        for &key in ui_toggle_keys() {
            let name = ui_preference_name(seat, key);
            let default = match key {
                "highContrast" => {
                    if defaults.high_contrast {
                        "1"
                    } else {
                        "0"
                    }
                }
                "reducedFlashes" => {
                    if defaults.reduced_flashes {
                        "1"
                    } else {
                        "0"
                    }
                }
                "captions" => {
                    if defaults.captions {
                        "1"
                    } else {
                        "0"
                    }
                }
                _ => {
                    if defaults.crosshair {
                        "1"
                    } else {
                        "0"
                    }
                }
            };
            cvars.register(&name, default, CvarFlag::Archive.as_u32());
            let _ = cvars.bind_value(&name, Rc::new(RefCell::new(ToggleBinding)))?;
        }
        for key in ["typeface", "colorMode"] {
            let choices = ui_choice_options(key).expect("Missing accessibility choices");
            let name = ui_preference_name(seat, key);
            let default = match key {
                "typeface" => defaults.typeface.clone(),
                _ => defaults.color_mode.clone(),
            };
            cvars.register(&name, &default, CvarFlag::Archive.as_u32());
            let _ = cvars.bind_value(&name, Rc::new(RefCell::new(ChoiceBinding { choices })))?;
        }
    }
    cvars.register_alias(CvarAlias::identity(
        "crosshair",
        &ui_preference_name(0, "crosshair"),
        Some(CvarDocumentation {
            summary: "Show the first seat's crosshair. Alias of ui_seat1_crosshair and the Crosshair accessibility preference."
                .to_string(),
            usage: "crosshair <0|1>".to_string(),
            examples: vec!["crosshair 1".to_string(), "crosshair 0".to_string()],
            allowed_values: None,
        }),
    ))?;
    Ok(())
}

/// `writeUiPreferences`: write every preference cvar for a seat.
pub fn write_ui_preferences(seat: usize, values: &UiPreferences, set: impl Fn(&str, &str)) {
    set(
        &ui_preference_name(seat, "hudScale"),
        &values.hud_scale.to_string(),
    );
    set(
        &ui_preference_name(seat, "textScale"),
        &values.text_scale.to_string(),
    );
    set(
        &ui_preference_name(seat, "menuScale"),
        &values.menu_scale.to_string(),
    );
    set(
        &ui_preference_name(seat, "crosshairSize"),
        &values.crosshair_size.to_string(),
    );
    set(
        &ui_preference_name(seat, "highContrast"),
        if values.high_contrast { "1" } else { "0" },
    );
    set(
        &ui_preference_name(seat, "reducedFlashes"),
        if values.reduced_flashes { "1" } else { "0" },
    );
    set(
        &ui_preference_name(seat, "captions"),
        if values.captions { "1" } else { "0" },
    );
    set(
        &ui_preference_name(seat, "crosshair"),
        if values.crosshair { "1" } else { "0" },
    );
    set(&ui_preference_name(seat, "typeface"), &values.typeface);
    set(&ui_preference_name(seat, "colorMode"), &values.color_mode);
}
