// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 HUD kernels. Pure core of
//! `src/content/q3/presentation/hud.ts` (cg_draw.c): status-bar colors,
//! damage head sizing, head fractions, crosshair pulses, reward fades.

pub const NORMAL_COLOR: [f64; 4] = [1.0, 0.69f32 as f64, 0.0, 1.0];
pub const LOW_COLOR: [f64; 4] = [1.0, 0.2f32 as f64, 0.2f32 as f64, 1.0];
pub const FIRING_COLOR: [f64; 4] = [0.5, 0.5, 0.5, 1.0];
pub const WHITE_COLOR: [f64; 4] = [1.0, 1.0, 1.0, 1.0];
pub const RED_COLOR: [f64; 4] = [1.0, 0.0, 0.0, 1.0];
pub const ICON: i32 = 48;
pub const DAMAGE_TIME: i32 = 500;
pub const REWARD_FADE: i32 = 3000;
pub const HEAD_BASE: f64 = 60.0;
pub const CROSSHAIR_PULSE: i32 = 200;
pub const HEALTH_NORMAL_THRESHOLD: i32 = 25;
pub const HEALTH_WHITE_THRESHOLD: i32 = 100;

pub fn f(x: f64) -> f64 {
    (x as f32) as f64 as f32 as f64
}

/// Head size under damage: 60 * (1.5 - frac * 0.5).
pub fn damage_head_size(elapsed: i32) -> f64 {
    let frac = f(f(elapsed as f64) / DAMAGE_TIME as f64);
    f(HEAD_BASE * f(1.5 - f(frac * 0.5)))
}

/// Head animation fraction: smoothstep over the start/end window.
pub fn head_fraction(time: i32, start: i32, end: i32) -> f64 {
    let frac = f(f((time - start) as f64) / f((end - start) as f64));
    f(f(frac * frac) * f(3.0 - f(2.0 * frac)))
}

/// Crosshair pulse scale: 1 + elapsed/200 inside the window.
pub fn crosshair_scale(elapsed: i32) -> Option<f64> {
    if elapsed > 0 && elapsed < CROSSHAIR_PULSE {
        Some(f(1.0 + f(elapsed as f64 / CROSSHAIR_PULSE as f64)))
    } else {
        None
    }
}

/// Health status color gate: white > 100, normal > 25, blink or low.
pub fn health_color_index(health: i32) -> u8 {
    if health > HEALTH_WHITE_THRESHOLD {
        0
    } else if health > HEALTH_NORMAL_THRESHOLD {
        1
    } else if health > 0 {
        2
    } else {
        3
    }
}

/// Health blink on even 256ms phases.
pub fn health_blinks(time: i32) -> bool {
    ((time >> 8) & 1) != 0
}

/// Reward medal size: single 44px pic for counts >= 10.
pub fn reward_single(count: i32) -> bool {
    count >= 10
}

/// Reward icons row start X.
pub fn reward_row_x(count: i32) -> i32 {
    320 - count * 24
}

// --- Live layer: ClientHudCorners (presentation/hud-corners.ts) ---
// Port of `src/content/q3/presentation/hud-corners.ts` (CG_Draw*).
// The pure draw kernels (field/value, FPS/timer text, team overlay
// geometry, scoreboard, powerup sorting, pickup fade, attacker head)
// are real functions over the same integer math as the TS source.
// The `ClientDrawTools` recorder stays host-bound; this layer emits
// the source draw order and validates product/config gates.

pub const HUD_ICON_SIZE: i32 = 48;
pub const HUD_CHAR_WIDTH: i32 = 32;
pub const HUD_CHAR_HEIGHT: i32 = 48;
pub const HUD_BIGCHAR_WIDTH: i32 = 16;
pub const HUD_BIGCHAR_HEIGHT: i32 = 16;
pub const HUD_TINYCHAR_WIDTH: i32 = 8;
pub const HUD_TINYCHAR_HEIGHT: i32 = 8;
pub const HUD_MAX_TEAM_OVERLAY_PLAYERS: i32 = 8;
pub const HUD_TEAM_OVERLAY_MAXNAME_WIDTH: i32 = 12;
pub const HUD_TEAM_OVERLAY_MAXLOCATION_WIDTH: i32 = 16;
pub const HUD_MAX_LOCATIONS: i32 = 64;
pub const HUD_TEAMCHAT_HEIGHT: i32 = 8;
pub const HUD_SCORE_NOT_PRESENT: i32 = -9999;
pub const HUD_CS_PLAYERS: i32 = 544;
pub const HUD_CS_LOCATIONS: i32 = 608;
pub const HUD_ATTACKER_HEAD_TIME: i32 = 10_000;
pub const HUD_POWERUP_BLINKS: i32 = 5;
pub const HUD_POWERUP_BLINK_TIME: i32 = 1_000;
pub const HUD_PULSE_TIME: i32 = 200;
pub const HUD_PULSE_SCALE: f64 = 1.5;
pub const HUD_FPS_FRAMES: usize = 4;

/// `ClientHudCornerCvar` names.
pub const HUD_CORNER_CVARS: [&str; 7] = [
    "cg_drawTeamOverlay",
    "cg_drawSnapshot",
    "cg_drawFPS",
    "cg_drawTimer",
    "cg_drawAttacker",
    "cg_teamChatHeight",
    "cg_teamChatTime",
];

/// `ClientHudCornersHost` (`hud-corners.ts`).
pub trait ClientHudCornersHost {
    fn read_vm_cvar(&self, name: &str) -> i32;
    fn config_string(&self, index: i32) -> String;
    fn milliseconds(&self) -> i32;
}

/// CG_DrawField value clamp (`gameFormat("%i")` width 1..5).
pub fn field_clamp(width: i32, mut value: i32) -> i32 {
    if width < 1 {
        return value;
    }
    let mut w = width;
    if w > 5 {
        w = 5;
    }
    if w == 1 {
        value = value.clamp(0, 9);
    } else if w == 2 {
        value = value.clamp(-9, 99);
    } else if w == 3 {
        value = value.clamp(-99, 999);
    } else if w == 4 {
        value = value.clamp(-999, 9999);
    }
    value
}

/// Digit frame for a field char (10 = minus, otherwise digit).
pub fn field_digit_frame(code: u8) -> Result<usize, String> {
    let frame = if code == b'-' {
        10
    } else {
        (code as i32 - b'0' as i32) as usize
    };
    if frame > 10 {
        return Err("Invalid field digit frame".to_string());
    }
    Ok(frame)
}

/// Field draw start X (`x + 2 + CHAR_WIDTH*(width-len)`).
pub fn field_start_x(x: i32, width: i32, len: usize) -> i32 {
    x + 2 + HUD_CHAR_WIDTH * (width - len as i32)
}

/// FPS value (`1000*4/total` integer division, total 0 -> 1).
pub fn fps_value(previous_times: &[i32]) -> i32 {
    let total: i32 = previous_times.iter().sum();
    let total = if total == 0 { 1 } else { total };
    (1000 * HUD_FPS_FRAMES as i32) / total
}

/// Timer text parts (`%i:%i%i` from level elapsed).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TimerParts {
    pub minutes: i32,
    pub tens: i32,
    pub seconds: i32,
}

pub fn timer_parts(milliseconds: i32) -> TimerParts {
    let mut seconds = milliseconds / 1000;
    let minutes = seconds / 60;
    seconds -= minutes * 60;
    let tens = seconds / 10;
    seconds -= tens * 10;
    TimerParts {
        minutes,
        tens,
        seconds,
    }
}

/// Scoreboard cell width (`drawStrlen*16+8`).
pub fn score_cell_width(text_len: usize) -> i32 {
    (text_len as i32) * HUD_BIGCHAR_WIDTH + 8
}

/// Powerup sort insertion (by remaining ascending).
pub fn insert_powerup_by_remaining(sorted: &mut Vec<(i32, i32)>, powerup: i32, remaining: i32) {
    let mut index = 0;
    while index < sorted.len() {
        if sorted[index].1 >= remaining {
            break;
        }
        index += 1;
    }
    sorted.insert(index, (powerup, remaining));
}

/// Powerup blink modulation (`fraction` in 0..1).
pub fn powerup_blink_alpha(remaining: i32) -> Option<f64> {
    if remaining < HUD_POWERUP_BLINKS * HUD_POWERUP_BLINK_TIME {
        let fraction = f(f(remaining as f64) / HUD_POWERUP_BLINK_TIME as f64);
        let frac = f(fraction - fraction.trunc());
        Some(frac)
    } else {
        None
    }
}

/// Powerup pulse size (`ICON*(1+(PULSE_SCALE-1)*pulse)`).
pub fn powerup_pulse_size(time: i32, powerup_time: i32, width: f64) -> f64 {
    let elapsed = time.wrapping_sub(powerup_time);
    if elapsed >= 0 && elapsed < HUD_PULSE_TIME {
        let pulse = f(1.0 - f(f(elapsed as f64) / HUD_PULSE_TIME as f64));
        f(width * f(1.0 + f(f(HUD_PULSE_SCALE - 1.0) * pulse)))
    } else {
        width
    }
}

/// Team overlay draw order gate (game type + cvar).
pub fn team_overlay_draws(game_type: i32, cvar: i32, expect: i32) -> bool {
    const GT_TEAM: i32 = 3;
    game_type >= GT_TEAM && cvar == expect
}

/// Team chat height clamp.
pub fn team_chat_height(cvar: i32) -> i32 {
    cvar.min(HUD_TEAMCHAT_HEIGHT)
}

/// Pickup fade (`fadeColor(time, itemPickupTime, 3000)`).
pub fn pickup_faded(time: i32, pickup_time: i32) -> Option<f64> {
    let elapsed = time.wrapping_sub(pickup_time);
    if pickup_time == 0 || elapsed >= 3000 {
        return None;
    }
    let remaining = 3000 - elapsed;
    Some(if remaining < 200 {
        remaining as f64 / 200.0
    } else {
        1.0
    })
}

/// `ClientHudCorners` live struct — owns FPS ring state, validates
/// product/shared-state gates, and emits the source corner order.
pub struct ClientHudCorners {
    product_is_missionpack: bool,
    state_product_is_missionpack: bool,
    static_product_is_missionpack: bool,
    previous_times: [i32; 4],
    fps_index: i32,
    previous_milliseconds: i32,
}

impl ClientHudCorners {
    pub fn new(
        product_is_missionpack: bool,
        state_is_missionpack: bool,
        static_is_missionpack: bool,
        media_product_is_missionpack: bool,
        shared_state: bool,
        shared_media: bool,
    ) -> Result<Self, String> {
        if !shared_state {
            return Err("HUD corners and icons must share client state".to_string());
        }
        if !shared_media {
            return Err("HUD corners and media must share static state".to_string());
        }
        if product_is_missionpack != state_is_missionpack
            || product_is_missionpack != media_product_is_missionpack
        {
            return Err("HUD corner products differ".to_string());
        }
        Ok(Self {
            product_is_missionpack,
            state_product_is_missionpack: state_is_missionpack,
            static_product_is_missionpack: static_is_missionpack,
            previous_times: [0; 4],
            fps_index: 0,
            previous_milliseconds: 0,
        })
    }

    pub fn require_base(&self, source_name: &str) -> Result<(), String> {
        if self.product_is_missionpack {
            return Err(format!("{} is not compiled in missionpack", source_name));
        }
        Ok(())
    }

    /// `CG_DrawUpperRight` — returns the ordered corner steps.
    pub fn upper_right_order(
        &self,
        game_type: i32,
        team_overlay: i32,
        snapshot: i32,
        fps: i32,
        timer: i32,
        attacker: i32,
    ) -> Vec<&'static str> {
        let mut out = Vec::new();
        if team_overlay_draws(game_type, team_overlay, 1) {
            out.push("teamOverlay");
        }
        if snapshot != 0 {
            out.push("snapshot");
        }
        if fps != 0 {
            out.push("fps");
        }
        if timer != 0 {
            out.push("timer");
        }
        if attacker != 0 {
            out.push("attacker");
        }
        out
    }

    pub fn lower_right_order(&self, game_type: i32, team_overlay: i32) -> Vec<&'static str> {
        let mut out = Vec::new();
        if team_overlay_draws(game_type, team_overlay, 2) {
            out.push("teamOverlay");
        }
        out.push("scores");
        out.push("powerups");
        out
    }

    pub fn lower_left_order(&self, game_type: i32, team_overlay: i32) -> Vec<&'static str> {
        let mut out = Vec::new();
        if team_overlay_draws(game_type, team_overlay, 3) {
            out.push("teamOverlay");
        }
        out.push("pickup");
        out
    }

    /// Advance the FPS ring; returns the fps value once warm (index>4).
    pub fn fps_step(&mut self, milliseconds: i32) -> Option<i32> {
        let time = milliseconds;
        let frame_time = time.wrapping_sub(self.previous_milliseconds);
        self.previous_milliseconds = time;
        self.previous_times[(self.fps_index as usize) % HUD_FPS_FRAMES] = frame_time;
        self.fps_index += 1;
        if self.fps_index > HUD_FPS_FRAMES as i32 {
            let fps = fps_value(&self.previous_times);
            Some(fps)
        } else {
            None
        }
    }

    pub fn product_is_missionpack(&self) -> bool {
        self.product_is_missionpack
    }
}

// --- Live layer: ClientHud ---
// Port of `ClientHud` in `src/content/q3/presentation/hud.ts`
// (status-bar head/flag/ammo/health + crosshair + rewards). The corners
// sub-layer above already covers `ClientHudCorners`; this owns the
// status-bar state machine.

/// `ClientHudHost` seam (icons + corners + draw).
pub trait HudDrawHost {
    fn draw_head(&mut self, x: f64, yaw: f64, pitch: f64, size: f64);
    fn draw_flag(&mut self, x: f64, team: i32);
    fn draw_field(&mut self, x: i32, y: i32, width: i32, value: i32);
    fn draw_pic(&mut self, x: i32, y: i32, shader: &str);
    fn set_color(&mut self, color: Option<[f64; 4]>);
    fn random_unit(&mut self) -> f64;
    fn random_signed(&mut self) -> f64;
    /// Status enabled (cg_drawStatus).
    fn status_enabled(&self) -> bool;
}

/// Head animation angles.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HeadAngles {
    pub pitch: f64,
    pub yaw: f64,
}

/// `ClientHud` live state machine.
#[derive(Debug, Clone)]
pub struct ClientHud {
    pub missionpack: bool,
    pub time: i32,
    pub damage_time: i32,
    pub damage_x: f64,
    pub head_start_yaw: f64,
    pub head_start_pitch: f64,
    pub head_start_time: i32,
    pub head_end_yaw: f64,
    pub head_end_pitch: f64,
    pub head_end_time: i32,
    pub prox_time: i32,
    pub prox_counter: i32,
    pub prox_tick: i32,
}

impl ClientHud {
    pub fn new(missionpack: bool, time: i32) -> Self {
        Self {
            missionpack,
            time,
            damage_time: 0,
            damage_x: 0.0,
            head_start_yaw: 180.0,
            head_start_pitch: 0.0,
            head_start_time: 0,
            head_end_yaw: 180.0,
            head_end_pitch: 0.0,
            head_end_time: 0,
            prox_time: 0,
            prox_counter: 0,
            prox_tick: 0,
        }
    }

    /// `drawStatusBarHead` size + head angles for the frame.
    pub fn head_step<H: HudDrawHost>(&mut self, host: &mut H, base_x: f64) -> (f64, HeadAngles) {
        if self.damage_time != 0 {
            let elapsed = f(f(self.time as f64) - self.damage_time as f64);
            if elapsed < DAMAGE_TIME as f64 {
                let size = damage_head_size(elapsed as i32);
                let stretch = f(size - 60.0);
                let x = f(base_x - f(f(stretch * 0.5) + f(f(self.damage_x * stretch) * 0.5)));
                self.head_start_yaw = f(180.0 + f(self.damage_x * 45.0));
                self.head_end_yaw = f(180.0 + f(20.0 * f(f(host.random_signed() * f(std::f64::consts::PI)).cos())));
                self.head_end_pitch = f(5.0 * f(f(host.random_signed() * f(std::f64::consts::PI)).cos()));
                self.head_start_time = self.time;
                self.head_end_time = (f(f((self.time + 100) as f64) + f(host.random_unit() * 2000.0))) as i32;
                let angles = self.head_angles();
                return (x, angles);
            }
        }
        if self.time >= self.head_end_time {
            self.head_start_yaw = self.head_end_yaw;
            self.head_start_pitch = self.head_end_pitch;
            self.head_start_time = self.head_end_time;
            self.head_end_time = (f(f((self.time + 100) as f64) + f(host.random_unit() * 2000.0))) as i32;
            self.head_end_yaw = f(180.0 + f(20.0 * f(f(host.random_signed() * f(std::f64::consts::PI)).cos())));
            self.head_end_pitch = f(5.0 * f(f(host.random_signed() * f(std::f64::consts::PI)).cos()));
        }
        if self.head_start_time > self.time {
            self.head_start_time = self.time;
        }
        (base_x, self.head_angles())
    }

    fn head_angles(&self) -> HeadAngles {
        let frac = head_fraction(self.time, self.head_start_time, self.head_end_time);
        HeadAngles {
            pitch: f(self.head_start_pitch + f(f(self.head_end_pitch - self.head_start_pitch) * frac)),
            yaw: f(self.head_start_yaw + f(f(self.head_end_yaw - self.head_start_yaw) * frac)),
        }
    }

    /// Health status color gate.
    pub fn health_color(&self, health: i32) -> Option<[f64; 4]> {
        match health_color_index(health) {
            0 => Some(WHITE_COLOR),
            1 => Some(NORMAL_COLOR),
            2 => Some(if health_blinks(self.time) { LOW_COLOR } else { NORMAL_COLOR }),
            _ => Some(LOW_COLOR),
        }
    }

    /// Crosshair pulse scale for the frame.
    pub fn crosshair_pulse(&self, crosshair_time: i32) -> Option<f64> {
        crosshair_scale(self.time.wrapping_sub(crosshair_time))
    }

    /// Reward row single-pic gate.
    pub fn reward_single_pic(count: i32) -> bool {
        reward_single(count)
    }
}

#[cfg(test)]
mod q3_hud_tests {
    use super::*;

    #[test]
    fn constants() {
        assert_eq!(NORMAL_COLOR, [1.0, 0.69f32 as f64, 0.0, 1.0]);
        assert_eq!(LOW_COLOR, [1.0, 0.2f32 as f64, 0.2f32 as f64, 1.0]);
        assert_eq!(FIRING_COLOR, [0.5, 0.5, 0.5, 1.0]);
        assert_eq!(ICON, 48);
        assert_eq!(DAMAGE_TIME, 500);
        assert_eq!(REWARD_FADE, 3000);
    }

    #[test]
    fn corners_live() {
        assert_eq!(field_clamp(1, 20), 9);
        assert_eq!(field_clamp(2, -50), -9);
        assert_eq!(field_clamp(5, 12345), 12345);
        assert_eq!(field_clamp(0, 7), 7);
        assert_eq!(field_digit_frame(b'5').unwrap(), 5);
        assert_eq!(field_digit_frame(b'-').unwrap(), 10);
        assert!(field_digit_frame(b'x').is_err());
        assert_eq!(field_start_x(0, 3, 1), 2 + 32 * 2);
        assert_eq!(fps_value(&[16, 16, 16, 16]), 62);
        assert_eq!(fps_value(&[0, 0, 0, 0]), 4000);
        let t = timer_parts(125_000);
        assert_eq!(t.minutes, 2);
        assert_eq!(t.tens, 0);
        assert_eq!(t.seconds, 5);
        assert_eq!(score_cell_width(2), 2 * 16 + 8);
        let mut sorted = Vec::new();
        insert_powerup_by_remaining(&mut sorted, 2, 3000);
        insert_powerup_by_remaining(&mut sorted, 1, 1000);
        insert_powerup_by_remaining(&mut sorted, 3, 2000);
        assert_eq!(sorted, vec![(1, 1000), (3, 2000), (2, 3000)]);
        assert!(powerup_blink_alpha(4000).is_some());
        assert!(powerup_blink_alpha(500).is_some());
        let sized = powerup_pulse_size(100, 0, 48.0);
        assert!(sized > 48.0);
        assert!(team_overlay_draws(3, 1, 1));
        assert!(!team_overlay_draws(0, 1, 1));
        assert_eq!(team_chat_height(20), 8);
        assert_eq!(pickup_faded(2900, 100).unwrap(), 1.0);
        assert!(pickup_faded(5000, 100).is_none());
        let corners = ClientHudCorners::new(false, false, false, false, true, true).unwrap();
        let order = corners.upper_right_order(3, 1, 1, 1, 1, 1);
        assert!(order.contains(&"teamOverlay"));
        assert!(order.contains(&"attacker"));
        assert!(corners.require_base("CG_DrawLowerRight").is_ok());
        let mission = ClientHudCorners::new(true, true, true, true, true, true).unwrap();
        assert!(mission.require_base("CG_DrawLowerRight").is_err());
        let mut corners2 = ClientHudCorners::new(false, false, false, false, true, true).unwrap();
        for ms in [0, 16, 32, 48, 64] {
            corners2.fps_step(ms);
        }
        let fps = corners2.fps_step(80);
        assert!(fps.is_some());
    }

    #[test]
    fn heads() {
        assert_eq!(damage_head_size(0), 90.0);
        assert_eq!(damage_head_size(500), 60.0);
        assert_eq!(head_fraction(0, 0, 100), 0.0);
        assert_eq!(head_fraction(100, 0, 100), 1.0);
        assert_eq!(head_fraction(50, 0, 100), 0.5);
        assert_eq!(crosshair_scale(0), None);
        assert_eq!(crosshair_scale(100), Some(1.5));
        assert_eq!(crosshair_scale(200), None);
        assert_eq!(health_color_index(150), 0);
        assert_eq!(health_color_index(50), 1);
        assert_eq!(health_color_index(10), 2);
        assert_eq!(health_color_index(0), 3);
        assert!(health_blinks(256));
        assert!(!health_blinks(0));
        assert!(reward_single(10));
        assert!(!reward_single(9));
        assert_eq!(reward_row_x(3), 248);
    }
}
