
// ---------------------------------------------------------------------------
// Powerup timers
// ---------------------------------------------------------------------------
//
// Port of `drawPowerupTimers` (`ui/hud/powerups.ts`): right-aligned grid of
// active powerup timers anchored at the bottom.

use crate::hud_weapon::{Draw, HudSkin};
use crate::ui_layout::Rect;

/// Active powerup timer.
#[derive(Clone, Debug, PartialEq)]
pub struct PowerupTimer {
    pub label: String,
    pub remaining_seconds: f64,
}

/// `drawPowerupTimers`.
pub fn draw_powerup_timers(
    timers: &[PowerupTimer],
    area: Rect,
    bottom: f64,
    skin: &HudSkin,
    requested_scale: f64,
    measure: Option<&dyn Fn(&str, f64) -> f64>,
    localize: &dyn Fn(&str) -> String,
) -> Vec<Draw> {
    let active: Vec<&PowerupTimer> = timers.iter().filter(|timer| timer.remaining_seconds > 0.0).collect();
    if active.is_empty() {
        return Vec::new();
    }
    let cap_height = skin.cap_height.unwrap_or(8.0);
    let available_height = (bottom - area.y - 8.0).max(0.0);
    let rows = (active.len() as f64).min((available_height / 12.0).floor().max(1.0)) as usize;
    let columns = (active.len() as f64 / rows as f64).ceil() as usize;
    let scale = (8.0 / cap_height)
        .max(requested_scale)
        .min(((available_height / rows as f64 - 4.0).max(1.0)) / cap_height);
    let row_height = cap_height * scale + 4.0;
    let width = (200.0_f64).min(area.width / (2.0_f64).max(columns as f64) - 8.0);
    let measure_text = |text: &str| measure.map(|f| f(text, scale)).unwrap_or_else(|| text.len() as f64 * 8.0 * scale);
    let mut commands = Vec::new();
    for (index, timer) in active.iter().enumerate() {
        let column = index / rows;
        let row = index % rows;
        let x = area.x + area.width - (column + 1) as f64 * (width + 8.0) + 4.0;
        let y = bottom - (rows - row) as f64 * row_height;
        let value = format!("{}s", timer.remaining_seconds.ceil() as i64);
        let mut label: Vec<char> = localize(&timer.label).chars().collect();
        while !label.is_empty() && measure_text(&format!("{} {}", label.iter().collect::<String>(), value)) > width - 8.0 {
            label.pop();
        }
        let text = format!("{} {}", label.iter().collect::<String>(), value);
        commands.push(Draw::Fill {
            rect: Rect { x, y, width, height: row_height },
            color: skin.panel_color.clone(),
        });
        commands.push(Draw::Text {
            origin: (x + width - 4.0, y + 2.0 - skin.cap_top * scale),
            text: text.trim_start().to_string(),
            scale,
            color: skin.text_color.clone(),
            shadow: true,
        });
    }
    commands
}

#[cfg(test)]
mod tests_pw {
    use super::*;

    fn timers() -> Vec<PowerupTimer> {
        vec![
            PowerupTimer { label: "Quad".into(), remaining_seconds: 30.4 },
            PowerupTimer { label: "Suit".into(), remaining_seconds: 0.0 },
            PowerupTimer { label: "Ring".into(), remaining_seconds: 5.1 },
        ]
    }

    #[test]
    fn empty_when_none_active() {
        let skin = HudSkin::new("#fff", "#f00", "#000");
        let area = Rect { x: 0.0, y: 0.0, width: 400.0, height: 200.0 };
        assert!(draw_powerup_timers(&[PowerupTimer { label: "Quad".into(), remaining_seconds: 0.0 }], area, 200.0, &skin, 1.0, None, &|text| text.to_string()).is_empty());
    }

    #[test]
    fn grid() {
        let skin = HudSkin::new("#fff", "#f00", "#000");
        let area = Rect { x: 0.0, y: 0.0, width: 400.0, height: 200.0 };
        let commands = draw_powerup_timers(&timers(), area, 200.0, &skin, 1.0, None, &|text| text.to_string());
        assert_eq!(commands.len(), 4);
        assert!(commands.iter().any(|c| matches!(c, Draw::Text { text, .. } if text.contains("31s"))));
        assert!(commands.iter().any(|c| matches!(c, Draw::Text { text, .. } if text.contains("6s"))));
        assert!(commands.iter().any(|c| matches!(c, Draw::Text { text, .. } if text.contains("Quad"))));
    }
}
