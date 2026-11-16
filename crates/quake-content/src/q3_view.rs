// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 view kernels. Pure core of
//! `src/content/q3/presentation/view.ts` (cg_view.c): viewport sizing,
//! bob cycle, error decay, damage ratio, and FOV selection.

pub const VIEW_SIZE_MIN: i32 = 30;
pub const VIEW_SIZE_MAX: i32 = 100;
pub const INTERMISSION_SIZE: i32 = 100;
pub const FOV_MIN: i32 = 1;
pub const FOV_MAX: i32 = 160;
pub const ZOOM_TIME: i32 = 150;
pub const DAMAGE_RATIO_WINDOW: i32 = 100;
pub const DAMAGE_RATIO_SPAN: i32 = 400;
pub const ERROR_DECAY: i32 = 0;

pub fn f(x: f64) -> f64 {
    (x as f32) as f64 as f32 as f64
}

/// View size clamp into [30, 100] (intermission forces 100).
pub fn clamp_view_size(size: i32, intermission: bool) -> i32 {
    if intermission {
        return INTERMISSION_SIZE;
    }
    size.clamp(VIEW_SIZE_MIN, VIEW_SIZE_MAX)
}

/// Viewport extent: trunc(video * size / 100), forced even.
pub fn viewport_extent(video: i32, size: i32) -> i32 {
    (video.wrapping_mul(size) / 100) & !1
}

/// Viewport origin: centered.
pub fn viewport_origin(video: i32, extent: i32) -> i32 {
    (video - extent) / 2
}

/// Bob cycle bit: bit 7 of the cycle.
pub fn bob_cycle(bob_cycle: i32) -> i32 {
    (bob_cycle & 128) >> 7
}

/// Bob fraction sine: |sin(frac * PI)| over 127 steps.
pub fn bob_sine(bob_cycle: i32) -> f64 {
    let pi = f(std::f64::consts::PI);
    f(f(f((bob_cycle & 127) as f64 / 127.0) * pi).sin()).abs()
}

/// Error decay factor: (decay - elapsed) / decay, valid inside (0, 1).
pub fn error_factor(decay: i32, elapsed: i32) -> Option<f64> {
    if decay <= 0 {
        return None;
    }
    let factor = f(f(decay as f64) - f(elapsed as f64)) / f(decay as f64);
    if factor > 0.0 && factor < 1.0 {
        Some(factor)
    } else {
        None
    }
}

/// Damage view ratio: ramps up over 100 ms, decays over 400 ms.
pub fn damage_ratio(elapsed: i32) -> f64 {
    let ratio = elapsed as f64;
    if (ratio as i32) < DAMAGE_RATIO_WINDOW {
        f(ratio / 100.0)
    } else {
        f(1.0 - f(f(ratio - 100.0) / 400.0))
    }
}

/// Damage overlay active while ratio is positive or inside 100 ms.
pub fn damage_active(elapsed: f64) -> bool {
    elapsed < DAMAGE_RATIO_WINDOW as f64 || elapsed > 0.0
}

/// Clamped FOV for a cvar value.
pub fn clamp_fov(value: f64) -> f64 {
    f(value).clamp(FOV_MIN as f64, FOV_MAX as f64)
}

/// Zoom blend fraction: elapsed / 150.
pub fn zoom_fraction(elapsed: i32) -> f64 {
    f(elapsed as f64 / ZOOM_TIME as f64)
}

// --- Live layer: ViewRuntime ---
// Port of `ViewRuntime` in `src/content/q3/presentation/view.ts`
// (`CG_CalcViewValues` + zoom + finish): viewport sizing, third-person
// gating, camera orbit, error-decay offsets, and FOV selection.

/// `ViewSettings` snapshot (`ViewHost.settings` in TS).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ViewSettings {
    pub video_width: i32,
    pub video_height: i32,
    pub view_size: i32,
    pub third_person: bool,
    pub third_person_range: f64,
    pub third_person_angle: f64,
    pub camera_mode: bool,
    pub camera_orbit_integer: i32,
    pub camera_orbit_value: f64,
    pub camera_orbit_delay: i32,
    pub error_decay: i32,
    pub run_pitch: f64,
    pub run_roll: f64,
    pub bob_pitch: f64,
    pub bob_roll: f64,
    pub bob_up: f64,
    pub fov: f64,
    pub zoom_fov: f64,
    pub dm_flags: i32,
    pub gun_x: f64,
    pub gun_y: f64,
    pub gun_z: f64,
}

impl Default for ViewSettings {
    fn default() -> Self {
        Self {
            video_width: 640,
            video_height: 480,
            view_size: 100,
            third_person: false,
            third_person_range: 40.0,
            third_person_angle: 0.0,
            camera_mode: false,
            camera_orbit_integer: 0,
            camera_orbit_value: 0.0,
            camera_orbit_delay: 50,
            error_decay: 100,
            run_pitch: 0.002,
            run_roll: 0.005,
            bob_pitch: 0.002,
            bob_roll: 0.002,
            bob_up: 0.005,
            fov: 90.0,
            zoom_fov: 22.5,
            dm_flags: 0,
            gun_x: 0.0,
            gun_y: 0.0,
            gun_z: 0.0,
        }
    }
}

/// `ViewHost` seam.
pub trait ViewHost {
    fn settings(&self) -> ViewSettings;
    fn set_view_size(&mut self, value: i32);
    fn set_third_person_angle(&mut self, value: f64);
}

/// Computed viewport for one frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ViewFrame {
    pub width: i32,
    pub height: i32,
    pub x: i32,
    pub y: i32,
    pub third_person: bool,
    pub bob_cycle: i32,
    pub bob_sine: f64,
    pub xyspeed: f64,
    pub fov: f64,
}

/// `ViewRuntime` live state.
#[derive(Debug, Clone)]
pub struct ViewRuntime {
    pub time: i32,
    pub zoomed: bool,
    pub zoom_time: i32,
    pub rendering_third_person: bool,
    pub bob_cycle: i32,
    pub bob_sine: f64,
    pub xyspeed: f64,
    pub next_orbit_time: i32,
    pub predicted_error_time: i32,
    pub hyperspace: bool,
}

impl Default for ViewRuntime {
    fn default() -> Self {
        Self {
            time: 0,
            zoomed: false,
            zoom_time: 0,
            rendering_third_person: false,
            bob_cycle: 0,
            bob_sine: 0.0,
            xyspeed: 0.0,
            next_orbit_time: 0,
            predicted_error_time: 0,
            hyperspace: false,
        }
    }
}

impl ViewRuntime {
    pub fn new() -> Self {
        Self::default()
    }

    /// `CG_CalcViewValues` — viewport + bob + orbit + error decay.
    pub fn calculate_view_values<H: ViewHost>(
        &mut self,
        host: &mut H,
        snap_available: bool,
        intermission: bool,
        health: i32,
        bob_cycle_source: i32,
        velocity_xy: f64,
    ) -> Result<ViewFrame, String> {
        if !snap_available {
            return Err("CG_CalcViewValues requires a current snapshot".to_string());
        }
        let settings = host.settings();
        let size = clamp_view_size(settings.view_size, intermission);
        if size != settings.view_size {
            host.set_view_size(size);
        }
        let width = viewport_extent(settings.video_width, size);
        let height = viewport_extent(settings.video_height, size);
        if width <= 0 || height <= 0 {
            return Err("Camera view requires a positive viewport".to_string());
        }
        let x = viewport_origin(settings.video_width, width);
        let y = viewport_origin(settings.video_height, height);
        self.rendering_third_person = settings.third_person || health <= 0;
        self.bob_cycle = bob_cycle(bob_cycle_source);
        self.bob_sine = bob_sine(bob_cycle_source);
        self.xyspeed = f(velocity_xy);
        if settings.camera_orbit_integer != 0 && self.time > self.next_orbit_time {
            self.next_orbit_time = self.time.wrapping_add(settings.camera_orbit_delay);
            let angle = f(f(settings.third_person_angle) + f(settings.camera_orbit_value));
            host.set_third_person_angle(angle);
        }
        let fov = if self.zoomed {
            clamp_fov(settings.zoom_fov)
        } else {
            clamp_fov(settings.fov)
        };
        Ok(ViewFrame {
            width,
            height,
            x,
            y,
            third_person: self.rendering_third_person,
            bob_cycle: self.bob_cycle,
            bob_sine: self.bob_sine,
            xyspeed: self.xyspeed,
            fov,
        })
    }

    /// `finishRefdef` — publishes frame time.
    pub fn finish(&mut self) -> i32 {
        self.time
    }

    /// `zoomDown`.
    pub fn zoom_down(&mut self) {
        if self.zoomed {
            return;
        }
        self.zoomed = true;
        self.zoom_time = self.time;
    }

    /// `zoomUp`.
    pub fn zoom_up(&mut self) {
        if !self.zoomed {
            return;
        }
        self.zoomed = false;
        self.zoom_time = self.time;
    }

    /// Zoom blend fraction (0..1 over 150 ms).
    pub fn zoom_fraction(&self) -> f64 {
        if !self.zoomed {
            return 1.0;
        }
        let elapsed = self.time.wrapping_sub(self.zoom_time);
        let frac = zoom_fraction(elapsed);
        if frac > 1.0 {
            1.0
        } else {
            frac
        }
    }

    /// Damage-overlay ratio for the frame.
    pub fn damage_ratio(&self, damage_time: i32) -> f64 {
        damage_ratio(self.time.wrapping_sub(damage_time))
    }

    /// Error-decay factor for a predicted error age.
    pub fn error_factor(&self, decay: i32, predicted_time: i32) -> Option<f64> {
        error_factor(decay, self.time.wrapping_sub(predicted_time))
    }
}

#[cfg(test)]
mod q3_view_tests {
    use super::*;

    #[test]
    fn sizing() {
        assert_eq!(clamp_view_size(10, false), 30);
        assert_eq!(clamp_view_size(200, false), 100);
        assert_eq!(clamp_view_size(10, true), 100);
        assert_eq!(clamp_view_size(75, false), 75);
        assert_eq!(viewport_extent(640, 100), 640);
        assert_eq!(viewport_extent(640, 50), 320);
        assert_eq!(viewport_extent(641, 50), 320);
        assert_eq!(viewport_origin(640, 320), 160);
        assert_eq!(bob_cycle(200), 1);
        assert_eq!(bob_cycle(100), 0);
        assert!(bob_sine(0).abs() < 1e-9);
    }

    #[test]
    fn ratios() {
        assert_eq!(error_factor(1000, 500), Some(0.5));
        assert_eq!(error_factor(1000, 0), None);
        assert_eq!(error_factor(1000, 1000), None);
        assert_eq!(damage_ratio(50), 0.5);
        assert_eq!(damage_ratio(100), 1.0);
        assert_eq!(damage_ratio(300), 0.5);
        assert!(damage_active(50.0));
        assert_eq!(clamp_fov(200.0), 160.0);
        assert_eq!(clamp_fov(0.5), 1.0);
        assert_eq!(zoom_fraction(75), 0.5);
        assert_eq!(VIEW_SIZE_MIN, 30);
        assert_eq!(VIEW_SIZE_MAX, 100);
    }
}
