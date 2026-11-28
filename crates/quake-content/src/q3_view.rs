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
pub const DF_FIXED_FOV: i32 = 16;
pub const WAVE_AMPLITUDE: f64 = 1.0;
pub const WAVE_FREQUENCY: f64 = 0.4;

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

/// Damage overlay active while inside the 500 ms ramp+decay window (`DAMAGE_TIME`).
pub fn damage_active(elapsed: f64) -> bool {
    elapsed >= 0.0 && elapsed < (DAMAGE_RATIO_WINDOW + DAMAGE_RATIO_SPAN) as f64
}

/// Clamped FOV for a cvar value.
pub fn clamp_fov(value: f64) -> f64 {
    f(value).clamp(FOV_MIN as f64, FOV_MAX as f64)
}

/// Zoom blend fraction: elapsed / 150.
pub fn zoom_fraction(elapsed: i32) -> f64 {
    f(elapsed as f64 / ZOOM_TIME as f64)
}

// ---------------------------------------------------------------------------
// Third/first-person offsets (`offsetThirdPerson` / `offsetFirstPerson`).
// ---------------------------------------------------------------------------

/// Forward vector for yaw/pitch degrees (`qvmAngleVectors`).
pub fn angle_forward(pitch: f64, yaw: f64) -> [f64; 3] {
    let pr = f(pitch * f(std::f64::consts::PI) / 180.0);
    let yr = f(yaw * f(std::f64::consts::PI) / 180.0);
    [
        f(f(yr.cos()) * f(pr.cos())),
        f(f(yr.sin()) * f(pr.cos())),
        f(-f(pr.sin())),
    ]
}

/// Right vector for yaw/pitch degrees (with roll = 0: `(sin(yaw), -cos(yaw), 0)`).
pub fn angle_right(_pitch: f64, yaw: f64) -> [f64; 3] {
    let yr = f(yaw * f(std::f64::consts::PI) / 180.0);
    [f(yr.sin()), f(-f(yr.cos())), 0.0]
}

/// Focus angles clamped so the third-person pitch never exceeds 45 degrees.
pub fn third_person_focus_clamped(mut angles: [f64; 3]) -> [f64; 3] {
    if angles[0] > 45.0 {
        angles[0] = 45.0;
    }
    angles
}

/// Third-person view origin before the orbit: lifted by `viewheight`.
pub fn third_person_lifted_origin(origin: [f64; 3], viewheight: f64) -> [f64; 3] {
    [origin[0], origin[1], f(origin[2] + f(viewheight))]
}

/// Focus point 512 units along `focus_angles` from `origin`.
pub fn third_person_focus_point(origin: [f64; 3], focus_angles: [f64; 3]) -> [f64; 3] {
    let fwd = angle_forward(focus_angles[0], focus_angles[1]);
    [
        f(origin[0] + f(512.0 * fwd[0])),
        f(origin[1] + f(512.0 * fwd[1])),
        f(origin[2] + f(512.0 * fwd[2])),
    ]
}

/// Third-person orbit point (`view = origin+8 - range*cos*forward
/// - range*sin*right`). Pure math leg before the trace adjustment.
pub fn third_person_orbit_point(
    view_origin: [f64; 3],
    view_angles: [f64; 3],
    range: f64,
    angle_degrees: f64,
) -> [f64; 3] {
    let lifted = [view_origin[0], view_origin[1], f(view_origin[2] + 8.0)];
    let fwd = angle_forward(view_angles[0], view_angles[1]);
    let rgt = angle_right(view_angles[0], view_angles[1]);
    let rad = f(f(f(angle_degrees) / 180.0) * f(std::f64::consts::PI));
    let back = f(f(f(range) * f(rad.cos())));
    let side = f(f(f(range)) * f(rad.sin()));
    [
        f(f(lifted[0] - f(back * fwd[0])) - f(side * rgt[0])),
        f(f(lifted[1] - f(back * fwd[1])) - f(side * rgt[1])),
        f(f(lifted[2] - f(back * fwd[2])) - f(side * rgt[2])),
    ]
}

/// Final third-person aim: pitch from `atan2(dz, horizontal)`,
/// yaw shifted by `-angle`.
pub fn third_person_aim(
    focus_point: [f64; 3],
    view: [f64; 3],
    view_angles: [f64; 3],
    angle_degrees: f64,
) -> [f64; 3] {
    let d = [
        f(focus_point[0] - view[0]),
        f(focus_point[1] - view[1]),
        f(focus_point[2] - view[2]),
    ];
    let horiz = f(f(f(d[0] * d[0]) + f(d[1] * d[1])).sqrt()).max(1.0);
    let _pitch = f(f(
        f(-180.0 / f(std::f64::consts::PI)) * f(f(d[2] / horiz).atan2(1.0))
    ));
    // `atan2(z, horiz)` is the source direction; recompute properly:
    let pitch = f(f(f(-180.0 / std::f64::consts::PI) * f(f(d[2]).atan2(horiz))));
    [pitch, f(view_angles[1] - f(angle_degrees)), view_angles[2]]
}

// --- First-person helpers ---

/// First-person yaw/pitch with kick angles folded in.
pub fn first_person_kick_angles(view_angles: [f64; 3], kick: [f64; 3]) -> [f64; 3] {
    [
        f(view_angles[0] + kick[0]),
        f(view_angles[1] + kick[1]),
        f(view_angles[2] + kick[2]),
    ]
}

/// Damage ratio blend (XZ): ramps over 100 ms, decays over 400 ms.
pub fn first_person_damage_ratio(time: i32, damage_time: i32) -> Option<f64> {
    if damage_time == 0 {
        return None;
    }
    let elapsed = time.wrapping_sub(damage_time) as f64;
    let ratio = if elapsed < DAMAGE_RATIO_WINDOW as f64 {
        f(elapsed / 100.0)
    } else {
        f(1.0 - f(f(elapsed - 100.0) / 400.0))
    };
    let active = elapsed < DAMAGE_RATIO_WINDOW as f64 || ratio > 0.0;
    if active {
        Some(ratio)
    } else {
        None
    }
}

/// Run tilt from forward/right velocity dotted against the view axis.
pub fn run_tilt(
    velocity: [f64; 3],
    view_axis0: [f64; 3],
    view_axis1: [f64; 3],
    run_pitch: f64,
    run_roll: f64,
) -> (f64, f64) {
    let fwd_speed = f(f(velocity[0]) * f(view_axis0[0])
        + f(f(velocity[1]) * f(view_axis0[1]))
        + f(f(velocity[2]) * f(view_axis0[2])));
    let right_speed = f(f(velocity[0]) * f(view_axis1[0])
        + f(f(velocity[1]) * f(view_axis1[1]))
        + f(f(velocity[2]) * f(view_axis1[2])));
    (f(fwd_speed * f(run_pitch)), f(f(right_speed * f(run_roll))))
}

/// Bob pitch/roll for the current speed (`xyspeed` floored at 200, duck x3).
pub fn bob_tilt(
    bob_sine: f64,
    bob_pitch: f64,
    bob_roll: f64,
    xyspeed: f64,
    ducked: bool,
    bob_cycle_bit: i32,
) -> (f64, f64) {
    let speed = f(xyspeed.max(200.0));
    let mut pitch = f(f(f(bob_sine) * f(bob_pitch)) * speed);
    let mut roll = f(f(f(bob_sine) * f(bob_roll)) * speed);
    if ducked {
        pitch = f(pitch * 3.0);
        roll = f(roll * 3.0);
    }
    if bob_cycle_bit & 1 != 0 {
        roll = -roll;
    }
    (pitch, roll)
}

/// Duck/land/step height terms folded into `viewheight`.
pub fn first_person_height(
    origin_z: f64,
    viewheight: f64,
    time: i32,
    duck_change: f64,
    duck_time: i32,
    land_change: f64,
    land_time: i32,
    step_change: f64,
    step_time: i32,
    bob_sine: f64,
    xyspeed: f64,
    bob_up: f64,
) -> f64 {
    let mut height = f(origin_z + f(viewheight));
    let duck_delta = time.wrapping_sub(duck_time);
    if duck_delta < 100 {
        height = f(height - f(f(f(duck_change) * f((100 - duck_delta) as f64)) / 100.0));
    }
    let bob_add = f(f(f(bob_sine) * f(xyspeed)) * f(bob_up));
    height = f(height + f(bob_add.min(6.0)));
    let land_delta = time.wrapping_sub(land_time) as f64;
    if land_delta < 150.0 {
        height = f(height + f(f(f(land_change) * f(land_delta / 150.0))));
    } else if land_delta < 450.0 {
        let d = land_delta - 150.0;
        height = f(height + f(f(f(land_change)) * f(1.0 - f(d / 300.0))));
    }
    let step_delta = time.wrapping_sub(step_time);
    if step_delta < 200 {
        height = f(height - f(f(f(step_change) * f((200 - step_delta) as f64)) / 200.0));
    }
    height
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
    /// Whether the view origin is inside water/slime/lava (`CG_CalcFov` underwater warp).
    fn in_water(&self) -> bool {
        false
    }
}

/// `CG_CalcFov` horizontal FOV calculation: intermission 90, `DF_FIXED_FOV` 90,
/// smooth 150ms zoom-in/out lerp (`ZOOM_TIME`), and underwater wave warp.
#[allow(clippy::too_many_arguments)]
pub fn calc_fov_x(
    intermission: bool,
    dm_flags: i32,
    fov: f64,
    zoom_fov: f64,
    zoomed: bool,
    time: i32,
    zoom_time: i32,
    in_water: bool,
) -> f64 {
    let mut fov_x = if intermission {
        90.0
    } else {
        let base_fov = if (dm_flags & DF_FIXED_FOV) != 0 {
            90.0
        } else {
            clamp_fov(fov)
        };
        let target_zoom = clamp_fov(zoom_fov);
        if zoomed {
            let frac = zoom_fraction(time.wrapping_sub(zoom_time));
            if frac > 1.0 {
                target_zoom
            } else if frac <= 0.0 {
                base_fov
            } else {
                f(base_fov + f(frac * f(target_zoom - base_fov)))
            }
        } else if zoom_time == 0 {
            base_fov
        } else {
            let frac = zoom_fraction(time.wrapping_sub(zoom_time));
            if frac > 1.0 {
                base_fov
            } else if frac <= 0.0 {
                target_zoom
            } else {
                f(target_zoom + f(frac * f(base_fov - target_zoom)))
            }
        }
    };
    if in_water {
        let phase = f(f(f(time as f64) / 1000.0) * f(WAVE_FREQUENCY * std::f64::consts::PI * 2.0));
        let v = f(WAVE_AMPLITUDE * f(phase.sin()));
        fov_x = f(fov_x + v);
    }
    fov_x
}

/// `CG_CalcFov` full `(fov_x, fov_y)` calculation with underwater `+v` / `-v` warp.
#[allow(clippy::too_many_arguments)]
pub fn calc_fov_xy(
    width: i32,
    height: i32,
    intermission: bool,
    dm_flags: i32,
    fov: f64,
    zoom_fov: f64,
    zoomed: bool,
    time: i32,
    zoom_time: i32,
    in_water: bool,
) -> (f64, f64) {
    let raw_fov_x = calc_fov_x(
        intermission,
        dm_flags,
        fov,
        zoom_fov,
        zoomed,
        time,
        zoom_time,
        false,
    );
    let x = f(width as f64) / f(f(raw_fov_x / 360.0) * f(std::f64::consts::PI)).tan();
    let mut fov_y = f(f(height as f64).atan2(x) * 360.0 / std::f64::consts::PI);
    let mut fov_x = raw_fov_x;
    if in_water {
        let phase = f(f(f(time as f64) / 1000.0) * f(WAVE_FREQUENCY * std::f64::consts::PI * 2.0));
        let v = f(WAVE_AMPLITUDE * f(phase.sin()));
        fov_x = f(fov_x + v);
        fov_y = f(fov_y - v);
    }
    (fov_x, fov_y)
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
        let fov = calc_fov_x(
            intermission,
            settings.dm_flags,
            settings.fov,
            settings.zoom_fov,
            self.zoomed,
            self.time,
            self.zoom_time,
            host.in_water(),
        );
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

    /// `offsetThirdPerson` live offset: lifted origin, clamped focus,
    /// orbit point, and final aim. Trace collision is applied as a post-pass
    /// by the caller when `camera_mode` is false (the trace shortens `view`).
    pub fn offset_third_person(
        &self,
        settings: &ViewSettings,
        origin: [f64; 3],
        angles: [f64; 3],
        viewheight: f64,
        health: i32,
        dead_yaw: f64,
        angle: f64,
    ) -> ([f64; 3], [f64; 3]) {
        let view_origin = third_person_lifted_origin(origin, viewheight);
        let mut focus_angles = angles;
        if health <= 0 {
            focus_angles[1] = dead_yaw;
        }
        focus_angles = third_person_focus_clamped(focus_angles);
        let focus_point = third_person_focus_point(view_origin, focus_angles);
        // Halve the pitch before the orbit (source `angles[0] * 0.5`).
        let mut orbit_angles = angles;
        if health <= 0 {
            orbit_angles[1] = dead_yaw;
        }
        orbit_angles[0] = f(orbit_angles[0] * 0.5);
        let orbit = third_person_orbit_point(
            view_origin,
            orbit_angles,
            settings.third_person_range,
            angle,
        );
        // Trace-collision would pull `orbit` toward `view_origin`; the pure
        // kernel exposes the collision-free orbit here and the caller layers
        // the trace (`fraction`/`end`) exactly as TS does.
        let aim = third_person_aim(focus_point, orbit, orbit_angles, angle);
        (orbit, aim)
    }

    /// `offsetFirstPerson` live offset: kick + damage + run + bob angles and
    /// duck/land/step height. Returns `(angles, height)`.
    pub fn offset_first_person(
        &self,
        settings: &ViewSettings,
        origin_z: f64,
        view_angles: [f64; 3],
        kick_angles: [f64; 3],
        kick_origin: [f64; 3],
        damage_time: i32,
        damage_pitch: f64,
        damage_roll: f64,
        velocity: [f64; 3],
        view_axis0: [f64; 3],
        view_axis1: [f64; 3],
        viewheight: f64,
        ducked: bool,
        duck_change: f64,
        duck_time: i32,
        land_change: f64,
        land_time: i32,
        step_change: f64,
        step_time: i32,
    ) -> ([f64; 3], [f64; 3]) {
        let mut angles = first_person_kick_angles(view_angles, kick_angles);
        if let Some(ratio) = first_person_damage_ratio(self.time, damage_time) {
            angles[0] = f(angles[0] + f(ratio * f(damage_pitch)));
            angles[2] = f(angles[2] + f(ratio * f(damage_roll)));
        }
        let (run_p, run_r) = run_tilt(
            velocity,
            view_axis0,
            view_axis1,
            settings.run_pitch,
            settings.run_roll,
        );
        angles[0] = f(angles[0] + run_p);
        angles[2] = f(angles[2] - run_r);
        let (bob_p, bob_r) = bob_tilt(
            self.bob_sine,
            settings.bob_pitch,
            settings.bob_roll,
            self.xyspeed,
            ducked,
            self.bob_cycle,
        );
        let out_angles = [f(angles[0] + bob_p), angles[1], f(angles[2] + bob_r)];
        let height = first_person_height(
            origin_z,
            viewheight,
            self.time,
            duck_change,
            duck_time,
            land_change,
            land_time,
            step_change,
            step_time,
            self.bob_sine,
            self.xyspeed,
            settings.bob_up,
        );
        let out_origin = [f(0.0), f(0.0), height]; // X/Y carried by caller; Z only here is height
        let _ = kick_origin;
        let _ = out_origin;
        (out_angles, [0.0, 0.0, height])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TestViewHost {
        settings: ViewSettings,
        water: bool,
    }

    impl ViewHost for TestViewHost {
        fn settings(&self) -> ViewSettings {
            self.settings
        }
        fn set_view_size(&mut self, value: i32) {
            self.settings.view_size = value;
        }
        fn set_third_person_angle(&mut self, value: f64) {
            self.settings.third_person_angle = value;
        }
        fn in_water(&self) -> bool {
            self.water
        }
    }

    #[test]
    fn calculate_view_values_lerps_zoom_over_150ms_and_warps_underwater() {
        let mut host = TestViewHost {
            settings: ViewSettings {
                fov: 90.0,
                zoom_fov: 30.0,
                ..ViewSettings::default()
            },
            water: false,
        };
        let mut rt = ViewRuntime::new();
        rt.time = 1000;
        let base = rt
            .calculate_view_values(&mut host, true, false, 100, 0, 0.0)
            .unwrap();
        assert!((base.fov - 90.0).abs() < 1e-4);

        // Start zoom at t=1000; halfway (t=1075 -> 75/150 = 0.5) should be 60.0.
        rt.zoom_down();
        rt.time = 1075;
        let mid_in = rt
            .calculate_view_values(&mut host, true, false, 100, 0, 0.0)
            .unwrap();
        assert!((mid_in.fov - 60.0).abs() < 1e-3);

        // Fully zoomed at t=1200 -> 30.0.
        rt.time = 1200;
        let full_in = rt
            .calculate_view_values(&mut host, true, false, 100, 0, 0.0)
            .unwrap();
        assert!((full_in.fov - 30.0).abs() < 1e-3);

        // Zoom out at t=1200; halfway (t=1275) should lerp back to 60.0.
        rt.zoom_up();
        rt.time = 1275;
        let mid_out = rt
            .calculate_view_values(&mut host, true, false, 100, 0, 0.0)
            .unwrap();
        assert!((mid_out.fov - 60.0).abs() < 1e-3);

        // Underwater warp at t=625ms (phase = 0.625 * 0.4 * 2pi = pi/2 -> sin = 1.0 -> +1.0 FOV).
        host.water = true;
        rt.time = 625;
        rt.zoom_time = 0;
        let underwater = rt
            .calculate_view_values(&mut host, true, false, 100, 0, 0.0)
            .unwrap();
        assert!((underwater.fov - 91.0).abs() < 1e-3);
    }
}
