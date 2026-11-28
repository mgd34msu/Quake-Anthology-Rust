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
    if (0..HUD_PULSE_TIME).contains(&elapsed) {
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

    pub fn state_product_is_missionpack(&self) -> bool {
        self.state_product_is_missionpack
    }

    pub fn static_product_is_missionpack(&self) -> bool {
        self.static_product_is_missionpack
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
                self.head_end_yaw = f(
                    180.0 + f(20.0 * f(f(host.random_signed() * f(std::f64::consts::PI)).cos()))
                );
                self.head_end_pitch =
                    f(5.0 * f(f(host.random_signed() * f(std::f64::consts::PI)).cos()));
                self.head_start_time = self.time;
                self.head_end_time =
                    (f(f((self.time + 100) as f64) + f(host.random_unit() * 2000.0))) as i32;
                let angles = self.head_angles();
                return (x, angles);
            }
        }
        if self.time >= self.head_end_time {
            self.head_start_yaw = self.head_end_yaw;
            self.head_start_pitch = self.head_end_pitch;
            self.head_start_time = self.head_end_time;
            self.head_end_time =
                (f(f((self.time + 100) as f64) + f(host.random_unit() * 2000.0))) as i32;
            self.head_end_yaw =
                f(180.0 + f(20.0 * f(f(host.random_signed() * f(std::f64::consts::PI)).cos())));
            self.head_end_pitch =
                f(5.0 * f(f(host.random_signed() * f(std::f64::consts::PI)).cos()));
        }
        if self.head_start_time > self.time {
            self.head_start_time = self.time;
        }
        (base_x, self.head_angles())
    }

    fn head_angles(&self) -> HeadAngles {
        let frac = head_fraction(self.time, self.head_start_time, self.head_end_time);
        HeadAngles {
            pitch: f(
                self.head_start_pitch + f(f(self.head_end_pitch - self.head_start_pitch) * frac)
            ),
            yaw: f(self.head_start_yaw + f(f(self.head_end_yaw - self.head_start_yaw) * frac)),
        }
    }

    /// Health status color gate.
    pub fn health_color(&self, health: i32) -> Option<[f64; 4]> {
        match health_color_index(health) {
            0 => Some(WHITE_COLOR),
            1 => Some(NORMAL_COLOR),
            2 => Some(if health_blinks(self.time) {
                LOW_COLOR
            } else {
                NORMAL_COLOR
            }),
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

// --- Live layer: ClientHudHost (presentation/hud.ts) ---
// Port of `ClientHudHost`, `ClientHudVariant` and the `ClientHud`
// host-loop dispatch (`draw2D` plus the per-step gates) in
// `src/content/q3/presentation/hud.ts` (cg_draw.c). Sibling live pattern
// (trait host seam + returned plan structs, e.g. `q3_weapons.rs`
// `RegisteredWeaponEffects`, `q3_players.rs` `ClientInfoHost` /
// `PlayerPresentationHost`): this section is the seam and the ordering;
// the kernels above (head sizing, health colors, crosshair pulses,
// reward rows, corner orders) and the sub-services in `q3_draw_icons`,
// `q3_draw_status`, `q3_prediction` and `q3_weapons` stay where they are
// and are reused, not duplicated.
//
// Host remainder (never faked here): the actual 2D pixels for the
// status bar, crosshair, reward row, holdable item and 3D icon models,
// the prediction trace and collision queries, weapon/registry media
// registration, mission menus, fonts, scoreboard queries and the
// `GameRandom` / `PcmSound` lifetimes all run host-side behind the
// `ClientHudHost` named callbacks below. The pure halves (product and
// sharing validation, `draw2D` step order, spectator/vote/follow/text
// placement and countdown math) are real code below.
//
// TS type mapping notes:
// * `PcmSound | null` is carried as `Option<String>` asset path, as
//   `q3_frame_audio::ClientFrameAudioHost` does (sound keys such as
//   `"talkSound"` / `"count1Sound"`, channel 6 for votes, 7 for
//   countdowns).
// * `CvarSnapshot` is carried as `(integer, numeric)` from
//   `read_vm_cvar`, matching `Q3FrameHost::read_vm_cvar`.
// * `ClientHudCvar` names already exist as
//   `q3_config::CLIENT_HUD_CVARS` (13 entries, `hud.ts`); this layer
//   reuses that table via `hud_cvars()` and never redefines it.
// * `fadeColor` for rewards already exists as
//   `q3_draw_tools::fade_color` (and the 3000 ms gate as `pickup_faded`
//   here); `draw_strlen` already exists in `q3_draw_tools`.
//   `PM_INTERMISSION`, `TEAM_SPECTATOR`, the `GameType` / `Team`
//   ordinals and `MoveFlags::FOLLOW` are reused from `q3_match` /
//   `q3_definitions` / `q3_commands` by fully-qualified path instead of
//   new constants. `Powerup::PW_INVIS` has no crate constant, so
//   `HUD_PW_INVIS` below is the one minimal addition (value 4,
//   `movement/q3/constants.ts`).

/// `ClientHudCvar` table reuse: the canonical 13 names from
/// `q3_config::CLIENT_HUD_CVARS` (`hud.ts`), re-exported by reference.
pub fn hud_cvars() -> &'static [&'static str] {
    crate::q3_config::CLIENT_HUD_CVARS
}

/// `enabled(name)` for a HUD cvar: the integer value is non-zero.
pub fn hud_cvar_enabled(read: (i32, f64)) -> bool {
    read.0 != 0
}

/// `ClientHudVariant` (`hud.ts`): baseq3 scoreboard or missionpack
/// fonts + menus.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClientHudVariant {
    Baseq3,
    Missionpack,
}

impl ClientHudVariant {
    /// `kind` string (`"baseq3"` / `"missionpack"`).
    pub fn kind(self) -> &'static str {
        match self {
            ClientHudVariant::Baseq3 => "baseq3",
            ClientHudVariant::Missionpack => "missionpack",
        }
    }

    pub fn is_missionpack(self) -> bool {
        self == ClientHudVariant::Missionpack
    }

    /// `baseOnly(operation)`: baseq3 builds only.
    pub fn require_base(self, operation: &str) -> Result<(), String> {
        if self != ClientHudVariant::Baseq3 {
            return Err(format!(
                "{} is excluded from the missionpack build",
                operation
            ));
        }
        Ok(())
    }

    /// Missionpack-only gate (prox warning, timed menus).
    pub fn require_missionpack(self, operation: &str) -> Result<(), String> {
        if self != ClientHudVariant::Missionpack {
            return Err(format!("{} is excluded from the baseq3 build", operation));
        }
        Ok(())
    }
}

/// Constructor product gate: the variant kind, the cgame state product
/// and the static-state product must agree (TS first constructor throw).
pub fn check_hud_products(
    variant: ClientHudVariant,
    state_is_missionpack: bool,
    static_is_missionpack: bool,
) -> Result<(), String> {
    let flags = (
        variant.is_missionpack(),
        state_is_missionpack,
        static_is_missionpack,
    );
    let (v, s, st) = flags;
    if v != s || s != st {
        return Err(
            "HUD services must share canonical cgame state, drawing and weapon media".to_string(),
        );
    }
    Ok(())
}

/// Baseq3 scoreboard sharing gate (TS second constructor throw).
pub fn check_hud_scoreboard(shared: bool) -> Result<(), String> {
    if !shared {
        return Err("HUD scoreboard must share canonical drawing and state".to_string());
    }
    Ok(())
}

/// Missionpack font gate (TS third constructor throw).
pub fn check_hud_missionpack_fonts(
    variant: ClientHudVariant,
    fonts_are_cgame: bool,
) -> Result<(), String> {
    if variant.is_missionpack() && !fonts_are_cgame {
        return Err("Missionpack HUD requires cgame fonts".to_string());
    }
    Ok(())
}

/// Missionpack menu/font/drawing sharing gate (TS fourth throw).
pub fn check_hud_menus(shared: bool) -> Result<(), String> {
    if !shared {
        return Err("Missionpack HUD must share its menu, font and drawing owners".to_string());
    }
    Ok(())
}

/// `snapshot()`: drawing requires a current snapshot.
pub fn require_snapshot(has_snapshot: bool) -> Result<(), String> {
    if !has_snapshot {
        return Err("CG_Draw2D requires a current snapshot".to_string());
    }
    Ok(())
}

/// `client(index)`: bounds against the static client array.
pub fn check_client_index(len: usize, index: i32) -> Result<(), String> {
    if index < 0 || index as usize >= len {
        return Err(format!("HUD client index outside source array: {}", index));
    }
    Ok(())
}

/// `reward(index)`: bounds against the reward array.
pub fn check_reward_index(len: usize, index: i32) -> Result<(), String> {
    if index < 0 || index as usize >= len {
        return Err(format!("HUD reward index outside source array: {}", index));
    }
    Ok(())
}

/// Crosshair shader lookup gate (`crosshairShader[index]`).
pub fn check_crosshair_shader(present: bool) -> Result<(), String> {
    if !present {
        return Err("HUD crosshair shader outside source array".to_string());
    }
    Ok(())
}

/// Spectator gate: the `PERS_TEAM` value is `TEAM_SPECTATOR`.
pub fn spectator_gate(team: i32) -> bool {
    team == crate::q3_definitions::TEAM_SPECTATOR
}

/// Intermission gate: `PM_INTERMISSION` (`q3_match::PM_INTERMISSION`).
pub fn intermission_gate(pm_type: i32) -> bool {
    pm_type == crate::q3_match::PM_INTERMISSION
}

/// `drawFollow` gate: `MoveFlags::FOLLOW` (`q3_commands::PM_FOLLOW`).
pub fn follow_gate(pm_flags: i32) -> bool {
    (pm_flags & crate::q3_commands::PM_FOLLOW) != 0
}

/// `drawCrosshair` shader index: `max(0, int) % 10`.
pub fn crosshair_index(draw_crosshair: i32) -> i32 {
    draw_crosshair.max(0) % 10
}

/// `scanForCrosshairEntity` target gate: far entities, solid contents
/// and invisible targets keep the previous winner.
pub fn crosshair_target(entity_num: i32, contents: i32, powerups: i32) -> Option<i32> {
    if entity_num >= 64 {
        return None;
    }
    if contents & 64 != 0 {
        return None;
    }
    if powerups & (1 << HUD_PW_INVIS) != 0 {
        return None;
    }
    Some(entity_num)
}

/// Vote countdown seconds (`VOTE(...)` / `TEAMVOTE(...)`).
pub fn vote_sec(time: i32, vote_time: i32) -> i32 {
    30000_i32.wrapping_sub(time.wrapping_sub(vote_time)) / 1000
}

/// `VOTE(%i):%s yes:%i no:%i` text.
pub fn vote_text(sec: i32, name: &str, yes: i32, no: i32) -> String {
    format!("VOTE({}):{} yes:{} no:{}", sec, name, yes, no)
}

/// `TEAMVOTE(%i):%s yes:%i no:%i` text.
pub fn team_vote_text(sec: i32, name: &str, yes: i32, no: i32) -> String {
    format!("TEAMVOTE({}):{} yes:{} no:{}", sec, name, yes, no)
}

/// `Starts in: %i` text (`sec + 1`).
pub fn warmup_text(sec: i32) -> String {
    format!("Starts in: {}", sec + 1)
}

/// Prox warning text (`INTERNAL COMBUSTION IN: %i` / mined).
pub fn prox_text(tick: i32) -> String {
    if tick != 0 {
        format!("INTERNAL COMBUSTION IN: {}", tick)
    } else {
        "YOU HAVE BEEN MINED".to_string()
    }
}

/// Ammo warning text (empty vs low).
pub fn ammo_warning_text(low_ammo_warning: i32) -> &'static str {
    if low_ammo_warning == 2 {
        "OUT OF AMMO"
    } else {
        "LOW AMMO WARNING"
    }
}

/// Warmup heading by game type; `None` draws no heading. Tournament
/// headings (`first vs second`) are host-resolved through the name
/// inputs; other gametypes use fixed strings (`hud.ts` `drawWarmup`).
pub fn warmup_heading(
    missionpack: bool,
    game_type: i32,
    first_valid: bool,
    first_name: &str,
    second_valid: bool,
    second_name: &str,
) -> Option<String> {
    use crate::q3_definitions::{
        GT_1FCTF, GT_CTF, GT_FFA, GT_HARVESTER, GT_OBELISK, GT_TEAM, GT_TOURNAMENT,
    };
    if game_type == GT_TOURNAMENT {
        if first_valid && second_valid {
            return Some(format!("{} vs {}", first_name, second_name));
        }
        return None;
    }
    if game_type == GT_FFA {
        return Some("Free For All".to_string());
    }
    if game_type == GT_TEAM {
        return Some("Team Deathmatch".to_string());
    }
    if game_type == GT_CTF {
        return Some("Capture the Flag".to_string());
    }
    if missionpack {
        if game_type == GT_1FCTF {
            return Some("One Flag CTF".to_string());
        }
        if game_type == GT_OBELISK {
            return Some("Overload".to_string());
        }
        if game_type == GT_HARVESTER {
            return Some("Harvester".to_string());
        }
    }
    None
}

/// `Powerup::PW_INVIS` (`movement/q3/constants.ts`): no crate constant
/// exists, so this is the one minimal addition for `scanForCrosshairEntity`.
pub const HUD_PW_INVIS: i32 = 4;

/// `prediction.trace` result for the crosshair scan (`scanForCrosshairEntity`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HudTrace {
    pub entity_num: i32,
    pub end: [f64; 3],
}

/// One vote display row (`drawVote` / `drawTeamVote`).
#[derive(Clone, Debug, PartialEq)]
pub struct HudVote {
    pub time: i32,
    pub modified: bool,
    pub text: String,
    pub yes: i32,
    pub no: i32,
}

impl HudVote {
    pub fn empty() -> Self {
        Self {
            time: 0,
            modified: false,
            text: String::new(),
            yes: 0,
            no: 0,
        }
    }
}

/// Mutable per-frame leftovers the `ClientHud` dispatch owns alongside
/// the head/prox fields: vote flags, warmup, crosshair winner and the
/// scoreboard/intermission bookkeeping.
#[derive(Debug, Clone, Default)]
pub struct HudTransient {
    pub vote_modified: bool,
    pub team_vote_modified: bool,
    pub warmup: i32,
    pub warmup_count: i32,
    pub crosshair_client_num: i32,
    pub crosshair_client_time: i32,
    pub score_board_showing: bool,
    pub score_fade_time: i32,
}

/// `draw2D` snapshot inputs: every scalar `hud.ts` reads from the
/// cgame state, static state and snapshot for one frame. The host
/// extracts these from its own state; media, meshes, fonts and the
/// renderer stay behind the `ClientHudHost` seam.
#[derive(Debug, Clone)]
pub struct HudFrameInput {
    pub has_snapshot: bool,
    pub time: i32,
    pub level_shot: bool,
    pub pm_type: i32,
    pub team: i32,
    pub health: i32,
    pub show_scores: bool,
    pub game_type: i32,
    pub pm_flags: i32,
    pub e_flags: i32,
    pub low_ammo_warning: i32,
    pub rendering_third_person: bool,
    pub order_pending: bool,
    pub order_time: i32,
    pub holdable_item: i32,
    pub client_num: i32,
    pub client_name: String,
    pub client0_team: i32,
    pub vote: HudVote,
    pub team_vote: HudVote,
    pub warmup: i32,
    pub warmup_first_valid: bool,
    pub warmup_first_name: String,
    pub warmup_second_valid: bool,
    pub warmup_second_name: String,
}

/// The `draw2D` cvar subset the plan gates on (`cg_draw2D`,
/// `cg_drawStatus`, `cg_paused` integer values).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HudCvars {
    pub draw_2d: i32,
    pub draw_status: i32,
    pub paused: i32,
}

/// One named `ClientHud` draw step in source order (`draw2D` body).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HudStep {
    Intermission,
    Spectator,
    StatusBar,
    PaintAll,
    TimedMenus,
    AmmoWarning,
    ProxWarning,
    Crosshair,
    CrosshairNames,
    WeaponSelect,
    Holdable,
    Reward,
    TeamInfo,
    Vote,
    TeamVote,
    Lagometer,
    UpperRight,
    LowerRight,
    LowerLeft,
    Follow,
    Warmup,
    Scoreboard,
    CenterString,
}

/// Returned `draw2D` plan: the ordered steps plus the draw2D-level
/// gates. The host executes named callbacks and records the outcome.
#[derive(Debug, Clone, PartialEq)]
pub struct HudFramePlan {
    pub check_order_pending: bool,
    pub early_return: bool,
    pub intermission: bool,
    pub steps: Vec<HudStep>,
}

/// `ClientHudHost` in `hud.ts`: the icons/status/corners/prediction/
/// weapons/random services the dispatch calls through, plus cvar reads
/// and local sounds. All renderer/world/media effects are host-side
/// named callbacks; this layer never fakes them.
pub trait ClientHudHost {
    /// `weaponHud` presence (TS `undefined` when the reader is absent).
    fn weapon_hud_present(&self) -> bool;
    /// `readVmCvar(name)` snapshot: (integer, numeric).
    fn read_vm_cvar(&self, name: &str) -> (i32, f64);
    /// `startLocalSound(sound, channel)` (`PcmSound` as asset path).
    fn start_local_sound(&mut self, sound: Option<String>, channel: i32);
    /// `random.random()` unit draw.
    fn random_unit(&mut self) -> f64;
    /// `random.crandom()` signed draw.
    fn random_signed(&mut self) -> f64;
    /// `icons.drawHead(rect, client, angles)`.
    fn draw_head(&mut self, rect: [i32; 4], client: i32, yaw: f64, pitch: f64);
    /// `icons.drawFlagModel(rect, team, force2D)`.
    fn draw_flag(&mut self, rect: [i32; 4], team: i32);
    /// `icons.drawTeamBackground(rect, alpha, team)`.
    fn draw_team_background(&mut self, rect: [i32; 4], team: i32, alpha: f64);
    /// `icons.draw3DModel(rect, model, origin, angles)`.
    fn draw_3d_model(&mut self, rect: [i32; 4], model: &str, yaw: f64);
    /// `drawPic` / icon pic draws.
    fn draw_pic(&mut self, rect: [i32; 4], shader: &str);
    /// `draw.setColor(color)` (`None` resets).
    fn set_color(&mut self, color: Option<[f64; 4]>);
    /// `corners.drawField(x, y, width, value)`.
    fn draw_field(&mut self, x: i32, y: i32, width: i32, value: i32);
    /// `drawBigString` (16x16 shadowed).
    fn draw_big_string(&mut self, x: i32, y: i32, text: &str);
    /// `drawSmallString` (8x16).
    fn draw_small_string(&mut self, x: i32, y: i32, text: &str);
    /// `drawBigStringColor` (colored, no shadow scale).
    fn draw_big_string_color(&mut self, x: i32, y: i32, text: &str, color: [f64; 4]);
    /// `drawStringExt` fixed-width text (`fixedText`).
    fn draw_fixed_string(
        &mut self,
        x: i32,
        y: i32,
        text: &str,
        char_width: i32,
        char_height: i32,
        color: [f64; 4],
        force_color: bool,
    );
    /// `textPaint` proportional text (missionpack fonts).
    fn draw_proportional(
        &mut self,
        text: &str,
        y: i32,
        scale: f64,
        color: [f64; 4],
        style: i32,
        integer_width: bool,
    );
    /// `corners.drawTeamInfo()`.
    fn draw_team_info(&mut self);
    /// `corners.drawUpperRight()`.
    fn draw_upper_right(&mut self);
    /// `corners.drawLowerRight()`.
    fn draw_lower_right(&mut self);
    /// `corners.drawLowerLeft()`.
    fn draw_lower_left(&mut self);
    /// `status.drawCenterString()`.
    fn draw_center_string(&mut self);
    /// `status.drawLagometer()`.
    fn draw_lagometer(&mut self);
    /// `prediction.trace` for the crosshair scan.
    fn trace_crosshair(&mut self, client: i32) -> HudTrace;
    /// `collision.pointContents(point, 0)`.
    fn point_contents(&self, point: [f64; 3]) -> i32;
    /// `weapons.drawWeaponSelect()`.
    fn draw_weapon_select(&mut self);
    /// `registry.registerItemVisuals(item)` (awaited in TS).
    fn register_item_visuals(&mut self, item: i32);
    /// `menus.paintAll()` (missionpack).
    fn paint_all(&mut self);
    /// `menus.drawTimedMenus()` (missionpack).
    fn draw_timed_menus(&mut self);
    /// `menus.checkOrderPending()`.
    fn check_order_pending(&mut self);
    /// Scoreboard draw; returns `scoreBoardShowing`.
    fn draw_scoreboard(&mut self) -> bool;
    /// `scoreboard.drawTourney()`.
    fn draw_tourney_scoreboard(&mut self);
    /// `statusBar` renderer (`drawStatusBar` body: head, flags, armor,
    /// ammo/health fields). The head state machine itself is
    /// `ClientHud::head_step` over `HudDrawHost`; the pixels are here.
    fn draw_status_bar(&mut self);
    /// Crosshair renderer (gates are checked by the dispatch).
    fn draw_crosshair(&mut self);
    /// Crosshair name renderer (scan is host-side via the trace seam).
    fn draw_crosshair_names(&mut self);
    /// Reward row renderer (fade via `q3_draw_tools::fade_color`).
    fn draw_reward(&mut self);
    /// Holdable item renderer (after `register_item_visuals`).
    fn draw_holdable_item(&mut self);
}

/// Read the three plan-gating cvars from the host.
pub fn hud_cvars_from_host<H: ClientHudHost>(host: &H) -> HudCvars {
    HudCvars {
        draw_2d: host.read_vm_cvar("cg_draw2D").0,
        draw_status: host.read_vm_cvar("cg_drawStatus").0,
        paused: host.read_vm_cvar("cg_paused").0,
    }
}

/// `draw2D` step plan: the source call order with the draw2D-level
/// gates applied. Per-method gates (cvar reads, vote times, warmup
/// zero, follow result, scoreboard result) stay in the dispatch.
pub fn plan_draw_2d(missionpack: bool, input: &HudFrameInput, cvars: HudCvars) -> HudFramePlan {
    use crate::q3_definitions::GT_TEAM;
    let check_order_pending = missionpack && input.order_pending && input.time > input.order_time;
    if input.level_shot || cvars.draw_2d == 0 {
        return HudFramePlan {
            check_order_pending,
            early_return: true,
            intermission: false,
            steps: Vec::new(),
        };
    }
    if intermission_gate(input.pm_type) {
        return HudFramePlan {
            check_order_pending,
            early_return: false,
            intermission: true,
            steps: vec![HudStep::Intermission],
        };
    }
    let mut steps = Vec::new();
    if spectator_gate(input.team) {
        steps.push(HudStep::Spectator);
        steps.push(HudStep::Crosshair);
        steps.push(HudStep::CrosshairNames);
    } else {
        if !input.show_scores && input.health > 0 {
            if missionpack {
                if cvars.draw_status != 0 {
                    steps.push(HudStep::PaintAll);
                    steps.push(HudStep::TimedMenus);
                }
            } else {
                steps.push(HudStep::StatusBar);
            }
            steps.push(HudStep::AmmoWarning);
            if missionpack {
                steps.push(HudStep::ProxWarning);
            }
            steps.push(HudStep::Crosshair);
            steps.push(HudStep::CrosshairNames);
            steps.push(HudStep::WeaponSelect);
            if !missionpack {
                steps.push(HudStep::Holdable);
            }
            steps.push(HudStep::Reward);
        }
        if !missionpack && input.game_type >= GT_TEAM {
            steps.push(HudStep::TeamInfo);
        }
    }
    steps.push(HudStep::Vote);
    steps.push(HudStep::TeamVote);
    steps.push(HudStep::Lagometer);
    if !missionpack || cvars.paused == 0 {
        steps.push(HudStep::UpperRight);
    }
    if !missionpack {
        steps.push(HudStep::LowerRight);
        steps.push(HudStep::LowerLeft);
    }
    steps.push(HudStep::Follow);
    steps.push(HudStep::Warmup);
    steps.push(HudStep::Scoreboard);
    steps.push(HudStep::CenterString);
    HudFramePlan {
        check_order_pending,
        early_return: false,
        intermission: false,
        steps,
    }
}

/// Centered `drawBigString` X for a text at scale 8 (`320 - len * 8`).
pub fn centered_x(text: &str) -> i32 {
    let len = crate::q3_draw_tools::draw_strlen(text).unwrap_or(0);
    320 - len as i32 * 8
}

/// `drawSpectator` (big strings, tournament/team hints).
pub fn draw_spectator_step<H: ClientHudHost>(host: &mut H, game_type: i32) {
    use crate::q3_definitions::{GT_TEAM, GT_TOURNAMENT};
    host.draw_big_string(248, 440, "SPECTATOR");
    if game_type == GT_TOURNAMENT {
        host.draw_big_string(200, 460, "waiting to play");
    } else if game_type >= GT_TEAM {
        host.draw_big_string(8, 460, "press ESC and use the JOIN menu to play");
    }
}

/// `drawVote` (modified sound on channel 6, countdown, hint).
pub fn draw_vote_step<H: ClientHudHost>(
    host: &mut H,
    transient: &mut HudTransient,
    input: &HudFrameInput,
    missionpack: bool,
) {
    if input.vote.time == 0 {
        return;
    }
    if transient.vote_modified {
        transient.vote_modified = false;
        host.start_local_sound(Some("talkSound".to_string()), 6);
    }
    let sec = vote_sec(input.time, input.vote.time).max(0);
    let text = vote_text(sec, &input.vote.text, input.vote.yes, input.vote.no);
    host.draw_small_string(0, 58, &text);
    if missionpack {
        host.draw_small_string(0, 76, "or press ESC then click Vote");
    }
}

/// `drawTeamVote` (client 0 team, modified sound on channel 6).
pub fn draw_team_vote_step<H: ClientHudHost>(
    host: &mut H,
    transient: &mut HudTransient,
    input: &HudFrameInput,
) {
    use crate::q3_definitions::{TEAM_BLUE, TEAM_RED};
    if input.client0_team != TEAM_RED && input.client0_team != TEAM_BLUE {
        return;
    }
    if input.team_vote.time == 0 {
        return;
    }
    if transient.team_vote_modified {
        transient.team_vote_modified = false;
        host.start_local_sound(Some("talkSound".to_string()), 6);
    }
    let sec = vote_sec(input.time, input.team_vote.time).max(0);
    let text = team_vote_text(
        sec,
        &input.team_vote.text,
        input.team_vote.yes,
        input.team_vote.no,
    );
    host.draw_small_string(0, 90, &text);
}

/// `drawFollow`: returns whether the follow overlay was drawn.
pub fn draw_follow_step<H: ClientHudHost>(host: &mut H, input: &HudFrameInput) -> bool {
    if !follow_gate(input.pm_flags) {
        return false;
    }
    host.draw_big_string(248, 24, "following");
    let len = crate::q3_draw_tools::draw_strlen(&input.client_name).unwrap_or(0);
    let x = (f(0.5) * ((640 - 32 * len as i32) as f64)) as i32;
    host.draw_fixed_string(x, 40, &input.client_name, 32, 48, WHITE_COLOR, true);
    true
}

/// `drawAmmoWarning`: weapon HUD present or disabled cvar or zero
/// warning draws nothing.
pub fn draw_ammo_warning_step<H: ClientHudHost>(host: &mut H, input: &HudFrameInput) {
    if host.weapon_hud_present() {
        return;
    }
    if !hud_cvar_enabled(host.read_vm_cvar("cg_drawAmmoWarning")) {
        return;
    }
    if input.low_ammo_warning == 0 {
        return;
    }
    let text = ammo_warning_text(input.low_ammo_warning);
    host.draw_big_string(centered_x(text), 64, text);
}

/// `drawProxWarning`: missionpack only; state machine lives in
/// `ClientHud` (`prox_time` / `prox_counter` / `prox_tick`), the
/// countdown text is drawn here.
pub fn draw_prox_warning_step<H: ClientHudHost>(
    hud: &mut ClientHud,
    host: &mut H,
    input: &HudFrameInput,
) -> Result<(), String> {
    if !hud.missionpack {
        return Err("CG_DrawProxWarning is excluded from the baseq3 build".to_string());
    }
    if input.e_flags & 2 == 0 {
        hud.prox_time = 0;
        return Ok(());
    }
    if hud.prox_time == 0 {
        hud.prox_time = input.time.wrapping_add(5000);
        hud.prox_counter = 5;
        hud.prox_tick = 0;
    }
    if input.time > hud.prox_time {
        hud.prox_tick = hud.prox_counter;
        hud.prox_counter = hud.prox_counter.wrapping_sub(1);
        hud.prox_time = input.time.wrapping_add(1000);
    }
    let text = prox_text(hud.prox_tick);
    host.draw_big_string_color(centered_x(&text), 80, &text, RED_COLOR);
    Ok(())
}

/// `drawWarmup`: heading plus countdown. Returns early without a
/// heading for gametypes the source leaves blank.
pub fn draw_warmup_step<H: ClientHudHost>(
    host: &mut H,
    transient: &mut HudTransient,
    input: &HudFrameInput,
    missionpack: bool,
) {
    use crate::q3_definitions::GT_TOURNAMENT;
    if transient.warmup == 0 {
        return;
    }
    if transient.warmup < 0 {
        host.draw_big_string(centered_x("Waiting for players"), 24, "Waiting for players");
        transient.warmup_count = 0;
        return;
    }
    let tournament = input.game_type == GT_TOURNAMENT;
    if let Some(heading) = warmup_heading(
        missionpack,
        input.game_type,
        input.warmup_first_valid,
        &input.warmup_first_name,
        input.warmup_second_valid,
        &input.warmup_second_name,
    ) {
        if missionpack {
            host.draw_proportional(
                &heading,
                if tournament { 60 } else { 90 },
                f(0.6),
                WHITE_COLOR,
                6,
                true,
            );
        } else {
            let width = crate::q3_draw_tools::draw_strlen(&heading).unwrap_or(0);
            let cw = if width > 20 {
                (640 / width.max(1)) as i32
            } else {
                32
            };
            let x = 320 - ((width as i32 * cw) / 2);
            let height = f((cw as f64) * f(if tournament { 1.5 } else { 1.1 })) as i32;
            host.draw_fixed_string(
                x,
                if tournament { 20 } else { 25 },
                &heading,
                cw,
                height,
                WHITE_COLOR,
                false,
            );
        }
    }
    let mut sec = (transient.warmup.wrapping_sub(input.time)) / 1000;
    if sec < 0 {
        transient.warmup = 0;
        sec = 0;
    }
    let text = warmup_text(sec);
    if sec != transient.warmup_count {
        transient.warmup_count = sec;
        match sec {
            0 => host.start_local_sound(Some("count1Sound".to_string()), 7),
            1 => host.start_local_sound(Some("count2Sound".to_string()), 7),
            2 => host.start_local_sound(Some("count3Sound".to_string()), 7),
            _ => {}
        }
    }
    let count = transient.warmup_count;
    let cw = if count == 0 {
        28
    } else if count == 1 {
        24
    } else if count == 2 {
        20
    } else {
        16
    };
    if missionpack {
        let scale = f(if count == 0 {
            0.54
        } else if count == 1 {
            0.51
        } else if count == 2 {
            0.48
        } else {
            0.45
        });
        host.draw_proportional(&text, 125, scale, WHITE_COLOR, 6, true);
    } else {
        let len = crate::q3_draw_tools::draw_strlen(&text).unwrap_or(0);
        let x = 320 - ((len as i32 * cw) / 2);
        let height = ((cw as f64) * 1.5) as i32;
        host.draw_fixed_string(x, 70, &text, cw, height, WHITE_COLOR, false);
    }
}

/// `drawTourneyScoreboard`: baseq3 only; missionpack draws nothing.
pub fn draw_tourney_scoreboard_step<H: ClientHudHost>(host: &mut H, missionpack: bool) {
    if !missionpack {
        host.draw_tourney_scoreboard();
    }
}

/// `draw2D` dispatch: the ordered `ClientHud` call sequence over the
/// `ClientHudHost` seam. Per-method cvar/team/state gates are checked
/// here; renderer, trace, registry and scoreboard bodies stay host-side
/// named callbacks (see the host remainder note above). Returns the
/// executed plan.
pub fn dispatch_draw_2d<H: ClientHudHost>(
    hud: &mut ClientHud,
    host: &mut H,
    transient: &mut HudTransient,
    input: &HudFrameInput,
) -> Result<HudFramePlan, String> {
    let missionpack = hud.missionpack;
    let plan = plan_draw_2d(missionpack, input, hud_cvars_from_host(host));
    if plan.check_order_pending {
        host.check_order_pending();
    }
    if plan.early_return {
        return Ok(plan);
    }
    require_snapshot(input.has_snapshot)?;
    if plan.intermission {
        use crate::q3_definitions::GT_SINGLE_PLAYER;
        if !missionpack && input.game_type == GT_SINGLE_PLAYER {
            host.draw_center_string();
            return Ok(plan);
        }
        transient.score_fade_time = input.time;
        transient.score_board_showing = host.draw_scoreboard();
        return Ok(plan);
    }
    let mut following = false;
    let mut shown = false;
    for step in &plan.steps {
        match step {
            HudStep::Intermission => {
                use crate::q3_definitions::GT_SINGLE_PLAYER;
                if !missionpack && input.game_type == GT_SINGLE_PLAYER {
                    host.draw_center_string();
                } else {
                    transient.score_fade_time = input.time;
                    transient.score_board_showing = host.draw_scoreboard();
                }
            }
            HudStep::Spectator => draw_spectator_step(host, input.game_type),
            HudStep::StatusBar => {
                if missionpack {
                    return Err(
                        "CG_DrawStatusBar is excluded from the missionpack build".to_string()
                    );
                }
                if hud_cvar_enabled(host.read_vm_cvar("cg_drawStatus")) {
                    host.draw_status_bar();
                }
            }
            HudStep::PaintAll => host.paint_all(),
            HudStep::TimedMenus => {
                if !missionpack {
                    return Err("CG_DrawTimedMenus is excluded from the baseq3 build".to_string());
                }
                host.draw_timed_menus();
            }
            HudStep::AmmoWarning => draw_ammo_warning_step(host, input),
            HudStep::ProxWarning => draw_prox_warning_step(hud, host, input)?,
            HudStep::Crosshair => {
                if hud_cvar_enabled(host.read_vm_cvar("cg_drawCrosshair"))
                    && !spectator_gate(input.team)
                    && !input.rendering_third_person
                {
                    host.draw_crosshair();
                }
            }
            HudStep::CrosshairNames => {
                if hud_cvar_enabled(host.read_vm_cvar("cg_drawCrosshair"))
                    && hud_cvar_enabled(host.read_vm_cvar("cg_drawCrosshairNames"))
                    && !input.rendering_third_person
                {
                    host.draw_crosshair_names();
                }
            }
            HudStep::WeaponSelect => {
                if !host.weapon_hud_present() {
                    host.draw_weapon_select();
                }
            }
            HudStep::Holdable => {
                if missionpack {
                    return Err(
                        "CG_DrawHoldableItem is excluded from the missionpack build".to_string()
                    );
                }
                if input.holdable_item != 0 {
                    host.register_item_visuals(input.holdable_item);
                    host.draw_holdable_item();
                }
            }
            HudStep::Reward => {
                if hud_cvar_enabled(host.read_vm_cvar("cg_drawRewards")) {
                    host.draw_reward();
                }
            }
            HudStep::TeamInfo => host.draw_team_info(),
            HudStep::Vote => {
                if input.vote.modified {
                    transient.vote_modified = true;
                }
                draw_vote_step(host, transient, input, missionpack)
            }
            HudStep::TeamVote => {
                if input.team_vote.modified {
                    transient.team_vote_modified = true;
                }
                draw_team_vote_step(host, transient, input)
            }
            HudStep::Lagometer => host.draw_lagometer(),
            HudStep::UpperRight => host.draw_upper_right(),
            HudStep::LowerRight => host.draw_lower_right(),
            HudStep::LowerLeft => host.draw_lower_left(),
            HudStep::Follow => {
                following = draw_follow_step(host, input);
            }
            HudStep::Warmup => {
                if !following {
                    transient.warmup = input.warmup;
                    draw_warmup_step(host, transient, input, missionpack);
                }
            }
            HudStep::Scoreboard => {
                shown = host.draw_scoreboard();
                transient.score_board_showing = shown;
            }
            HudStep::CenterString => {
                if !shown {
                    host.draw_center_string();
                }
            }
        }
    }
    Ok(plan)
}

impl ClientHud {
    /// `draw2D` plan without executing it (pure).
    pub fn plan_frame(&self, input: &HudFrameInput, cvars: HudCvars) -> HudFramePlan {
        plan_draw_2d(self.missionpack, input, cvars)
    }

    /// `drawTourneyScoreboard`: baseq3 scoreboard only.
    pub fn draw_tourney_scoreboard<H: ClientHudHost>(&self, host: &mut H) {
        draw_tourney_scoreboard_step(host, self.missionpack);
    }

    /// `draw2D`: the full host-loop dispatch (see `dispatch_draw_2d`).
    pub fn dispatch_frame<H: ClientHudHost>(
        &mut self,
        host: &mut H,
        transient: &mut HudTransient,
        input: &HudFrameInput,
    ) -> Result<HudFramePlan, String> {
        dispatch_draw_2d(self, host, transient, input)
    }
}

// --- HUD detail kernels (hud.ts drawStatusBar* / drawHoldableItem /
// drawReward / drawCrosshair* / scanForCrosshairEntity / fixedText /
// proportional / drawWarmup tournament pair) ---
// Sibling legs reused, not duplicated: `q3_draw_icons::ClientDrawIcons`
// (`draw_head` / `draw_flag` / `draw_team_background`), `q3_draw_tools`
// (`draw_strlen`, `fade_color`, `color_for_health`), `q3_draw_status`
// (`draw_center_string` / `draw_lagometer`), `q3_weapons` (weapon select),
// `q3_prediction` (trace), `q3_mission_hud` (menus) and `q3_scoreboard`
// (scoreboard) own the renderer/media bodies behind `ClientHudHost`.

/// `drawStatusBarHead` base X (`drawStatusBar` calls it with 285).
pub const STATUS_HEAD_X: i32 = 285;
/// `drawStatusBarFlag` X (flag selected from predicted powerups).
pub const STATUS_FLAG_X: i32 = 333;
/// `drawStatusBarFlag` Y.
pub const STATUS_FLAG_Y: i32 = 432;
/// `drawTeamBackground` rect (`drawStatusBar`).
pub const STATUS_TEAM_BG_RECT: [i32; 4] = [0, 420, 640, 60];
/// `drawTeamBackground` alpha (`f(0.33)`).
pub const STATUS_TEAM_BG_ALPHA: f64 = 0.33f32 as f64;
/// Ammo 3D model rect (`draw3DModel` at 100,432).
pub const STATUS_AMMO_RECT: [i32; 4] = [100, 432, 48, 48];
/// Armor 3D model rect (470,432).
pub const STATUS_ARMOR_RECT: [i32; 4] = [470, 432, 48, 48];
/// Ammo field `(x, y, width)` (0,432,3).
pub const STATUS_AMMO_FIELD: (i32, i32, i32) = (0, 432, 3);
/// Health field (185,432,3).
pub const STATUS_HEALTH_FIELD: (i32, i32, i32) = (185, 432, 3);
/// Armor field (370,432,3).
pub const STATUS_ARMOR_FIELD: (i32, i32, i32) = (370, 432, 3);
/// `drawHoldableItem` pic rect (592,216,48,48).
pub const HOLDABLE_RECT: [i32; 4] = [592, 216, 48, 48];
/// `drawReward` pic size (44x44).
pub const REWARD_PIC_SIZE: i32 = 44;
/// `drawReward` single-medal rect (count >= 10).
pub const REWARD_SINGLE_RECT: [i32; 4] = [296, 56, 44, 44];
/// `drawReward` row Y (56).
pub const REWARD_ROW_Y: i32 = 56;
/// `drawReward` count text Y (104).
pub const REWARD_TEXT_Y: i32 = 104;
/// `drawReward` sound channel (`startLocalSound(sound, 7)`).
pub const REWARD_SOUND_CHANNEL: i32 = 7;
/// `scanForCrosshairEntity` far distance (131072).
pub const CROSSHAIR_TRACE_DISTANCE: f64 = 131072.0;
/// `scanForCrosshairEntity` trace contents mask (`1 | 0x2000000`).
pub const CROSSHAIR_TRACE_MASK: i32 = 1 | 0x2000000;
/// `scanForCrosshairEntity` solid contents bit (64).
pub const CROSSHAIR_CONTENTS_BIT: i32 = 64;
/// `scanForCrosshairEntity` entity cutoff (`entityNum >= 64`).
pub const CROSSHAIR_ENTITY_CUTOFF: i32 = 64;
/// `drawCrosshairNames` big-string Y (baseq3).
pub const CROSSHAIR_NAME_BIG_Y: i32 = 170;
/// `drawCrosshairNames` proportional Y (missionpack).
pub const CROSSHAIR_NAME_PROP_Y: i32 = 190;

/// `drawStatusBarHead` draw rect `{x, y: f(480 - size), size, size}`.
pub fn status_head_rect(x: f64, size: f64) -> [f64; 4] {
    [f(x), f(480.0 - size), size, size]
}

/// `drawStatusBarHead` Y for a head size (`f(480 - size)`).
pub fn status_head_y(size: f64) -> f64 {
    f(480.0 - size)
}

/// `drawStatusBarFlag` rect `{x, y: 432, 48, 48}`.
pub fn status_flag_rect(x: i32) -> [i32; 4] {
    [x, STATUS_FLAG_Y, ICON, ICON]
}

/// `drawStatusBar` flag team from predicted powerups bitmask:
/// `PW_REDFLAG` -> red, `PW_BLUEFLAG` -> blue, `PW_NEUTRALFLAG` -> free.
pub fn status_bar_flag_team(powerups: i32) -> Option<i32> {
    use crate::q3_definitions::{TEAM_BLUE, TEAM_FREE, TEAM_RED};
    use crate::q3_team_scoring::{PW_BLUEFLAG, PW_NEUTRALFLAG, PW_REDFLAG};
    if powerups & (1 << PW_REDFLAG) != 0 {
        return Some(TEAM_RED);
    }
    if powerups & (1 << PW_BLUEFLAG) != 0 {
        return Some(TEAM_BLUE);
    }
    if powerups & (1 << PW_NEUTRALFLAG) != 0 {
        return Some(TEAM_FREE);
    }
    None
}

/// `drawStatusBarFlag` step: draws at 333 if a flag powerup is set.
pub fn draw_status_bar_flag_step<H: ClientHudHost>(host: &mut H, powerups: i32) -> bool {
    if let Some(team) = status_bar_flag_team(powerups) {
        host.draw_flag(status_flag_rect(STATUS_FLAG_X), team);
        true
    } else {
        false
    }
}

/// Ammo 3D model yaw: `f(90 + f(20 * f(sin(f(time / 1000)))))`.
pub fn ammo_model_yaw(time: i32) -> f64 {
    let phase = f(f(time as f64) / 1000.0);
    f(90.0 + f(20.0 * f(phase.sin())))
}

/// Armor 3D model yaw: `f(((time & 2047) * 360) / 2048)`.
pub fn armor_model_yaw(time: i32) -> f64 {
    f((f64::from(time & 2047) * 360.0) / 2048.0)
}

/// `drawStatusBar` ammo color: firing with `weaponTime > 100` is gray.
pub fn ammo_color_gate(weapon_state: i32, weapon_time: i32) -> [f64; 4] {
    if weapon_state == crate::q3_arsenal::WEAPON_STATE_FIRING && weapon_time > 100 {
        FIRING_COLOR
    } else {
        NORMAL_COLOR
    }
}

/// `drawStatusBar` 2D fallback pic gate: `!cg_draw3dIcons && cg_drawIcons`.
pub fn icon_pic_gate(draw_3d_icons: i32, draw_icons: i32) -> bool {
    draw_3d_icons == 0 && draw_icons != 0
}

/// `drawStatusBar` armor field gate (`armor > 0`).
pub fn armor_field_gate(armor: i32) -> bool {
    armor > 0
}

/// `drawStatusBar` ammo field gate (`ammo > -1`).
pub fn ammo_field_gate(ammo: i32) -> bool {
    ammo > -1
}

/// `drawHoldableItem`: bounds against the item array (TS RangeError).
pub fn check_holdable_index(len: usize, value: i32) -> Result<(), String> {
    if value < 0 || value as usize >= len {
        return Err(format!("HUD holdable item outside source array: {}", value));
    }
    Ok(())
}

/// `drawHoldableItem` gate (zero draws nothing).
pub fn holdable_gate(value: i32) -> bool {
    value != 0
}

/// `drawHoldableItem` pic rect (592,216,48,48).
pub fn holdable_rect() -> [i32; 4] {
    HOLDABLE_RECT
}

/// `drawReward` count text X: `(640 - 8 * drawStrlen(text)) / 2`.
pub fn reward_text_x(text: &str) -> i32 {
    let len = crate::q3_draw_tools::draw_strlen(text).unwrap_or(0);
    (640 - 8 * len as i32) / 2
}

/// `drawReward` row icon rect for slot `i` (`x = 320 - count*24 + i*48`).
pub fn reward_icon_rect(count: i32, index: i32) -> [i32; 4] {
    [
        reward_row_x(count) + index * ICON,
        REWARD_ROW_Y,
        REWARD_PIC_SIZE,
        REWARD_PIC_SIZE,
    ]
}

/// `drawCrosshair` entry gate (cvar on, not spectator, not third person).
pub fn crosshair_enabled_gate(
    draw_crosshair: i32,
    team: i32,
    rendering_third_person: bool,
) -> bool {
    draw_crosshair != 0 && !spectator_gate(team) && !rendering_third_person
}

/// `drawCrosshairNames` entry gate (both cvars on, not third person).
pub fn crosshair_names_gate(
    draw_crosshair: i32,
    draw_names: i32,
    rendering_third_person: bool,
) -> bool {
    draw_crosshair != 0 && draw_names != 0 && !rendering_third_person
}

/// `drawCrosshair` base size: `f(cg_crosshairSize.numericValue)`.
pub fn crosshair_size_base(numeric: f64) -> f64 {
    f(numeric)
}

/// `drawCrosshair` pulsed size (`size * (1 + elapsed/200)` in window).
pub fn crosshair_scaled_size(size: f64, elapsed: i32) -> f64 {
    if elapsed > 0 && elapsed < CROSSHAIR_PULSE {
        f(size * f(1.0 + f(f(elapsed as f64) / 200.0)))
    } else {
        size
    }
}

/// `drawCrosshair` pickup-blend elapsed (ms, `|0` wrap semantics).
pub fn crosshair_pickup_elapsed(time: i32, pickup_time: i32) -> i32 {
    time.wrapping_sub(pickup_time)
}

/// `stretchPixels` rect centered in the refdef view.
pub fn crosshair_centered(
    rect: [i32; 4],
    view_x: f64,
    view_y: f64,
    view_width: f64,
    view_height: f64,
) -> [f64; 4] {
    let x = f(f(rect[0] as f64 + view_x) + f(0.5 * f(view_width - rect[2] as f64)));
    let y = f(f(rect[1] as f64 + view_y) + f(0.5 * f(view_height - rect[3] as f64)));
    [x, y, rect[2] as f64, rect[3] as f64]
}

/// `scanForCrosshairEntity` trace end: `start + 131072 * axis`.
pub fn crosshair_trace_end(start: [f64; 3], axis: [f64; 3]) -> [f64; 3] {
    [
        f(start[0] + f(CROSSHAIR_TRACE_DISTANCE * axis[0])),
        f(start[1] + f(CROSSHAIR_TRACE_DISTANCE * axis[1])),
        f(start[2] + f(CROSSHAIR_TRACE_DISTANCE * axis[2])),
    ]
}

/// `scanForCrosshairEntity` state update: on a valid trace the winner
/// and its timestamp are recorded; otherwise the previous values stay.
pub fn apply_crosshair_scan(
    transient: &mut HudTransient,
    trace: HudTrace,
    point_contents: i32,
    powerups: i32,
    time: i32,
) -> bool {
    if let Some(entity_num) = crosshair_target(trace.entity_num, point_contents, powerups) {
        transient.crosshair_client_num = entity_num;
        transient.crosshair_client_time = time;
        true
    } else {
        false
    }
}

/// `drawCrosshairNames` fade color (1000 ms), alpha halved.
pub fn crosshair_name_color(time: i32, start_msec: i32) -> Option<[f64; 4]> {
    let color = crate::q3_draw_tools::fade_color(time as f64, start_msec as f64, 1000.0)?;
    let w = f((color.w as f64) * 0.5);
    Some([color.x as f64, color.y as f64, color.z as f64, w])
}

/// Halve a color's alpha (`{...color, w: f(color.w * 0.5)}`).
pub fn halve_alpha(color: [f64; 4]) -> [f64; 4] {
    [color[0], color[1], color[2], f(color[3] * 0.5)]
}

/// `drawCrosshairNames` baseq3 big-string X (`centered_x`).
pub fn crosshair_name_x(text: &str) -> i32 {
    centered_x(text)
}

/// `fixedText` X (`Math.trunc(x)`).
pub fn fixed_text_x(x: f64) -> i32 {
    x as i32
}

/// `proportional` centered X (`f(320 - halfWidth)`).
pub fn proportional_centered_x(width: f64, integer_width: bool) -> f64 {
    let half = if integer_width {
        (width / 2.0) as i32 as f64
    } else {
        f(width / 2.0)
    };
    f(320.0 - half)
}

/// `drawFollow` name X (`0.5 * (640 - 32 * drawStrlen(name))`, truncated).
pub fn follow_text_x(name: &str) -> i32 {
    let len = crate::q3_draw_tools::draw_strlen(name).unwrap_or(0);
    fixed_text_x(f(0.5) * ((640 - 32 * len as i32) as f64))
}

/// `drawWarmup` tournament pair scan: the first two `infoValid` +
/// `TEAM_FREE` slots in `maxclients` order.
pub fn tournament_pair_slots(cells: &[(bool, i32)]) -> (Option<usize>, Option<usize>) {
    let mut first: Option<usize> = None;
    let mut second: Option<usize> = None;
    for (index, cell) in cells.iter().enumerate() {
        let valid = cell.0;
        let team = cell.1;
        if valid && team == crate::q3_definitions::TEAM_FREE {
            if first.is_none() {
                first = Some(index);
            } else if second.is_none() {
                second = Some(index);
                break;
            }
        }
    }
    (first, second)
}

/// `drawIntermission` single-player gate (baseq3 + `GT_SINGLE_PLAYER`).
pub fn intermission_single_player_gate(missionpack: bool, game_type: i32) -> bool {
    !missionpack && game_type == crate::q3_definitions::GT_SINGLE_PLAYER
}

/// `draw2D` tail gate: center string shows when the scoreboard hides.
pub fn needs_center_string(score_board_showing: bool) -> bool {
    !score_board_showing
}

/// `drawTimedMenus` step: missionpack only (TS throws on baseq3).
pub fn draw_timed_menus_step<H: ClientHudHost>(
    host: &mut H,
    missionpack: bool,
) -> Result<(), String> {
    if !missionpack {
        return Err("CG_DrawTimedMenus is excluded from the baseq3 build".to_string());
    }
    host.draw_timed_menus();
    Ok(())
}
