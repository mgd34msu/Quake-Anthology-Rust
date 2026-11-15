
// ---------------------------------------------------------------------------
// Weapon HUD
// ---------------------------------------------------------------------------
//
// Port of `hudStatusRows`/`drawWeaponHud` (`ui/hud/weapon.ts`): status rows,
// warning resolution, ammo number, icon sizing, and label wrapping with
// optional measure callbacks. `UiDrawCommand` is modeled by `Draw`.

use crate::ui_layout::Rect;

/// Weapon HUD ammo status.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum HudAmmo {
    Finite { count: i64, low: bool, has_ammo_to_start: bool },
    Infinite,
}

/// Weapon HUD input (subset of `CommonWeaponHud`).
#[derive(Clone, Debug, PartialEq)]
pub struct CommonWeaponHud {
    pub provider: String,
    pub label: String,
    pub ammo: HudAmmo,
    pub warning: Option<String>,
    pub weapon_icon: Option<String>,
    pub ammo_icon: Option<String>,
    pub icon_aspect: f64,
    pub ammo_aspect: f64,
    pub native_status: bool,
}

/// Draw command (subset of `UiDrawCommand`).
#[derive(Clone, Debug, PartialEq)]
pub enum Draw {
    Fill { rect: Rect, color: String },
    Image { resource: String, rect: Rect },
    Text { origin: (f64, f64), text: String, scale: f64, color: String, shadow: bool },
}

/// UI skin (subset of `UiSkin`: colors, cap ink, font).
#[derive(Clone, Debug, PartialEq)]
pub struct HudSkin {
    pub text_color: String,
    pub accent_color: String,
    pub panel_color: String,
    pub cap_height: Option<f64>,
    pub cap_top: f64,
}

impl HudSkin {
    pub fn new(text: &str, accent: &str, panel: &str) -> Self {
        HudSkin {
            text_color: text.to_string(),
            accent_color: accent.to_string(),
            panel_color: panel.to_string(),
            cap_height: None,
            cap_top: 0.0,
        }
    }
}

/// `hudStatusRows`: label offset and block height.
pub fn hud_status_rows(text_scale: f64, cap_height: Option<f64>) -> (f64, f64) {
    let cap = cap_height.unwrap_or(8.0);
    let label_top = (25.0_f64).max(4.0 + cap * text_scale * 1.5 + 4.0);
    let height = (42.0_f64).max((label_top + cap * text_scale * 0.9 + 4.0).ceil());
    (label_top, height)
}

/// Weapon warning: empty/low beats the provider warning; Q3 supplies none.
pub fn hud_warning(provider: &str, ammo: HudAmmo, external: Option<&str>) -> Option<String> {
    let active = if provider.starts_with("q3:") {
        None
    } else {
        match ammo {
            HudAmmo::Finite { has_ammo_to_start, low, .. } => {
                if !has_ammo_to_start {
                    Some("NO AMMO".to_string())
                } else if low {
                    Some("LOW AMMO".to_string())
                } else {
                    None
                }
            }
            HudAmmo::Infinite => None,
        }
    };
    match external {
        Some("empty") => Some("OUT OF AMMO".to_string()),
        Some("low") => Some("LOW AMMO WARNING".to_string()),
        _ => active,
    }
}

fn measure_text(measure: Option<&dyn Fn(&str, f64) -> f64>, text: &str, scale: f64) -> f64 {
    measure.map(|f| f(text, scale)).unwrap_or_else(|| text.chars().count() as f64 * 8.0 * scale)
}

/// `drawWeaponHud`: full command list. `None` measure uses 8px top-caps
/// like the source fallback.
pub fn draw_weapon_hud(
    data: &CommonWeaponHud,
    rect: Rect,
    skin: &HudSkin,
    text_scale: f64,
    minimum_text_scale: f64,
    measure: Option<&dyn Fn(&str, f64) -> f64>,
) -> Vec<Draw> {
    let unavailable = matches!(data.ammo, HudAmmo::Finite { has_ammo_to_start: false, .. });
    let warning = hud_warning(&data.provider, data.ammo, data.warning.as_deref());
    let color = if warning.is_none() && !unavailable {
        skin.text_color.clone()
    } else {
        skin.accent_color.clone()
    };
    let icon = data.weapon_icon.clone().or_else(|| data.ammo_icon.clone());
    let mut commands = vec![Draw::Fill { rect, color: skin.panel_color.clone() }];
    if minimum_text_scale > 0.0 && rect.height == 32.0 {
        let scale = minimum_text_scale;
        let top = skin.cap_top * scale;
        if let Some(icon) = icon.clone() {
            commands.push(Draw::Image {
                resource: icon,
                rect: Rect { x: rect.x + 4.0, y: rect.y + 4.0, width: 24.0, height: 24.0 / data.icon_aspect.max(0.01) },
            });
        }
        let left = rect.x + if icon.is_none() { 4.0 } else { 32.0 };
        let available = rect.x + rect.width - 4.0 - left;
        let labels = [
            match data.ammo {
                HudAmmo::Finite { count, .. } => count.to_string(),
                HudAmmo::Infinite => {
                    if icon.is_none() { data.label.clone() } else { String::new() }
                }
            },
            if warning.as_deref() == Some("LOW AMMO WARNING") {
                "LOW AMMO".to_string()
            } else {
                warning.clone().unwrap_or_default()
            },
        ];
        for (row, label) in labels.iter().enumerate() {
            let mut chars: Vec<char> = label.chars().collect();
            while !chars.is_empty()
                && measure_text(measure, &chars.iter().collect::<String>(), scale) > available
            {
                chars.pop();
            }
            if !chars.is_empty() {
                let text: String = chars.iter().collect();
                commands.push(Draw::Text {
                    origin: (left, rect.y + 4.0 + row as f64 * 14.0 - top),
                    text,
                    scale,
                    color: color.clone(),
                    shadow: true,
                });
            }
        }
        return commands;
    }
    let (label_top, _height) = hud_status_rows(text_scale, skin.cap_height);
    let top = skin.cap_top;
    let number_width = match data.ammo {
        HudAmmo::Finite { count, .. } => measure_text(measure, &count.to_string(), text_scale * 1.5),
        HudAmmo::Infinite => 0.0,
    };
    let secondary_icon = data.ammo_icon.is_some() && data.weapon_icon.is_some() && matches!(data.ammo, HudAmmo::Finite { .. });
    let stacked_icon = icon.is_some() && number_width > rect.width - if secondary_icon { 84.0 } else { 66.0 };
    let aspect = data.icon_aspect.max(0.01);
    let max_width: f64 = if warning.is_none() { 48.0 } else { 30.0 };
    let max_height: f64 = if warning.is_none() { 32.0 } else { 20.0 };
    let width: f64 = (if stacked_icon { 24.0 } else { max_width })
        .min((if stacked_icon { (24.0_f64).min(rect.height - label_top - 4.0) } else { max_height }) * aspect);
    let height = width / aspect;
    if let Some(icon) = icon.clone() {
        commands.push(Draw::Image {
            resource: icon,
            rect: Rect {
                x: rect.x + 4.0 + ((if stacked_icon { 24.0 } else { 48.0 }) - width) / 2.0,
                y: rect.y + if stacked_icon { label_top } else { 5.0 },
                width,
                height,
            },
        });
    }
    let x = rect.x + if icon.is_none() || stacked_icon { 8.0 } else { 58.0 };
    if let HudAmmo::Finite { count, .. } = data.ammo {
        let value = count.to_string();
        let available = rect.x + rect.width - (if secondary_icon && !stacked_icon { 26.0 } else { 8.0 }) - x;
        let scale = (text_scale * 1.5).min(available / measure_text(measure, &value, 1.0).max(1.0));
        commands.push(Draw::Text { origin: (x, rect.y + 4.0 - top * scale), text: value, scale, color: color.clone(), shadow: true });
    }
    if warning.is_some() || icon.is_none() {
        let original = warning.clone().unwrap_or_else(|| data.label.clone());
        let left = if stacked_icon { rect.x + 32.0 } else if warning.is_none() { x } else { rect.x + 4.0 };
        let available = rect.x + rect.width - (if stacked_icon && secondary_icon { 26.0 } else { 4.0 }) - left;
        let text = if warning.as_deref() == Some("LOW AMMO WARNING")
            && measure_text(measure, &original, 1.0) * minimum_text_scale > available
        {
            "LOW AMMO".to_string()
        } else {
            original
        };
        let width = measure_text(measure, &text, 1.0);
        let scale = minimum_text_scale.max((text_scale * 0.9).min(available / width.max(1.0)));
        let measure_scaled = |value: &str| measure_text(measure, value, 1.0) * scale;
        let mut lines: Vec<String> = Vec::new();
        let mut line = String::new();
        for word in text.split(' ') {
            let next = if line.is_empty() { word.to_string() } else { format!("{line} {word}") };
            if !line.is_empty() && measure_scaled(&next) > available {
                lines.push(line);
                line = word.to_string();
            } else {
                line = next;
            }
        }
        if !line.is_empty() {
            lines.push(line);
        }
        let cap = skin.cap_height.unwrap_or(8.0);
        let maximum_lines = (1_f64).max(((rect.height - label_top - 4.0) / (cap * scale)).floor()) as usize;
        for (index, value) in lines.iter().take(maximum_lines).enumerate() {
            let mut visible = value.clone();
            let truncated = (index == maximum_lines - 1 && lines.len() > maximum_lines) || measure_scaled(&visible) > available;
            if truncated {
                let mut characters: Vec<char> = visible.chars().collect();
                while !characters.is_empty()
                    && measure_scaled(&format!("{}…", characters.iter().collect::<String>())) > available
                {
                    characters.pop();
                }
                visible = format!("{}…", characters.iter().collect::<String>());
            }
            commands.push(Draw::Text {
                origin: (left, rect.y + label_top + index as f64 * 8.0 * scale - top * scale),
                text: visible,
                scale,
                color: color.clone(),
                shadow: true,
            });
        }
    }
    let ammo_aspect = data.ammo_aspect.max(0.01);
    let ammo_width = (18.0_f64).min(18.0 * ammo_aspect);
    if data.ammo_icon.is_some() && data.weapon_icon.is_some() && matches!(data.ammo, HudAmmo::Finite { .. }) {
        commands.push(Draw::Image {
            resource: data.ammo_icon.clone().unwrap(),
            rect: Rect {
                x: rect.x + rect.width - 22.0,
                y: rect.y + if stacked_icon { label_top } else { 4.0 },
                width: ammo_width,
                height: ammo_width / ammo_aspect,
            },
        });
    }
    commands
}

#[cfg(test)]
mod tests_hud {
    use super::*;

    fn hud() -> CommonWeaponHud {
        CommonWeaponHud {
            provider: "q1:base".into(),
            label: "RPG".into(),
            ammo: HudAmmo::Finite { count: 12, low: false, has_ammo_to_start: true },
            warning: None,
            weapon_icon: Some("w_rlauncher".into()),
            ammo_icon: None,
            icon_aspect: 1.5,
            ammo_aspect: 1.0,
            native_status: true,
        }
    }

    #[test]
    fn status_rows() {
        assert_eq!(hud_status_rows(1.0, Some(8.0)), (25.0, 42.0));
        let (label, height) = hud_status_rows(2.0, None);
        assert_eq!(label, 4.0 + 8.0 * 2.0 * 1.5 + 4.0);
        assert!(height > 42.0);
    }

    #[test]
    fn warnings() {
        assert_eq!(
            hud_warning("q1:base", HudAmmo::Finite { count: 0, low: true, has_ammo_to_start: false }, None),
            Some("NO AMMO".into())
        );
        assert_eq!(
            hud_warning("q1:base", HudAmmo::Finite { count: 2, low: true, has_ammo_to_start: true }, None),
            Some("LOW AMMO".into())
        );
        assert_eq!(hud_warning("q3:base", HudAmmo::Finite { count: 0, low: true, has_ammo_to_start: false }, None), None);
        assert_eq!(
            hud_warning("q1:base", HudAmmo::Infinite, Some("empty")),
            Some("OUT OF AMMO".into())
        );
    }

    #[test]
    fn draw_full() {
        let skin = HudSkin::new("#fff", "#f00", "#000");
        let rect = Rect { x: 0.0, y: 0.0, width: 200.0, height: 100.0 };
        let commands = draw_weapon_hud(&hud(), rect, &skin, 1.0, 0.0, None);
        assert!(matches!(commands[0], Draw::Fill { .. }));
        assert!(commands.iter().any(|c| matches!(c, Draw::Image { .. })));
        assert!(commands.iter().any(|c| matches!(c, Draw::Text { text, .. } if text == "12")));
    }

    #[test]
    fn draw_minimum_height() {
        let skin = HudSkin::new("#fff", "#f00", "#000");
        let rect = Rect { x: 10.0, y: 20.0, width: 200.0, height: 32.0 };
        let commands = draw_weapon_hud(&hud(), rect, &skin, 1.0, 0.75, None);
        assert!(commands.iter().any(|c| matches!(c, Draw::Text { text, .. } if text == "12")));
    }
}
