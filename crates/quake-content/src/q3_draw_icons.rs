// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 draw icon kernels. Pure core of
//! `src/content/q3/presentation/draw-icons.ts` (cg_draw.c): 3D icon
//! origins, head/flag fractions, and sway angles.

pub const ICON_FOV: i32 = 30;
pub const HEAD_FRACTION: f64 = 0.7;
pub const FLAG_FRACTION: f64 = 0.5;
pub const ORIGIN_DIVISOR: f64 = 0.268;
pub const FLAG_SWAY_ANGLE: f64 = 60.0;
pub const FLAG_SWAY_PERIOD: f64 = 2000.0;

pub fn f(x: f64) -> f64 {
    (x as f32) as f64 as f32 as f64
}

/// Icon origin: fraction of the model height over the perspective factor.
pub fn icon_origin_length(fraction: f64, height: f64) -> f64 {
    f(f(fraction) * f(height)) / f(ORIGIN_DIVISOR)
}

/// Icon origin X distance.
pub fn icon_origin_x(fraction: f64, bounds_min_z: f64, bounds_max_z: f64) -> f64 {
    icon_origin_length(fraction, bounds_max_z - bounds_min_z)
}

/// Icon origin Y: centered placement.
pub fn icon_origin_y(bounds_min_y: f64, bounds_max_y: f64) -> f64 {
    f(0.5 * f(bounds_min_y + bounds_max_y))
}

/// Icon origin Z: negated half-height.
pub fn icon_origin_z(bounds_min_z: f64, bounds_max_z: f64) -> f64 {
    f(-0.5 * f(bounds_min_z + bounds_max_z))
}

/// Flag sway angle in degrees: 60 * sin(time / 2000).
pub fn flag_sway(time: i32) -> f64 {
    f(FLAG_SWAY_ANGLE * f(f(time as f64) / f(FLAG_SWAY_PERIOD)).sin())
}

// --- Live layer: ClientDrawIcons ---
// Port of `ClientDrawIcons` in `src/content/q3/presentation/draw-icons.ts`:
// 3D-model gating, head fallback, flag sway model, team background.

/// Icon host seam (scene + 2D draw).
pub trait DrawIconsHost {
    fn draw_3d_model(&mut self, rect: [i32; 4], kind: &str, origin: [f64; 3], yaw_degrees: f64);
    fn draw_pic(&mut self, rect: [i32; 4], shader: &str);
    fn set_color(&mut self, color: Option<[f64; 4]>);
    fn head_model_present(&self, client: i32) -> bool;
    fn head_icon(&self, client: i32) -> Option<&'static str>;
    fn deferred(&self, client: i32) -> bool;
}

/// `ClientDrawIcons` live state machine.
#[derive(Debug, Clone)]
pub struct ClientDrawIcons {
    pub draw_3d: bool,
    pub draw_2d: bool,
    pub time: i32,
}

impl ClientDrawIcons {
    pub fn new(draw_3d: bool, draw_2d: bool, time: i32) -> Self {
        Self {
            draw_3d,
            draw_2d,
            time,
        }
    }

    /// `draw3DModel` gate.
    pub fn draw_enabled(&self) -> bool {
        self.draw_3d && self.draw_2d
    }

    /// Head origin: 0.7 height fraction + head offset.
    pub fn head_origin(bounds: [f64; 4], offset: [f64; 3]) -> [f64; 3] {
        // bounds: (min_y,max_y,min_z,max_z)
        let x = icon_origin_x(HEAD_FRACTION, bounds[2], bounds[3]);
        let y = f(icon_origin_y(bounds[0], bounds[1]) + offset[1]);
        let z = f(icon_origin_z(bounds[2], bounds[3]) + offset[2]);
        [f(x + offset[0]), y, z]
    }

    /// `drawHead` — 3D when enabled and the model exists, else the 2D
    /// icon, plus the deferred overlay.
    pub fn draw_head<H: DrawIconsHost>(
        &self,
        host: &mut H,
        rect: [i32; 4],
        client: i32,
        bounds: [f64; 4],
        offset: [f64; 3],
        yaw_degrees: f64,
    ) -> Result<(), String> {
        if client < 0 || client >= 64 {
            return Err("CG_DrawHead: invalid client number".to_string());
        }
        if self.draw_3d {
            if !host.head_model_present(client) {
                return Ok(());
            }
            let origin = Self::head_origin(bounds, offset);
            host.draw_3d_model(rect, "head", origin, yaw_degrees);
        } else if self.draw_2d {
            if let Some(icon) = host.head_icon(client) {
                let icon = icon.to_string();
                host.draw_pic(rect, &icon);
            }
        }
        if host.deferred(client) {
            host.draw_pic(rect, "defer");
        }
        Ok(())
    }

    /// Flag model kind for a team (1 red, 2 blue, 3 neutral).
    pub fn flag_kind(team: i32) -> Option<&'static str> {
        match team {
            1 => Some("redFlag"),
            2 => Some("blueFlag"),
            3 => Some("neutralFlag"),
            _ => None,
        }
    }

    /// `drawFlagModel` — sway-animated 3D or 2D powerup icon.
    pub fn draw_flag<H: DrawIconsHost>(&self, host: &mut H, rect: [i32; 4], team: i32, force_2d: bool) {
        let kind = match Self::flag_kind(team) {
            Some(kind) => kind,
            None => return,
        };
        if !force_2d && self.draw_3d {
            let origin = [
                icon_origin_length(FLAG_FRACTION, 40.0),
                0.0,
                0.0,
            ];
            host.draw_3d_model(rect, kind, origin, flag_sway(self.time));
        } else if self.draw_2d {
            host.draw_pic(rect, kind);
        }
    }

    /// `drawTeamBackground` — red/blue wash.
    pub fn draw_team_background<H: DrawIconsHost>(&self, host: &mut H, rect: [i32; 4], team: i32, alpha: f64) {
        let color = match team {
            1 => Some([1.0, 0.0, 0.0, alpha]),
            2 => Some([0.0, 0.0, 1.0, alpha]),
            _ => None,
        };
        host.set_color(color);
        if color.is_some() {
            host.draw_pic(rect, "teamStatusBar");
        }
        host.set_color(None);
    }
}

#[cfg(test)]
mod q3_draw_icons_tests {
    use super::*;

    #[test]
    fn origins() {
        assert_eq!(HEAD_FRACTION, 0.7);
        assert_eq!(FLAG_FRACTION, 0.5);
        assert_eq!(ICON_FOV, 30);
        assert_eq!(ORIGIN_DIVISOR, 0.268);
        assert_eq!(icon_origin_y(-10.0, 10.0), 0.0);
        assert_eq!(icon_origin_z(-20.0, 20.0), 0.0);
        let x = icon_origin_x(0.7, -20.0, 20.0);
        assert!((x - icon_origin_length(0.7, 40.0)).abs() < 1e-9);
        assert!(x > 0.0);
        assert_eq!(icon_origin_x(0.5, 0.0, 10.0), icon_origin_length(0.5, 10.0));
    }

    #[test]
    fn sway() {
        assert_eq!(flag_sway(0), 0.0);
        assert!((flag_sway(1000) - f(60.0 * f(f(1000.0) / f(2000.0)).sin())).abs() < 1e-9);
        let sway = flag_sway(3141);
        assert!(sway.abs() <= 60.0);
    }
}
